//! IO/ST action emission: bind chains, the pure-box convention, and the
//! two-runner protocol. `bind_chain_block` flattens do-notation into a
//! statement `Block`; the `*_ast` builders produce the run-position
//! expressions.
//!
//! An action is a VALUE — a zero-argument Lua function, or a thunk of one
//! — and the protocol between an action, its result and the two runners is
//! stated once, at `__mll_run` in runtime.lua. Three decisions here carry
//! it:
//!
//!   * EVALUATING is not performing. `action_eval_total` says whether an
//!     action expression has anything to evaluate before its first effect
//!     (a bind chain, `pure e`, a host call have not; an `if`, a `case`, a
//!     variable, most calls have). It decides whether a function's value
//!     may be a closure around its whole body (`deferring_actions`) or must
//!     evaluate the selection when applied, and whether a let-bound action
//!     is built on the spot or suspended (`action_binding_ast`).
//!   * PERFORMING goes through a runner, and `action_run_ast` is the one
//!     emitter of a performed action: `tail=false` CONSUMES the result
//!     (the value itself, any pending pure box stripped — a bind RHS, the
//!     left operand of `>>=`), `tail=true` FORWARDS it (`__mll_run_tail`,
//!     whose Lua tail call keeps interprocedural action recursion
//!     constant-stack and may leave at most one pending box for the
//!     consuming site at the chain's root to strip).
//!   * A SCOPE begins after its binder: `bind_chain_block` emits the
//!     right-hand side of `p <- e` before it declares `p`.
//!
//! A `pure e` value escaping to a caller's `__mll_run` is left bare only
//! when forcing it is a harmless no-op AND its type can never be a Lua
//! function (`pure_value_bare_is_safe`); otherwise it is boxed in
//! `__mll_pure` so the runner hands it back untouched. The `*_is_whnf`
//! predicates are claims about the emission arms, must mirror them exactly,
//! and default to conservative.

use crate::tir::*;
use crate::types::Ty;
use super::CodeGen;
use super::function::{LocalRowsSnapshot, VarsSnapshot};
use super::lua::{Block, Expr, Stmt};
use super::names::{sanitize_name};
use super::strictness::{bare_var_alias, strict_binding_safe};

/// The run-position emission arm of an action — see
/// `CodeGen::action_shape`. Borrowed from the classified expression.
enum ActionShape<'a> {
    Pure(&'a TExpr),
    Value,
    PlainValue,
    MaybeAction,
    HostCall { host: &'a HostFn, args: &'a [TExpr] },
    HostTry { host: &'a HostFn, args: &'a [TExpr] },
    Fused { fused: &'static str, head: &'a TExpr, args: Vec<&'a TExpr> },
    Runner,
}

/// An `x <- readSTArray arr i` statement spelled at its site, built in two
/// steps around the binder's declaration (see `try_inline_st_read`): the
/// operands first, the parts that name the binder after it.
enum InlineStRead {
    /// The `__mll_st_read` helper call over the emitted operands.
    Helper(Expr),
    /// The statements forcing an operand in place, the array operand and
    /// the 1-based slot expression of the inline load.
    Inline { pre: Vec<Stmt>, arr: Expr, slot: Expr },
}

impl CodeGen {
    /// A discarded effect as a Lua statement. Lua accepts only a call as an
    /// expression statement; any other shape (a bare value some arm handed
    /// back for an effect-free action) is bound to a throwaway local so the
    /// emitted module always loads — the load-time failure this guards was
    /// a discarded `return $ 5` emitted as the statement `5`.
    fn effect_stmt(action: Expr) -> Stmt {
        match action {
            Expr::Call(..) | Expr::Method(..) => Stmt::Expr(action),
            other => Stmt::Local(vec!["_".to_string()], Some(other)),
        }
    }

    /// The payload `x` of a `pure x` / `return x` action, seen through
    /// parentheses and the `$` spelling (`return $ x`); `None` for every
    /// other action. THE one recogniser of the pure-action shape: every
    /// emitter arm and every claim predicate that treats `pure`/`return`
    /// specially goes through it, so a spelling one arm accepted and
    /// another did not (the `$` form once reached the statement emitter
    /// as a bare payload — a Lua load error) cannot recur.
    pub(super) fn pure_payload(action: &TExpr) -> Option<&TExpr> {
        let mut a = action;
        while let TExprKind::Paren(inner) = &a.kind {
            a = inner.as_ref();
        }
        let is_pure = |f: &TExpr| matches!(&f.kind, TExprKind::Var(n) if n == "pure" || n == "return");
        match &a.kind {
            TExprKind::App(func, arg) if is_pure(func) => Some(arg.as_ref()),
            TExprKind::InfixApp { op, lhs, rhs } if op == "$" && is_pure(lhs) => Some(rhs.as_ref()),
            _ => None,
        }
    }

    /// Whether performing `action` yields a value already in WHNF (a forced
    /// value) rather than a possibly-suspended thunk. A `<-`-bound variable is
    /// marked `concrete` (read force-free downstream) only when this holds.
    ///
    /// This is a claim about what the emitted code produces, so it is made
    /// per emission arm over the SAME classification `action_run_ast` emits
    /// by (`action_shape`): an arm is `true` only where its emission is
    /// provably forced. Adding an arm to the classifier forces a decision
    /// here — the match is exhaustive — instead of leaving a second
    /// hand-kept predicate to drift from the emitter.
    pub(super) fn action_result_is_whnf(&self, action: &TExpr) -> bool {
        match Self::action_shape(action) {
            // The payload is left UNFORCED per the non-strict contract —
            // WHNF only when it is itself provably total.
            ActionShape::Pure(payload) => self.is_cheap_to_force(payload),
            // The value itself, WHNF by construction.
            ActionShape::Value => true,
            // A raw host value (plus decode), never a mata-ll thunk.
            ActionShape::HostCall { .. } => true,
            // `__mll_try` builds its Either table.
            ActionShape::HostTry { .. } => true,
            // Every fused intrinsic result is WHNF except the IORef read:
            // `__mll_st_read` forces the slot it returns, and the ST/IORef
            // writes/news return () or the cell itself — but an IORef slot
            // holds the value AS STORED, possibly a thunk (writeIORef is
            // lazy in the value, modifyIORef stores a suspension) and
            // readIORef hands it back unforced, so that one fused read may
            // hand a raw thunk to its binder.
            ActionShape::Fused { fused, .. } => fused != "__mll_ioref_read",
            // A plain expression, a possibly-action expression through the
            // runner, or a user action through the runner: the result may
            // be a thunk (a user function whose body ends in `pure <expr>`
            // compiles to an action closure whose result `__mll_run`
            // returns UNFORCED). Claiming WHNF here emitted force-free reads
            // of a thunk table; being conservative only costs an idempotent
            // `__force` probe at the use sites.
            ActionShape::PlainValue | ActionShape::MaybeAction | ActionShape::Runner => false,
        }
    }

    /// The emission arm an action takes in run position — ONE classifier
    /// for `action_run_ast` (which emits by it) and `action_result_is_whnf`
    /// (which claims by it), so a claim about what the emitted code
    /// produces can only be made about the arm that produced it. The
    /// arms, in dispatch order:
    ///
    ///   * `Pure`: `return e` / `pure e` (prefix, `$`, parenthesised —
    ///     `pure_payload`); performing yields `e` unforced;
    ///   * `Value`: a literal, constructor or tuple; the value itself;
    ///   * `PlainValue`: a type that is definitely not an action; the
    ///     plain expression;
    ///   * `MaybeAction`: an unresolved type that may be an action; the
    ///     expression through the runner;
    ///   * `HostCall`: an FFI SpecCall; the host call itself, decoded;
    ///   * `HostTry`: a LuaTry SpecCall; the host call under `__mll_try`;
    ///   * `Fused`: a fully applied ST array / IORef intrinsic; the fused
    ///     direct call;
    ///   * `Runner`: everything else — a direct call of a direct-perform
    ///     function's performer, or the runner over the expression.
    ///
    /// Grouping parens are transparent: `(readSTArray arr i)` is the read.
    fn action_shape(action: &TExpr) -> ActionShape<'_> {
        let mut a = action;
        while let TExprKind::Paren(inner) = &a.kind {
            a = inner.as_ref();
        }
        if let Some(payload) = Self::pure_payload(a) {
            return ActionShape::Pure(payload);
        }
        if matches!(&a.kind, TExprKind::Lit(_) | TExprKind::Con(_) | TExprKind::Tuple(_)) {
            return ActionShape::Value;
        }
        if !Self::is_nullary_action_type(&a.ty) {
            return if Self::is_definitely_not_action(&a.ty) {
                ActionShape::PlainValue
            } else {
                ActionShape::MaybeAction
            };
        }
        if let TExprKind::SpecCall { specialized: SpecKind::Io(host), args, .. } = &a.kind {
            return ActionShape::HostCall { host, args };
        }
        if let TExprKind::SpecCall { specialized: SpecKind::Try(host), args, .. } = &a.kind {
            return ActionShape::HostTry { host, args };
        }
        if let Some((fused, head, args)) = Self::st_intrinsic_fused(a) {
            return ActionShape::Fused { fused, head, args };
        }
        ActionShape::Runner
    }

    /// Whether a `pure e` / `return e` value may be emitted as a BARE value in
    /// an escaping-action position — i.e. one that flows out of its defining
    /// function to a caller's `__mll_run`. `__mll_run` must force-and-inspect
    /// an action to tell an action *closure* (call it) from a *value* (return
    /// it); leaving a pure value bare is sound only when that forcing is a
    /// harmless no-op AND the value is never a Lua function that would be
    /// wrongly called. Both hold exactly when `e` is provably WHNF
    /// (`is_cheap_to_force`) and its type's runtime representation is never a
    /// Lua function. Otherwise the value is wrapped in `__mll_pure` so
    /// `__mll_run` hands it back untouched — this is what keeps `mk n = do …;
    /// pure ⊥` from raising at an interprocedural `v <- mk n` bind, and a
    /// returned `pure (\x -> …)` from being called with no arguments.
    pub(super) fn pure_value_bare_is_safe(&self, arg: &TExpr) -> bool {
        Self::ty_never_lua_function(&arg.ty) && self.pure_payload_force_is_total(arg)
    }

    /// Whether `__force` applied to what `arg_ast(arg, false)` emits cannot
    /// bottom — i.e. the emitted form is already WHNF. `arg_ast` suspends a
    /// possibly-⊥ payload in a thunk (so forcing it could raise) EXCEPT for two
    /// forms it emits directly, both provably total to WHNF: a `is_cheap_to_force`
    /// expression, and a TUPLE literal (building the table forces nothing — each
    /// field is independently suspended, so a ⊥ field stays inert until demanded).
    /// For those two, `__mll_run`'s force is a harmless no-op and the value is
    /// safe to leave bare; everything else must be boxed. This mirrors the
    /// arg_ast emission arms exactly.
    pub(super) fn pure_payload_force_is_total(&self, arg: &TExpr) -> bool {
        let mut a = arg;
        while let TExprKind::Paren(inner) = &a.kind {
            a = inner.as_ref();
        }
        matches!(&a.kind, TExprKind::Tuple(_)) || self.is_cheap_to_force(arg)
    }

    /// A type whose every WHNF value is a plain datum (number / string /
    /// boolean / nil / table) and NEVER a Lua function. Deliberately narrow:
    /// only known scalars, unit, lists and tuples qualify. Anything that could
    /// be an arrow, an IO / ST / LuaIO action, a newtype that may wrap a
    /// function (`App` / a non-scalar `Con`), or an unresolved variable is
    /// excluded — a value of such a type may be a Lua closure at runtime, so it
    /// must be boxed rather than handed to `__mll_run`'s function test.
    pub(super) fn ty_never_lua_function(ty: &Ty) -> bool {
        match ty {
            Ty::Unit | Ty::List(_) | Ty::Tuple(_) => true,
            // Integer is the always-boxed bignum (a table under __int_mt —
            // see runtime_integer.lua); ByteString is a Lua string. Neither
            // WHNF is ever a Lua function, so both may escape bare.
            Ty::Con(n) => matches!(
                n.as_str(),
                "Int" | "Number" | "Bool" | "String" | "Ordering" | "Integer" | "ByteString"
            ),
            _ => false,
        }
    }

    /// Build the action produced by `pure arg` / `return arg` in a position
    /// where it may ESCAPE to a caller's `__mll_run` (a function's terminal
    /// action, a discarded statement). The value is left bare when that is
    /// provably safe (see `pure_value_bare_is_safe`) and otherwise wrapped in
    /// `__mll_pure`, which `__mll_run` unwraps without forcing or calling it.
    /// `arg` is still built through the eagerness weighing (`arg_ast`,
    /// non-strict), so a possibly-⊥ payload stays suspended inside the box.
    pub(super) fn pure_action_ast(&mut self, arg: &TExpr) -> Expr {
        if self.pure_value_bare_is_safe(arg) {
            // Refutation mode checks BOTH halves of the bare-escape claim
            // (never a thunk, never a Lua function) at the escape itself —
            // a wrong half misfires only in the caller's `__mll_run`, far
            // from this decision.
            let bare = self.arg_ast(arg, false);
            self.claim_checked("__assert_purebare", bare)
        } else {
            let payload = self.arg_ast(arg, false);
            Expr::call_named("__mll_pure", vec![payload])
        }
    }

    /// Build an action in run-position — the code that PERFORMS an IO/ST
    /// action inside a flattened bind chain. Known action shapes are inlined
    /// to avoid a closure allocation (an `__mll_io:` SpecCall becomes the
    /// Lua call itself, ST primitives their operation, `pure`/`return` the
    /// value); anything else goes through the runner, which forces the
    /// action and calls it (a bare Var naming a zero-arg IO/ST binding is a
    /// deferred function in Lua and needs the call to execute).
    ///
    /// `tail` says what becomes of the RESULT, and is the one place that
    /// decision is taken (the action protocol is stated at `__mll_run` in
    /// the runtime):
    ///
    ///   * `false` — CONSUMED here: the emitted expression is the action's
    ///     value itself, unforced and with no box on it. It is bound to a
    ///     `<-` variable, handed to the continuation of `>>=`, or returned
    ///     from a closure that is itself an action. Every arm that may
    ///     meet a box emits the consuming `__mll_run`; a syntactic
    ///     `pure e` is consumed on the spot — its payload is the result,
    ///     so no box is ever built for it.
    ///   * `true` — FORWARDED: a `return`-position terminal, or an effect
    ///     statement whose result is discarded. The emitted expression is
    ///     a result in the runners' range (at most one pending box): the
    ///     forwarding `__mll_run_tail`, which tail-calls the action
    ///     closure — what turns interprocedural action recursion (`mapM_ f
    ///     (x:xs) = f x >> mapM_ f xs`) into a constant-stack Lua
    ///     tail-call chain — or, for `pure e`, the payload boxed unless it
    ///     may travel bare (`pure_action_ast`).
    ///
    /// A consumer that took the forwarded form by mistake received the
    /// box where it wanted the value: `pure (greet "a") >>= putStrLn`
    /// printed a table address (Q41). There is no second emitter of a
    /// consumed result to pick wrongly now.
    pub(super) fn action_run_ast(&mut self, expr: &TExpr, tail: bool) -> Expr {
        let runner = if tail { "__mll_run_tail" } else { "__mll_run" };
        match Self::action_shape(expr) {
            // pure(x) / return(x): performing it just yields x — and yields it
            // UNFORCED, per the eagerness contract (`return ⊥` must not raise
            // until the value is demanded). arg_ast with strict=false suspends
            // a possibly-⊥ x in a thunk and leaves a provably-total x
            // (literal, concrete var, constructor of such) eager, so the
            // common `return 0` stays a bare value while `return (error
            // "x")` / `return (n `div` 0)` become inert. A bind site marks the
            // resulting `<-` variable concrete only when this yields WHNF
            // (see action_result_is_whnf, which claims by the same arm).
            ActionShape::Pure(payload) if tail => self.pure_action_ast(payload),
            ActionShape::Pure(payload) => self.arg_ast(payload, false),
            ActionShape::Value => self.expr_ast(expr),
            // The type is concretely non-IO (resolved to a known type):
            // a plain expression.
            ActionShape::PlainValue => self.expr_ast(expr),
            // The type is unresolved (e.g. a where-clause function with an
            // uninferred return type): defensively wrap with the runner,
            // since this may be a bind chain where the expression must be
            // an action.
            ActionShape::MaybeAction => {
                let e = self.expr_ast(expr);
                Expr::call_named(runner, vec![e])
            }
            // IO SpecCall: inline the Lua call directly (skip closure). The
            // host's raw Lua result (arrays, dicts, nested records, the n
            // return values of a declared tuple) is converted into the
            // mata-ll representation before it reaches mata-ll code, by
            // the decision every FFI form shares (`ffi_result`).
            ActionShape::HostCall { host, args } => {
                let (res, call) = self.ffi_host_call(host, args, &expr.ty);
                Self::ffi_result_ast(&res, call)
            }
            ActionShape::HostTry { host, args } => self.ffi_try_call_ast(host, args, &expr.ty),
            // Fully-applied ST intrinsic in run-once position: emit the
            // effect directly, skipping the action-closure allocation and
            // the __mll_run dispatch. This path is only reached where an
            // action runs exactly once, in order, so this is safe by
            // construction. See st_intrinsic_fused.
            ActionShape::Fused { fused, head, args: fargs } => {
                // Per-argument strictness of the intrinsic, from the family's
                // one table (crate::intrinsics). An array/ref and an index
                // are ALWAYS forced — you cannot allocate, read, or write
                // through a thunk — so passing them eagerly is sound and, on
                // the tracker's hot loop (four writes per note, every audio
                // frame), removes a thunk allocation per index expression
                // like `ch * 14 + off`. The *stored value* and the
                // initializer stay LAZY: a slot holds the value as stored
                // (GHC's boxed STArray — `writeSTArray a i undefined` never
                // read is silent; writeIORef likewise), so the value argument
                // is suspended like any lazy argument and forced by the read
                // that demands it. The first-class closures and the demand
                // rows read the same table, so no twin of this mask exists.
                let strict_mask: &[bool] = crate::intrinsics::st_intrinsic_by_fused(fused)
                    .map(|i| i.mask)
                    .unwrap_or(&[]);
                let mut cargs = Vec::new();
                for (i, a) in fargs.iter().enumerate() {
                    let strict = strict_mask.get(i).copied().unwrap_or(false);
                    cargs.push(self.arg_ast(a, strict));
                }
                // The fused helper calls a modifier with the runtime's arity,
                // exactly like the closure form (adapt_runtime_args).
                let tys: Vec<&Ty> = fargs.iter().map(|a| &a.ty).collect();
                let cargs = self.adapt_runtime_args(head, cargs, &tys);
                Expr::call_named(fused, cargs)
            }
            ActionShape::Runner => {
                // A saturated call to a module-level DIRECT-PERFORM function
                // (see direct_perform_arity / direct_perform_fns) runs its
                // performer here: the call itself performs and returns a
                // result in the runners' range, on which the forwarding
                // runner is the identity. So in a forwarding position the
                // call returns bare: `return performer(...)` is the exact
                // syntactic form Lua's tail-call elimination reclaims the
                // frame for, and it skips the runner re-application whose
                // `__force` would evaluate a thunk `pure` payload GHC never
                // forces on unwind. The callee may be the function being
                // emitted (self-recursion) or ANY other direct-perform
                // function (mutual recursion, `f` ↔ `g`): the invariant is
                // the callee's, not the caller's — the callee's single
                // pending consumer application simply becomes this
                // function's (the one-root-application invariant; see the
                // __mll_run contract comment in the runtime), and every
                // forwarding position (a direct-perform body's terminal, a
                // first-class action closure's terminal, a discarded effect
                // statement) delivers its value to exactly one consumer
                // application. A consuming position keeps the runner around
                // the performing call (it strips the pending box).
                // Builders (multi-clause IO functions, the two-level shape;
                // ST closures) are never in the map and keep their runner,
                // which performs the action closure they return.
                if let Some((name, args)) = self.direct_perform_callee(expr) {
                    if args.is_empty() {
                        // Arity 0: the name denotes the action closure
                        // itself, spelled as a call in a forwarding position.
                        let e = self.expr_ast(expr);
                        if tail && matches!(&e, Expr::Name(n) if *n == self.lua_ref(&sanitize_name(name))) {
                            return Expr::call(e, vec![]);
                        }
                        return Expr::call_named(runner, vec![e]);
                    }
                    let call = self.perform_call_ast(name, &args);
                    return if tail { call } else { Expr::call_named(runner, vec![call]) };
                }
                // General IO/ST action: the runner handles both direct
                // values and action closures (function or value). The
                // action is performed right here, so a call that builds it
                // passes its arguments by the callee's RUN row — the one
                // call site that may (`run_call`, `call_site_strict_row`).
                let mut node = expr;
                while let TExprKind::Paren(inner) = &node.kind {
                    node = inner.as_ref();
                }
                let saved = self.run_call.replace(node as *const TExpr as usize);
                let e = self.expr_ast(expr);
                self.run_call = saved;
                Expr::call_named(runner, vec![e])
            }
        }
    }

    /// The saturated call to a performer in action-run position: the
    /// arguments of `name`'s performer under the performer's own calling
    /// convention — its demand row and convention row, exactly as a
    /// general call site applies them, since this call RUNS the body those
    /// rows describe — passed to the performer slot. Reached only through
    /// `direct_perform_callee`, which checked that `name` is the un-shadowed
    /// module-level function and the call is saturated. Every other call
    /// of the function reaches its action builder (see splits_performer).
    fn perform_call_ast(&mut self, name: &str, args: &[&TExpr]) -> Expr {
        let slot = *self
            .performer_slots
            .get(name)
            .expect("a direct-perform function with parameters has a performer slot");
        let strict_row = self.demand_info.strict_params.get(name).cloned();
        let conv_row = self.param_conv.get(name).cloned();
        let mut cargs = Vec::with_capacity(args.len());
        for (i, a) in args.iter().enumerate() {
            let site_forced = conv_row.as_ref().is_some_and(|r| matches!(
                r.get(i), Some(super::analysis::ParamConv::SiteForced)));
            let strict = strict_row.as_ref().is_some_and(|r| r.get(i).copied().unwrap_or(false));
            cargs.push(if site_forced {
                self.site_forced_arg_ast(a)
            } else {
                self.arg_ast(a, strict)
            });
        }
        Expr::call(Expr::name(Self::performer_ref_of_slot(slot)), cargs)
    }

    /// If `expr` is a SATURATED call to a module-level direct-perform
    /// function (`direct_perform_fns`, seeded by module_stmts before any
    /// body is emitted), its name and arguments: an application spine
    /// (grouping parens transparent, `f a $ b` read as `f a b`) whose head
    /// is a `Var` spelling an un-shadowed name in the map, applied to
    /// exactly that entry's parameter count. Shadowing check: a local
    /// binding of the same name is a first-class value whose emission arm
    /// this claim knows nothing about — the test is the same `local_vars`
    /// membership `lua_ref` resolves references by. Partial applications
    /// (a closure value, not a perform), over-applications and SpecCall
    /// spines (runtime/FFI protocols, never a compiled function) report
    /// `None` and keep the runner.
    fn direct_perform_callee<'e>(&self, expr: &'e TExpr) -> Option<(&'e str, Vec<&'e TExpr>)> {
        let (name, args) = self.call_spine(expr)?;
        let arity = *self.direct_perform_fns.get(name)?;
        (args.len() == arity && !self.local_vars.contains(&sanitize_name(name)))
            .then_some((name, args))
    }

    /// The value of a first-class action binding (`let`/`where`/do-`let`
    /// with an action-typed RHS), and whether it is bound in WHNF.
    ///
    /// An action binding is a lazy binding like any other: its value is
    /// the action VALUE the right-hand side evaluates to — never a
    /// performed result — and it is evaluated at most once, when the
    /// binding is first forced or first performed. So `let a = error "x"
    /// :: IO ()` raises when `a` is `seq`ed and never when it is unused,
    /// `let a = if c then p else q` picks its branch once however often
    /// `a` runs, and every run of `a` performs the picked action again
    /// (the runner calls the action closure the binding holds).
    ///
    /// Two emissions: a right-hand side with nothing to evaluate
    /// (`action_eval_is_total` — a bind chain, `pure e`, a saturated call
    /// of a deferring builder) is its own value, built on the spot and
    /// bound concrete; anything else is suspended in a memoizing thunk of
    /// its value-position emission, like every other lazy binding.
    /// `eager_ok` is the group's `strict_binding_safe` verdict: building
    /// the value now reads its arguments' variables now, which must not be
    /// a sibling of a recursive group that is still unassigned (the
    /// thunk reads them only when forced).
    ///
    /// (The binding was once a closure that ran its right-hand side on
    /// every perform — `function() return __mll_run(rhs) end`. That closure
    /// is WHNF whatever the right-hand side is, so `seq` on the binding
    /// evaluated nothing — Q15, GHC raises — and the selecting computation
    /// ran once per perform instead of once.)
    pub(super) fn action_binding_ast(&mut self, body: &TExpr, eager_ok: bool) -> (Expr, bool) {
        let saved_rd =
            std::mem::replace(&mut self.cur_result_demand, crate::demand::Demand::Head);
        let total = eager_ok && self.action_eval_is_total(body);
        let value = self.expr_ast(body);
        self.cur_result_demand = saved_rd;
        if total { (value, true) } else { (Expr::thunk(value), false) }
    }

    /// Is `expr` a saturated call of a DEFERRING action builder — a
    /// performer / action-builder pair whose builder only allocates the
    /// closure that calls the performer (`deferring_actions`)? Its
    /// value-position emission is that builder call — its arguments are
    /// passed lazily — so evaluating it is total and yields WHNF. A
    /// builder that evaluates (the function's body selects its action
    /// with an `if`, a `case`, a call) is an ordinary call: it may
    /// diverge, and is suspended wherever a lazy position suspends a call.
    /// Inline candidates are excluded: their call site re-emits the body
    /// instead of calling the builder.
    pub(super) fn is_builder_call(&self, expr: &TExpr) -> bool {
        if !Self::is_nullary_action_type(&expr.ty) {
            return false;
        }
        let Some((name, args)) = self.call_spine(expr) else { return false };
        self.call_reaches_builder(name)
            && self.deferring_actions.contains(name)
            && !self.inline_fns.contains_key(name)
            && self.fixed_arity.get(name) == Some(&args.len())
    }

    /// Register, for the clause result `result` of a function that BUILDS
    /// its action when called, the action closures it returns and the
    /// parameters each may force when it starts to run.
    ///
    /// `vars` are the clause's parameter variables that the function's RUN
    /// row proves forced on every run and its evaluation row does not —
    /// read only by statements, so the function leaves them lazy when it
    /// is applied. A performer forces such a parameter at entry and reads
    /// it bare; here the same force belongs to the START OF THE RUN, which
    /// is the entry of whichever closure the clause selects. Those
    /// closures are found by position: the result itself, through the
    /// branches of an `if`/`case` and the body of a `let` that are
    /// evaluated at build, down to each bind chain (or closure-form
    /// `let`) — the nodes `bind_chain_block` is entered with in run mode.
    /// A closure in any other position (an argument, a binding, a
    /// continuation) is not a run of the function and is not registered.
    /// A variable rebound on the way (a `let`, a `case` pattern) no
    /// longer names the parameter and is dropped for that subtree.
    pub(super) fn register_run_entry_forces(&mut self, result: &TExpr, vars: &[String]) {
        if vars.is_empty() {
            return;
        }
        let mut e = result;
        while let TExprKind::Paren(inner) = &e.kind {
            e = inner.as_ref();
        }
        if !Self::is_nullary_action_type(&e.ty) {
            return;
        }
        let without = |vars: &[String], bound: &dyn Fn(&str) -> bool| -> Vec<String> {
            vars.iter().filter(|v| !bound(v.as_str())).cloned().collect()
        };
        match &e.kind {
            TExprKind::InfixApp { op, .. } if op == ">>=" || op == ">>" => {
                self.run_entry_forces.insert(e as *const TExpr as usize, vars.to_vec());
            }
            TExprKind::Let { binds, body } => {
                let rest = without(vars, &|v| binds.iter().any(|b| sanitize_name(&b.name) == v));
                if self.action_eval_is_total(e) {
                    self.run_entry_forces.insert(e as *const TExpr as usize, rest);
                } else {
                    self.register_run_entry_forces(body, &rest);
                }
            }
            TExprKind::If { then_branch, else_branch, .. } => {
                self.register_run_entry_forces(then_branch, vars);
                self.register_run_entry_forces(else_branch, vars);
            }
            TExprKind::Case { branches, .. } => {
                for b in branches {
                    let mut bound = std::collections::HashSet::new();
                    b.pattern.for_each_var(&mut |v| { bound.insert(sanitize_name(v)); });
                    let rest = without(vars, &|v| bound.contains(v));
                    if let Some(body) = &b.body {
                        self.register_run_entry_forces(body, &rest);
                    }
                    for g in &b.guards {
                        self.register_run_entry_forces(&g.body, &rest);
                    }
                }
            }
            _ => {}
        }
    }

    /// `action_eval_total` at an emission site: names resolve against the
    /// live scope (`is_local_shadowed`) and the module's deferring
    /// definitions.
    pub(super) fn action_eval_is_total(&self, expr: &TExpr) -> bool {
        self.action_eval_is_total_under(expr, &|_| false)
    }

    /// `action_eval_is_total` for an expression whose scope has binders
    /// that are not registered yet — a clause result asked about before
    /// the clause's where group is emitted (`also_bound`).
    pub(super) fn action_eval_is_total_under(
        &self,
        expr: &TExpr,
        also_bound: &dyn Fn(&str) -> bool,
    ) -> bool {
        Self::action_eval_total(
            expr,
            &|n| also_bound(n) || self.is_local_shadowed(n),
            &|name, n_args| {
                self.deferring_actions.contains(name)
                    && !self.inline_fns.contains_key(name)
                    && self.fixed_arity.get(name) == Some(&n_args)
            },
        )
    }

    /// NOTHING TO EVALUATE BEFORE THE FIRST EFFECT. Is evaluating the
    /// action-typed `expr` to WHNF free of computation — so that deferring
    /// its whole evaluation into its performance cannot be told apart
    /// from evaluating it first? GHC evaluates an action expression like
    /// any other: `m >>= k`, `m >> k` and `pure e` are values already (IO
    /// and ST are newtypes over a function; their bind builds that
    /// function and evaluates neither operand), while an `if`, a `case`,
    /// a variable or a call must be evaluated to find the action it
    /// denotes. So the total shapes are exactly:
    ///
    ///   * a bind chain (`>>=`, `>>`) and `pure e` / `return e`;
    ///   * a host call (an FFI import's action performs the call, and
    ///     marshals its arguments, when it is run) and a fully applied ST
    ///     array / IORef intrinsic (the runtime builders allocate their
    ///     closure and read nothing);
    ///   * `let … in e` with `e` total (a `let` evaluates its body, and
    ///     the bindings are lazy);
    ///   * a saturated call of a module-level definition that is itself
    ///     deferring — by a plain spine or, for one that takes
    ///     dictionaries, a dictionary call — or a reference to such a
    ///     nullary one (`deferring`, asked with the name and the value
    ///     argument count).
    ///
    /// Everything else — notably a local variable, which may be bound to
    /// a bottom — reports false. `shadowed` says whether a name is a
    /// local binder at this point; a shadowed `pure`, operator or callee
    /// is an unknown local value.
    pub(super) fn action_eval_total(
        expr: &TExpr,
        shadowed: &dyn Fn(&str) -> bool,
        deferring: &dyn Fn(&str, usize) -> bool,
    ) -> bool {
        let mut a = expr;
        while let TExprKind::Paren(inner) = &a.kind {
            a = inner.as_ref();
        }
        if Self::pure_payload(a).is_some() {
            return !shadowed("pure") && !shadowed("return") && !shadowed("$");
        }
        match &a.kind {
            TExprKind::InfixApp { op, .. } if op == ">>=" || op == ">>" => !shadowed(op),
            TExprKind::SpecCall {
                specialized: SpecKind::Io(_) | SpecKind::Try(_) | SpecKind::IoPcall(_),
                ..
            } => true,
            TExprKind::Let { binds, body } => {
                let bound = |n: &str| shadowed(n) || binds.iter().any(|b| b.name == n);
                Self::action_eval_total(body, &bound, deferring)
            }
            // A saturated call of a deferring definition that takes
            // dictionaries (`print x` at a type: `print dict x`): the
            // dictionaries are total constructions, the value arguments
            // are passed lazily, and the builder allocates its closure.
            TExprKind::DictCall { func_name, value_args, .. } => {
                !shadowed(func_name) && deferring(func_name, value_args.len())
            }
            _ => {
                if let Some((_, head, _)) = Self::st_intrinsic_fused(a)
                    && let TExprKind::Var(n) = &head.kind
                {
                    return !shadowed(n);
                }
                // An application spine headed by a name (`f a $ b` read as
                // `f a b`), or the bare name of a nullary definition.
                let mut n_args = 0usize;
                let mut f = a;
                loop {
                    match &f.kind {
                        TExprKind::Paren(inner) => f = inner.as_ref(),
                        TExprKind::App(inner_f, _) => {
                            n_args += 1;
                            f = inner_f.as_ref();
                        }
                        TExprKind::InfixApp { op, lhs, .. } if op == "$" && !shadowed(op) => {
                            n_args += 1;
                            f = lhs.as_ref();
                        }
                        TExprKind::Var(n) => return !shadowed(n) && deferring(n, n_args),
                        _ => return false,
                    }
                }
            }
        }
    }

    /// The head name and arguments (in order) of an application spine
    /// headed by a `Var`: grouping parens are transparent and `f $ x` is
    /// the application `f x` (the Prelude `$`, not a local operator of
    /// that name); `None` for any other head.
    fn call_spine<'e>(&self, expr: &'e TExpr) -> Option<(&'e str, Vec<&'e TExpr>)> {
        let mut rev: Vec<&TExpr> = Vec::new();
        let mut f = expr;
        loop {
            match &f.kind {
                TExprKind::Paren(inner) => f = inner.as_ref(),
                TExprKind::App(inner_f, a) => {
                    rev.push(a.as_ref());
                    f = inner_f.as_ref();
                }
                TExprKind::InfixApp { op, lhs, rhs } if op == "$" && !self.is_local_shadowed(op) => {
                    rev.push(rhs.as_ref());
                    f = lhs.as_ref();
                }
                TExprKind::Var(n) => {
                    rev.reverse();
                    return Some((n, rev));
                }
                _ => return None,
            }
        }
    }

    pub(super) fn is_nullary_action_type(ty: &Ty) -> bool {
        matches!(ty, Ty::IO(_) | Ty::LuaIO(_, _))
            || matches!(ty, Ty::App(f, _) if matches!(f.as_ref(),
                Ty::App(c, _) if matches!(c.as_ref(), Ty::Con(n) if n == "ST")))
    }

    /// Returns true if the type is definitely NOT an IO/ST action.
    /// Unresolved type variables and type applications with variable
    /// heads return false (they might be actions).
    pub(super) fn is_definitely_not_action(ty: &Ty) -> bool {
        matches!(ty,
            Ty::Con(_) | Ty::Arrow(..) | Ty::List(_) | Ty::Unit
            | Ty::Forall(_, _) | Ty::Skolem(..))
    }

    /// If `expr` is a *fully applied* call to a known ST array intrinsic,
    /// return the closure-free runtime function name, the head reference
    /// (the intrinsic's Var, at its use-site type) and the argument list.
    ///
    /// In run-once position (a do-block bind chain), `readSTArray arr i`
    /// compiles to `__mll_run(__mll_ma_read(arr, i))`, where `__mll_ma_read`
    /// allocates an action closure that `__mll_run` immediately calls. The
    /// fused `__mll_st_*` functions perform the effect directly and return
    /// the value, so the caller can emit a single direct call — no closure
    /// allocation, no `__mll_run` dispatch. See
    /// experiments/tracker/PERF-REGRESSION.md.
    ///
    /// Returns None for partial applications (an Arrow, never in action
    /// position), first-class action references (`__mll_run(<var>)`), and
    /// non-intrinsics — all of which keep the closure form.
    pub(super) fn st_intrinsic_fused(expr: &TExpr) -> Option<(&'static str, &TExpr, Vec<&TExpr>)> {
        let mut args: Vec<&TExpr> = Vec::new();
        let mut f = expr;
        while let TExprKind::App(inner_f, inner_arg) = &f.kind {
            args.push(inner_arg.as_ref());
            f = inner_f.as_ref();
        }
        args.reverse();
        let name = match &f.kind {
            TExprKind::Var(n) => n.as_str(),
            _ => return None,
        };
        // One table for the family (crate::intrinsics): the fused name and
        // the arity — the mask length — of every ST array and IORef
        // intrinsic. (IO's bind runs its continuation exactly once, like
        // ST's, so the IORef intrinsics fuse the same way.)
        let i = crate::intrinsics::st_intrinsic(name)?;
        let (fused, arity) = (i.fused, i.mask.len());
        if args.len() == arity {
            Some((fused, f, args))
        } else {
            None
        }
    }

    /// Check if a function type's return type is an IO/ST action.
    pub(super) fn returns_action(ty: &Ty) -> bool {
        match ty {
            Ty::Arrow(_, ret, _) => Self::returns_action(ret),
            _ => Self::is_nullary_action_type(ty),
        }
    }

    /// Check if a function type's return type is specifically an ST action.
    pub(super) fn returns_st(ty: &Ty) -> bool {
        match ty {
            Ty::Arrow(_, ret, _) => Self::returns_st(ret),
            _ => Self::is_st_type(ty),
        }
    }

    /// Emit an expression that sits in TAIL position — i.e. its value becomes
    /// the enclosing function's result via `return <expr>`.
    ///
    /// TAIL-CALL CONTRACT (this is the single place the property is enforced):
    /// Lua performs a proper, stack-frame-replacing tail call *only* for the
    /// exact syntactic form `return <functioncall>`. Wrapping the call in
    /// parentheses — `return (f(x))` — is NOT a tail call: the parentheses
    /// truncate the call to a single value and Lua keeps the current frame, so
    /// deeply tail-recursive functions overflow the stack. mata-ll functions
    /// always denote a single value, so source-level and desugarer-introduced
    /// parentheses are semantically transparent here; stripping them turns
    /// `return (f x)` into `return f(x)` and lets Lua reclaim the frame.
    ///
    /// Every genuine tail position (function-clause bodies, guard results,
    /// if/case branch results, let-body results, lambda bodies) funnels its
    /// result expression through this helper, so the tail-call property holds
    /// uniformly rather than being re-derived per construct. Note the caller
    /// still emits the literal `return `/`\n`; this only strips the wrappers
    /// and dispatches to the right emitter.
    ///
    /// Nested tail calls compose: `return (function() ... return f(x) end)()`
    /// (the IIFE that if/case/let expressions lower to) is itself a tail call
    /// to the closure, and the closure tail-calls `f`, so the whole chain runs
    /// in constant stack — which is why only the paren wrapper, not the IIFE,
    /// has to be stripped.
    ///
    /// Action terminals (`inside_action`) keep the property through the
    /// runner: `return __mll_run_tail(a)` tail-calls the forwarding runner,
    /// which tail-calls the action closure — so IO/ST recursion that crosses
    /// a function boundary per step (`mapM_`, a recursive `loop n`) is also
    /// constant-stack. See action_run_ast and the runtime's __mll_run
    /// contract comment.
    pub(super) fn tail_ast(&mut self, expr: &TExpr, inside_action: bool) -> Expr {
        let mut e = expr;
        while let TExprKind::Paren(inner) = &e.kind {
            e = inner.as_ref();
        }
        if inside_action {
            // Action terminal: run through the FORWARDING runner, whose
            // function arm is a bare `return action()` — so the whole
            // `return __mll_run_tail(a)` emission is a two-step tail chain
            // and recursive action sequencing runs in constant stack. Any
            // pending pure box rides through to the consuming site at the
            // chain's root (see action_run_ast).
            self.action_run_ast(e, true)
        } else {
            self.expr_ast(e)
        }
    }

    /// Flatten a monadic bind chain (from do-notation) into sequential
    /// local statements.
    /// When `inside_action` is true, terminal IO expressions are performed
    /// (called with `()`) because we're inside a do-block action closure.
    /// When false (regular function body), IO actions are returned as-is.
    /// `modifyIORef' r (\v -> E)` in DISCARDED statement position: emit the
    /// runtime helper's own steps flat — read the cell, bind the raw
    /// payload, write back the forced body — with the lambda body spliced
    /// in place, so no argument closure is allocated per execution. Inside
    /// a converted IO self-loop that closure was the last per-iteration
    /// allocation (a LuaJIT FNEW trace breaker). Semantics are exactly
    /// `__mll_ioref_modify_strict`'s: the payload local stays
    /// NON-concrete (modify' hands the function the raw thunk-or-value,
    /// and the body's uses force it), and the stored result is forced to
    /// WHNF. The `do … end` scope keeps the spliced names from shadowing
    /// later statements; `__mll_mc` cannot collide with user locals (the
    /// `__mll_` namespace is reserved by the name-collision check).
    fn try_fused_ioref_modify_stmts(&mut self, expr: &TExpr) -> Option<Vec<Stmt>> {
        let (fused, _, fargs) = Self::st_intrinsic_fused(expr)?;
        if fused != "__mll_ioref_modify_strict" || fargs.len() != 2 {
            return None;
        }
        let mut f = fargs[1];
        while let TExprKind::Paren(inner) = &f.kind {
            f = inner.as_ref();
        }
        // A section over an operand that is work is its lambda under a
        // `let` binding the operand (`modifyIORef' r (+ f x)`, see
        // `modules.rs` `Rename::section`). The function is applied exactly
        // once here, so the binding is inlined into the lambda body
        // (`inline_single_use_let`): the operand is evaluated where the
        // body's one use of it would have forced it — the spliced form
        // of the operand spelled inside the lambda.
        let inlined;
        if let TExprKind::Let { binds, body } = &f.kind
            && let TExprKind::Lambda { params, body: lambda_body } = &body.kind
        {
            inlined = TExpr::new(
                TExprKind::Lambda {
                    params: params.clone(),
                    body: Box::new(Self::inline_single_use_let(binds, lambda_body)?),
                },
                body.ty.clone(),
            );
            f = &inlined;
        }
        let TExprKind::Lambda { params, body } = &f.kind else { return None };
        if params.len() != 1 {
            return None;
        }
        let vname = sanitize_name(&params[0].0);
        let saved_rd = std::mem::replace(
            &mut self.cur_result_demand, crate::demand::Demand::Head);
        let cell = self.forced_ast(fargs[0]);
        let scope = VarsSnapshot::capture(self);
        self.bind_local_name(&vname);
        let rhs = self.forced_ast(body);
        scope.restore(self);
        self.cur_result_demand = saved_rd;
        Some(vec![Stmt::Do(Block(vec![
            Stmt::Local(vec!["__mll_mc".into()], Some(cell)),
            Stmt::Local(vec![vname], Some(Expr::index(Expr::name("__mll_mc"), "[1]"))),
            Stmt::Assign("__mll_mc[1]".into(), rhs),
        ]))])
    }

    /// `x <- readSTArray arr i` in a bind chain, spelled INLINE at its site
    /// instead of as a call to the `__mll_st_read` helper:
    ///
    /// ```text
    /// local x = arr[i + 1]
    /// if __mll_getmt(x) == __thunk_mt then x = __mll_st_settle(arr, i + 1, x) end
    /// ```
    ///
    /// `None` for any other action. For a read: its operands, emitted
    /// here — before the binder is declared, since they are the
    /// statement's right-hand side (see the scope note in
    /// `bind_chain_block`) — from which `inline_st_read_parts` builds the
    /// statements that precede the declaration (an operand's in-place
    /// force, see below), the declaration's RHS and the settle statement
    /// once the bound name's Lua reference is known. The array and index
    /// expressions appear twice (the load, the settle arm), so
    /// the inline form is taken only when both EMITTED expressions are
    /// duplicable (`lua_expr_duplicable`: a name, a literal, arithmetic or
    /// a force over those — every ST index in practice, including an
    /// inlined index function's arithmetic, which the source shape does
    /// not show); the second copy is evaluated only on the thunk arm. Any
    /// other shape keeps the helper call, built from the same emitted
    /// operands (`(call, None)`).
    ///
    /// Same effect as the helper (the slot forced and written back, the
    /// value bound WHNF — `action_result_is_whnf` claims it), different
    /// shape for the JIT. A slot holds a number or, between a store and
    /// its first read, a thunk, so the read is polymorphic on the loaded
    /// type. As a shared helper called from interpreted code that
    /// polymorphism sat in a LuaJIT function-root trace: the trace was
    /// specialized to whichever slot type the recording call loaded, and
    /// the other type exited it on every call — the side traces from that
    /// exit return into the caller, run into an uncompilable shape there
    /// and abort, so the exit falls back to the interpreter for good.
    /// Which type got recorded was decided by hotcount-hash collisions
    /// under ASLR: the tracker canary ran at 8x or 6.6x per run. With the
    /// load in the caller's own bytecode the split lives where side
    /// traces can attach (inside the caller's loop) or costs nothing (an
    /// interpreted caller), and each read is one call fewer on every VM.
    ///
    /// The bound name is assigned twice by this shape (the declaration,
    /// the settle arm); thunklift settles it once the settle statement
    /// has passed, so a later suspension capturing it still lifts.
    ///
    /// OPERAND DELIVERY. The emitted code reads both operands itself — it
    /// indexes the array and adds to the index — so this site delivers
    /// them in WHNF (`site_forced_arg_ast`: raw where the emission
    /// already proves it, under one `__force` otherwise); the raw
    /// bare-variable shortcut of `arg_ast(…, true)` is for a callee that
    /// forces the position on every path, and here there is no callee. A
    /// lazy `i` (a loop's suspended `i + 1`) was added to as a thunk
    /// table, a lazy `arr` (a `let` picking between two handles) was
    /// indexed as one. An operand that is a non-concrete LOCAL is forced
    /// in place instead of per use (`forced_local_in_place`): the handle
    /// of an ST loop is such a local on every iteration (an action
    /// builder's parameters have no run-time strictness row), and a
    /// `__force` per read on the tracker's mixer loop cost a tenth of the
    /// canary.
    fn try_inline_st_read(&mut self, action: &TExpr) -> Option<InlineStRead> {
        let mut a = action;
        while let TExprKind::Paren(inner) = &a.kind {
            a = inner.as_ref();
        }
        let (fused, _, fargs) = Self::st_intrinsic_fused(a)?;
        if fused != "__mll_st_read" || fargs.len() != 2 {
            return None;
        }
        // Both positions are strict (the `__mll_st_read` row of the fused
        // strictness masks): an array and an index are always forced —
        // by THIS emission (see the operand-delivery note above).
        let arr = self.site_forced_arg_ast(fargs[0]);
        let idx = self.site_forced_arg_ast(fargs[1]);
        if !Self::lua_expr_duplicable(&arr) || !Self::lua_expr_duplicable(&idx) {
            // The helper call IS a callee that forces (`__mll_st_read`
            // forces its array and its index before use), so each operand
            // goes raw here — the site force, when one was added, is the
            // one the helper repeats; peeling it hands the helper exactly
            // what `arg_ast(…, true)` would have built.
            let arr = Self::without_site_force(arr);
            let idx = Self::without_site_force(idx);
            return Some(InlineStRead::Helper(Expr::call_named(fused, vec![arr, idx])));
        }
        let mut pre = Vec::new();
        let arr = self.forced_local_in_place(fargs[0], arr, &mut pre);
        let idx = self.forced_local_in_place(fargs[1], idx, &mut pre);
        let slot = Self::st_slot_index(idx);
        Some(InlineStRead::Inline { pre, arr, slot })
    }

    /// The declaration's RHS and the settle statement of an inline ST read
    /// (see `try_inline_st_read`), once the bound name is declared and its
    /// Lua reference `xref` is known. The operands were emitted before the
    /// declaration — they belong to the statement's right-hand side, where
    /// the binder is not in scope — and only the settle arm names it.
    fn inline_st_read_parts(read: InlineStRead, xref: &str) -> (Vec<Stmt>, Expr, Option<Stmt>) {
        match read {
            InlineStRead::Helper(call) => (vec![], call, None),
            InlineStRead::Inline { pre, arr, slot } => {
                let mut slot_s = String::new();
                slot.render(0, &mut slot_s);
                let load = Expr::index(arr.clone(), format!("[{slot_s}]"));
                let x = Expr::name(xref);
                let cond = Expr::binop(
                    "==",
                    Expr::call_named("__mll_getmt", vec![x.clone()]),
                    Expr::name("__thunk_mt"),
                );
                let settle = Expr::call_named("__mll_st_settle", vec![arr, slot, x]);
                let stmt = Stmt::If {
                    cond,
                    then_b: Block(vec![Stmt::Assign(xref.to_string(), settle)]),
                    elseifs: vec![],
                    else_b: None,
                };
                (pre, load, Some(stmt))
            }
        }
    }

    /// An emitter-read operand that is a non-concrete LOCAL variable,
    /// delivered as `__force(x)` by `site_forced_arg_ast`, is forced IN
    /// PLACE instead: the statement `x = __force(x)` goes before the read
    /// and the operand becomes the bare `x`, claimed concrete for the rest
    /// of the enclosing bind chain (`chain_forced_locals`, withdrawn when
    /// the chain closes). Same force at the same point — the variable
    /// denoted a thunk-or-value and now denotes the value that thunk
    /// memoized, which every reader of the variable (a later statement, a
    /// closure created after this point) would have obtained by forcing
    /// it — so the bare reads that follow are the forces they replace,
    /// run once. The assignment is to the variable's own Lua reference (a
    /// local, or a spill slot); thunklift knows the shape (`x =
    /// __force(x)` leaves the variable's value unchanged, see
    /// `is_inplace_force` there) and keeps lifting suspensions over the
    /// variable across it. Any other delivery (a concrete variable, an
    /// expression, a module-level name) is returned unchanged.
    fn forced_local_in_place(&mut self, operand: &TExpr, delivered: Expr, pre: &mut Vec<Stmt>) -> Expr {
        let mut o = operand;
        while let TExprKind::Paren(inner) = &o.kind {
            o = inner.as_ref();
        }
        let TExprKind::Var(name) = &o.kind else { return delivered };
        let sname = sanitize_name(name);
        if !self.local_vars.contains(&sname) || self.concrete_vars.contains(&sname) {
            return delivered;
        }
        let lref = self.lua_ref(&sname);
        let is_force_of_lref = matches!(&delivered,
            Expr::Call(f, args) if matches!(f.as_ref(), Expr::Name(n) if n == "__force")
                && args.len() == 1
                && matches!(&args[0], Expr::Name(a) if *a == lref));
        if !is_force_of_lref {
            return delivered;
        }
        pre.push(Stmt::Assign(lref.clone(), delivered));
        self.concrete_vars.insert(sname.clone());
        self.chain_forced_locals.push(sname);
        Expr::name(lref)
    }

    /// The operand without the one `__force` a site delivery wrapped around
    /// it, for a position that is handed on to a runtime function which
    /// forces it itself (`__mll_st_read`): `__force(__force(x))` is
    /// `__force(x)`, so the peel is exact, and what remains is the raw
    /// delivery `arg_ast(…, true)` builds for a forcing callee. An operand
    /// the delivery left raw (proven WHNF) is returned unchanged.
    fn without_site_force(e: Expr) -> Expr {
        match e {
            Expr::Call(f, mut args)
                if matches!(f.as_ref(), Expr::Name(n) if n == "__force") && args.len() == 1 =>
            {
                args.pop().unwrap()
            }
            other => other,
        }
    }

    /// The 1-based Lua slot of an emitted 0-based ST index: `idx + 1`,
    /// folded into the literal when the index is one or ends in one
    /// (`(ch * 14) + 1` reads slot `(ch * 14) + 2`, `7` reads `8`), and the
    /// grouping an inlined index function left around its arithmetic
    /// reduced to the one level the sum needs. The index text is baked
    /// into the `Index` suffix, past the reach of the later paren cleanup.
    fn st_slot_index(idx: Expr) -> Expr {
        let mut inner = idx;
        while let Expr::Paren(e) = inner {
            inner = *e;
        }
        let bump = |lit: &str| lit.parse::<i64>().ok().map(|n| Expr::lit((n + 1).to_string()));
        match inner {
            Expr::Lit(ref n) if bump(n).is_some() => bump(n).unwrap(),
            Expr::Binop(ref op, ref l, ref r) if op == "+" && matches!(r.as_ref(), Expr::Lit(n) if bump(n).is_some()) => {
                let Expr::Lit(n) = r.as_ref() else { unreachable!() };
                Expr::binop("+", (**l).clone(), bump(n).unwrap())
            }
            Expr::Name(_) | Expr::Lit(_) | Expr::Call(..) => Expr::binop("+", inner, Expr::lit("1")),
            other => Expr::binop("+", Expr::paren(other), Expr::lit("1")),
        }
    }

    /// May this emitted operand be spelled twice (see try_inline_st_read)?
    /// A name or literal, `+`/`-`/`*`/negation over those, or `__force` of
    /// such (idempotent on a value): pure, cheap, allocation-free, so the
    /// copy on the thunk arm is a recomputation at most. A call (a
    /// `div`/`mod` runtime call, an index function that did not inline),
    /// a table or anything else is not.
    fn lua_expr_duplicable(e: &Expr) -> bool {
        match e {
            Expr::Name(_) | Expr::Lit(_) => true,
            Expr::Paren(inner) | Expr::Neg(inner) => Self::lua_expr_duplicable(inner),
            Expr::Binop(op, l, r) => {
                matches!(op.as_str(), "+" | "-" | "*")
                    && Self::lua_expr_duplicable(l)
                    && Self::lua_expr_duplicable(r)
            }
            Expr::Call(f, args) => {
                matches!(f.as_ref(), Expr::Name(n) if n == "__force")
                    && args.len() == 1
                    && Self::lua_expr_duplicable(&args[0])
            }
            _ => false,
        }
    }

    pub(super) fn bind_chain_block(&mut self, expr: &TExpr, inside_action: bool) -> Block {
        // Iterative loop for right-spine bind chains to avoid stack overflow
        // on deeply nested do-blocks. Only recurses for non-spine children
        // (individual expressions, if-branches) which have bounded depth.
        let mut stmts: Vec<Stmt> = Vec::new();
        let mut expr = expr;
        let mut inside_action = inside_action;
        // Suffix demand maps for the current nested-`let` spine, computed in
        // one backward pass when the chain enters a run of `let` statements
        // (see demand::let_spine_maps). Without this every `let` statement
        // re-walked the whole remaining chain for its eagerization seed —
        // quadratic over a long do-block of `let`s. Keyed by node identity
        // (a NodeMap: the borrow checker pins the TIR while it lives), and
        // only valid for the result demand it was computed under, which
        // the `Let` arm checks before use.
        let mut spine_maps: Option<(crate::demand::Demand,
            crate::demand::NodeMap<'_, crate::demand::DemandMap>)> = None;
        // The local-function maps as they were before this chain's first
        // do-`let` opened a function scope (see the Let arm), restored
        // when the block closes: a do-`let` function's registrations are
        // keyed by source name and must not outlive the chain they belong
        // to (a lambda's body is a chain without a clause scope around it).
        let mut rows_scope: Option<LocalRowsSnapshot> = None;
        // The locals this chain forces in place (forced_local_in_place)
        // are concrete for its remaining statements only: their claims
        // are withdrawn when the chain closes.
        let forced_mark = self.chain_forced_locals.len();
        if inside_action
            && let Some(vars) = self.run_entry_forces.get(&(expr as *const TExpr as usize)).cloned()
        {
            // The closure being emitted is an action the enclosing
            // function returns (`register_run_entry_forces`): its run is
            // a run of the function, which forces these parameters on
            // every path. Force each in place, once, before the first
            // statement — the entry force a performer does when called,
            // done here because this function only BUILDS its action
            // when called and may not force them then. They are read
            // bare for the rest of the chain.
            for sname in vars {
                if self.local_vars.contains(&sname) && !self.concrete_vars.contains(&sname) {
                    let lref = self.lua_ref(&sname);
                    stmts.push(Stmt::Assign(lref.clone(), Expr::force(Expr::name(lref))));
                    self.concrete_vars.insert(sname.clone());
                    self.chain_forced_locals.push(sname);
                }
            }
        }
        loop {
            match &expr.kind {
                // A bind chain is flattened into statements only where it
                // is PERFORMED (`inside_action`). Where the block yields an
                // action VALUE — the result of a function that builds its
                // action — the chain is that value: it falls through to the
                // terminal, which emits it in value position as the action
                // closure (`bind_infix_ast`), and nothing of it runs here.
                TExprKind::InfixApp { op, .. }
                    if (op == ">>=" || op == ">>")
                        && !inside_action
                        && Self::is_nullary_action_type(&expr.ty) => {}
                // Likewise a `let` over an action with nothing to
                // evaluate: the whole let is the action value (the Let arm
                // of `expr_ast` emits its closure, bindings inside).
                TExprKind::Let { .. }
                    if !inside_action
                        && Self::is_nullary_action_type(&expr.ty)
                        && self.action_eval_is_total(expr) => {}
                TExprKind::InfixApp { op, lhs, rhs } if op == ">>=" => {
                    if let TExprKind::Lambda { params, body } = &rhs.kind {
                        // A do-STATEMENT desugars to `action >>= \_ -> rest`.
                        // Emit it exactly like the `>>` arm below — a bare
                        // statement through the forwarding runner — instead
                        // of `local _ = __mll_run(...)`. This is not just
                        // cosmetic: the consuming runner's frame stays live
                        // for the whole call and holds the action closure,
                        // whose captured tail reference retains every list
                        // cell the walk realizes — a discarded
                        // `mapM_ f xs` over a million-element lazy list
                        // pinned the entire prefix until the walk finished.
                        // The statement form hands the closure to
                        // __mll_run_tail, whose tail call releases it, so
                        // consumed cells are collectable as the walk moves.
                        if params.len() == 1 && params[0].0 == "_" {
                            let lhs_unwrapped = if let TExprKind::Paren(inner) = &lhs.kind { inner.as_ref() } else { lhs.as_ref() };
                            // A discarded `pure x` / `return x` (any
                            // spelling) has no effect and yields nothing
                            // observable: emit no statement at all.
                            if Self::pure_payload(lhs_unwrapped).is_none() {
                                if let Some(mut fused) = self.try_fused_ioref_modify_stmts(lhs_unwrapped) {
                                    stmts.append(&mut fused);
                                } else {
                                    let saved_rd = std::mem::replace(
                                        &mut self.cur_result_demand, crate::demand::Demand::Head);
                                    let action = self.action_run_ast(lhs_unwrapped, true);
                                    self.cur_result_demand = saved_rd;
                                    stmts.push(Self::effect_stmt(action));
                                }
                            }
                            expr = body;
                            inside_action = true;
                            continue;
                        }
                        let param_name = sanitize_name(&params[0].0);
                        // THE SCOPE OF A BIND. `p <- e` binds p in the
                        // statements AFTER it and nowhere in `e` (Haskell
                        // 2010 §3.14: `e >>= \p -> stmts` — the lambda's
                        // body is the binder's whole scope). So the
                        // right-hand side is emitted FIRST, while every
                        // name in it still means what it meant outside —
                        // the top-level function, the parameter or the
                        // earlier binder of the same spelling, with that
                        // binding's own concreteness claim — and only then
                        // does the name become a local of the emission.
                        // Declared first, as it once was, the binder was
                        // what a reference inside `e` resolved to
                        // (`lua_ref` reads `local_vars`): a suspended
                        // argument of `bump <- try (print (bump 1))` read
                        // the Lua name `bump` instead of the module slot —
                        // a nil global at the time the thunk ran — where
                        // GHC calls the top-level `bump` (Q63). A do-`let`
                        // is the opposite case and stays as it is: its
                        // binders ARE in scope in their right-hand sides.
                        //
                        // A statement action's result is not the function's
                        // result — no deep result demand inside it.
                        let saved_rd = std::mem::replace(
                            &mut self.cur_result_demand, crate::demand::Demand::Head);
                        // An ST array read spelled at its site (the slot
                        // load as the declaration's RHS, the thunk arm as
                        // a following statement); every other action is a
                        // single RHS expression.
                        let inline_read = self.try_inline_st_read(lhs);
                        let rhs_e = match inline_read {
                            Some(_) => None,
                            None => Some(self.action_run_ast(lhs, false)),
                        };
                        self.cur_result_demand = saved_rd;
                        let (pre, decl) = self.declare_local_parts(&param_name);
                        if let Some(s) = pre {
                            stmts.push(s);
                        }
                        let (pre_read, rhs_e, settle) = match (inline_read, rhs_e) {
                            (Some(read), _) => {
                                let xref = self.lua_ref(&param_name);
                                Self::inline_st_read_parts(read, &xref)
                            }
                            (None, Some(e)) => (vec![], e, None),
                            (None, None) => unreachable!("one of the two right-hand sides was built"),
                        };
                        stmts.extend(pre_read);
                        stmts.push(decl.stmt(rhs_e));
                        stmts.extend(settle);
                        // The bound value is force-free downstream only if the
                        // action yields WHNF. A `return ⊥` binds a thunk (kept
                        // lazy per the eagerness contract), so its uses must
                        // force it — the declaration above withdrew any claim
                        // a same-named outer binding left (bind_local_name).
                        if self.action_result_is_whnf(lhs) {
                            self.concrete_vars.insert(param_name);
                        }
                        expr = body;
                        inside_action = true;
                        continue;
                    }
                }
                TExprKind::InfixApp { op, lhs, rhs } if op == ">>" => {
                    let lhs_unwrapped = if let TExprKind::Paren(inner) = &lhs.kind { inner.as_ref() } else { lhs.as_ref() };
                    // return/pure on the LHS of >> is a no-op (pure value
                    // discarded) — every spelling, see pure_payload.
                    if Self::pure_payload(lhs_unwrapped).is_none() {
                        // Statement position — see the ">>=" arm above. The
                        // result is DISCARDED, so the forwarding runner is
                        // used: identical forcing/effect behaviour, and it
                        // skips the consuming runner's unbox of a result
                        // nobody looks at.
                        if let Some(mut fused) = self.try_fused_ioref_modify_stmts(lhs_unwrapped) {
                            stmts.append(&mut fused);
                        } else {
                            let saved_rd = std::mem::replace(
                                &mut self.cur_result_demand, crate::demand::Demand::Head);
                            let action = self.action_run_ast(lhs_unwrapped, true);
                            self.cur_result_demand = saved_rd;
                            stmts.push(Self::effect_stmt(action));
                        }
                    }
                    expr = rhs;
                    inside_action = true;
                    continue;
                }
                TExprKind::Let { binds, body } => {
                    // Forward-declare all names before assigning so do-block let
                    // bindings can be self- and mutually recursive. Lua locals
                    // are not in scope within their own initializer (see
                    // where_binds_stmts for the rationale).
                    {
                        // Forward-declare each name in THIS group with a FRESH
                        // local/slot — even one shadowing an outer binding. A
                        // do-`let` is its own (recursive) scope, so a later
                        // `let x = …` must not reuse the earlier `x`'s storage:
                        // a lazy thunk that captured the earlier binding would
                        // otherwise observe the rebind when forced (Int masked
                        // this by evaluating trivial bindings eagerly; a boxed
                        // Integer binding is a thunk and exposes it). `seen`
                        // dedups only within one mutually-recursive group.
                        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
                        for bind in binds {
                            let bname = sanitize_name(&bind.name);
                            if seen.insert(bname.clone()) {
                                stmts.extend(self.declare_local_fwd_stmts(&bname));
                            }
                        }
                    }
                    // The group's function bindings open their local-
                    // function scope (see register_local_fn_groups); a
                    // do-`let` scopes over the rest of the chain, so the
                    // maps are restored when the chain's block closes.
                    if rows_scope.is_none() {
                        rows_scope = Some(LocalRowsSnapshot::capture(self));
                    }
                    let strict_rows = crate::demand::let_fn_strict_params(
                        binds, body, &self.demand_info.strict_params, &|n| self.is_local_shadowed(n));
                    let demand_rows = self.let_local_rows(binds, body);
                    self.register_local_fn_groups(binds, strict_rows, demand_rows);
                    // Bindings demanded by the rest of the chain may be
                    // evaluated eagerly even when they read suspended values —
                    // the force happens regardless (see demanded_bindings).
                    // The chain terminal carries the current function's result
                    // demand, so a binding that is only forced THROUGH the
                    // result (a tuple field every caller scrutinizes) counts.
                    // Seed = the demand map of the rest of the chain. Served
                    // from the precomputed spine maps when possible; falling
                    // back to the direct (suffix-walking) computation when
                    // the cache does not cover this node or was computed
                    // under a different result demand. Both produce the same
                    // map — the cache is purely a cost saving.
                    let mut seed: Option<crate::demand::DemandMap> =
                        match &spine_maps {
                            Some((rd, maps)) if *rd == self.cur_result_demand =>
                                maps.get(body).cloned(),
                            _ => None,
                        };
                    if seed.is_none()
                        && let Some(maps) = crate::demand::let_spine_maps(
                            expr,
                            &self.demand_info.rows,
                            &self.local_demand_rows,
                            &|n| self.inline_fns.contains_key(n),
                            &|n| self.is_local_shadowed(n),
                            &self.cur_result_demand,
                            inside_action,
                        ) {
                            // The spine starts at `expr` (a Let), so `body`
                            // is always covered.
                            seed = maps.get(body).cloned();
                            spine_maps =
                                Some((self.cur_result_demand.clone(), maps));
                        }
                    let seed = seed.unwrap_or_else(|| crate::demand::demanded_map(
                        body,
                        &self.demand_info.rows,
                        &self.local_demand_rows,
                        &|n| self.inline_fns.contains_key(n),
                        &|n| self.is_local_shadowed(n),
                        &self.cur_result_demand,
                        inside_action,
                    ));
                    let demanded = self.demanded_bindings(binds, seed);
                    // Beyond demanded+cheap: bindings on the body's
                    // first-force chain may be eagerized even with an
                    // EXPENSIVE RHS (see exact_demanded_bindings — its
                    // walker declines action-typed anchors, and a Case/If
                    // body's scrutinee evaluation is the very next thing
                    // this chain emits after the binding group, so the
                    // anchor argument holds here exactly as in the value
                    // Let arm).
                    let exact = self.exact_demanded_bindings(binds, body);
                    let mut i = 0;
                    while i < binds.len() {
                        let bind = &binds[i];
                        if !bind.patterns.is_empty() {
                            // A function group: one Lua function over the
                            // group's equations (the where emitter's).
                            stmts.extend(self.where_func_group_assign_stmts(binds, i));
                            while i < binds.len() && binds[i].name == bind.name && !binds[i].patterns.is_empty() {
                                i += 1;
                            }
                            continue;
                        }
                        let bname = sanitize_name(&bind.name);
                        let lval = self.local_lvalue(&bname);
                        // Both the if-fast-path and the cheap-path evaluate the
                        // RHS strictly, so they may only be used when the binding
                        // does not read a still-nil sibling (see strict_binding_safe)
                        // AND evaluating the RHS now is sound: it either cannot
                        // force a suspended computation (is_cheap_to_force) or is
                        // provably demanded anyway — a let binding is not demanded
                        // until used, so eagerly evaluating one that can
                        // raise/diverge changes program behaviour.
                        let strict_ok = strict_binding_safe(binds, i);
                        if Self::is_nullary_action_type(&bind.body.ty) {
                            // First-class action binding — the same action
                            // value as the value-position and where-binding
                            // emitters (action_binding_ast), tested before
                            // the `if` fast path below, whose eager branch
                            // values carry no WHNF guarantee for an action.
                            let (action, whnf) = self.action_binding_ast(&bind.body, strict_ok);
                            stmts.push(Stmt::Assign(lval, action));
                            if whnf {
                                self.concrete_vars.insert(bname.clone());
                            }
                        } else if let TExprKind::If { cond, then_branch, else_branch } = &bind.body.kind
                            && strict_ok
                            && (self.is_cheap_to_force(&bind.body) || demanded.contains(&bind.name)) {
                            self.concrete_vars.insert(bname.clone());
                            let cond_e = self.expr_ast(cond);
                            let then_e = self.expr_ast(then_branch);
                            let else_e = self.expr_ast(else_branch);
                            stmts.push(Stmt::AssignIf { lhs: lval, cond: cond_e, then_e, else_e });
                        } else {
                            let saved_rd = std::mem::replace(
                                &mut self.cur_result_demand, crate::demand::Demand::Head);
                            if self.strict_binding_ok(bind, &demanded) && strict_ok {
                                let rhs_e = self.expr_ast(&bind.body);
                                stmts.push(Stmt::Assign(lval, rhs_e));
                                self.concrete_vars.insert(bname);
                            } else if exact.contains(&bind.name) && strict_ok {
                                // Exact-first-force eagerization: forced, so
                                // the binding holds a WHNF value from here on
                                // (the force is the one the body was proven
                                // to perform first anyway).
                                let rhs_e = self.forced_ast(&bind.body);
                                stmts.push(Stmt::Assign(lval, rhs_e));
                                self.concrete_vars.insert(bname);
                            } else {
                                // Thunked: no claim — the group's forward
                                // declaration withdrew any a same-named outer
                                // binding left (bind_local_name).
                                if let Some(v) = bare_var_alias(binds, i) {
                                    // Bare-variable RHS: share the existing
                                    // thunk-or-value (see bare_var_alias).
                                    let rhs_e = self.lazy_ref_ast(v);
                                    stmts.push(Stmt::Assign(lval, rhs_e));
                                } else {
                                    let rhs_e = self.expr_ast(&bind.body);
                                    stmts.push(Stmt::Assign(lval, Expr::thunk(rhs_e)));
                                }
                            }
                            self.cur_result_demand = saved_rd;
                        }
                        i += 1;
                    }
                    expr = body;
                    continue;
                }
                _ => {}
            }
            // Terminal expression
            match &expr.kind {
                TExprKind::If { cond, then_branch, else_branch } => {
                    let cond_e = self.expr_ast(cond);
                    let then_b = self.bind_chain_block(then_branch, inside_action);
                    let else_b = self.bind_chain_block(else_branch, inside_action);
                    stmts.push(Stmt::If {
                        cond: cond_e,
                        then_b,
                        elseifs: vec![],
                        else_b: Some(else_b),
                    });
                }
                TExprKind::Case { scrutinee, branches } => {
                    // Flatten the case terminal at statement level, exactly
                    // like the If arm above: each branch takes its own tail
                    // decision through bind_chain_block (via the shared
                    // pattern-match emitter's `tails` mode), so an action
                    // branch's terminal `pure e` goes through pure_action_ast
                    // — the box convention, a fixpoint of both runners —
                    // instead of becoming the first-class pure-suspension
                    // closure inside a dispatch IIFE handed to
                    // `__mll_run_tail`, whose extra application forced a
                    // thunk payload GHC never forces. Guard-bearing branches
                    // route through the guarded builder with the same tails.
                    let scope = VarsSnapshot::capture(self);
                    let (pre, decl) = self.declare_local_parts("_s");
                    if let Some(s) = pre {
                        stmts.push(s);
                    }
                    // Same first-pattern keying as the value-position arms:
                    // an irrefutable first pattern binds the scrutinee
                    // unevaluated (GHC never touches it), and `_s` stays
                    // non-concrete so a later refutable clause forces
                    // per-clause through match_scrutinee.
                    let first_forces = branches
                        .first()
                        .is_none_or(|b| b.pattern.forces_scrutinee());
                    let scrut_e = if first_forces {
                        self.forced_ast(scrutinee)
                    } else {
                        self.arg_ast(scrutinee, false)
                    };
                    stmts.push(decl.stmt(scrut_e));
                    let sref = self.lua_ref("_s");
                    if first_forces {
                        // The scrutinee local is forced above: mark it concrete
                        // so match_scrutinee does not re-force it per clause.
                        self.concrete_vars.insert(sref.clone());
                    }
                    let clauses: Vec<TClause> = branches
                        .iter()
                        .map(|b| TClause {
                            span: None,
                            patterns: vec![b.pattern.clone()],
                            guards: b.guards.clone(),
                            body: b.body.clone(),
                            where_binds: vec![],
                        })
                        .collect();
                    let b = self.pattern_match_block_tails(
                        &[sref],
                        &clauses,
                        Some(inside_action),
                        &[],
                    );
                    stmts.extend(b.0);
                    scope.restore(self);
                }
                _ => {
                    // Tail position: strip transparent parens so a wrapped call
                    // (`return (f x)`) becomes a proper Lua tail call. See tail_ast.
                    let tail = self.tail_ast(expr, inside_action);
                    stmts.push(Stmt::Return(tail));
                }
            }
            break;
        }
        if let Some(rows) = rows_scope {
            rows.restore(self);
        }
        for name in self.chain_forced_locals.drain(forced_mark..) {
            self.concrete_vars.remove(&name);
        }
        Block(stmts)
    }

    pub(super) fn is_st_type(ty: &Ty) -> bool {
        match ty {
            Ty::App(f, _) => match f.as_ref() {
                Ty::App(c, _) => matches!(c.as_ref(), Ty::Con(n) if n == "ST"),
                _ => false,
            },
            _ => false,
        }
    }
}

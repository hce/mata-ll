//! List-pipeline fusion: `foldl' f z (map g (filter p (enumFromTo_Int a b)))`
//! and its relatives emit ONE loop with no intermediate lists.
//!
//! The lazy pipeline pays, per element and per stage: a cons cell, a
//! suspended-tail carrier, a cell force, and a tail dispatch. The
//! handwritten twin is a single loop — that gap (60-160x on the
//! list_pipeline benchmark after every allocation-level optimization) is
//! the intermediate STRUCTURE itself, and only deforestation removes it.
//!
//! `try_fused_list_pipeline` (called from the App arm of the expression
//! walk, like the hmLookup case fusion) matches
//!
//! ```text
//! CONSUMER := foldl' F Z CHAIN
//!           | sum CHAIN               -- at Int/Number: acc + x natively
//!           | length CHAIN            -- counts; element values undemanded
//! CHAIN    := map G CHAIN | filter P CHAIN | take N CHAIN
//!           | enumFromTo_Int A B      -- the range source
//!           | <any list expression>   -- leaf source, walked cell by cell
//! ```
//!
//! and emits
//!
//! ```text
//! (function()
//!     local __mll_fu_f  = <F>          -- bound once, in the ORIGINAL
//!     local __mll_fu_a  = <Z>          -- left-to-right evaluation order
//!     local __mll_fu_s0 = <G or P>     -- of the nested call expressions
//!     local __mll_fu_k0 = <N>          -- a take stage's budget …
//!     if __mll_fu_k0 <= 0 then return __mll_fu_a end       -- … decided at
//!     …                                                    -- its position
//!     local __mll_fu_i, __mll_fu_hi = <A>, <B>
//!     if __mll_fu_i > __mll_fu_hi then return __mll_fu_a end  -- empty range
//!     while true do
//!         if __mll_fu_k0 <= 0 then return __mll_fu_a end   -- take gates
//!         local __mll_fu_x = __mll_fu_i
//!         __mll_fu_k0 = __mll_fu_k0 - 1                    -- at its position
//!         local __mll_fu_x0 = __mll_fu_s1(__mll_fu_x)      -- map
//!         if __mll_fu_s0(__mll_fu_x0) then                 -- filter
//!             __mll_fu_a = __mll_fu_f(__mll_fu_a, __mll_fu_x0)
//!         end
//!         if __mll_fu_i == __mll_fu_hi then return __mll_fu_a end  -- last
//!         __mll_fu_i = __mll_fu_i + 1
//!     end
//! end)()
//! ```
//!
//! The loop honors `WhileTrue`'s contract (exit through `return`, never a
//! condition or `break` — `stmt_diverges` relies on it), and the whole
//! emission is structured statements: no `Raw`, so every later pass
//! (paren, dead-branch, hoist) analyzes it like any other tree.
//!
//! INLINED STAGE/FOLD BODIES. When a stage or fold function is an inline
//! candidate (module-level via `inline_fns`, where-local via
//! `local_inline_fns`) or a direct cheap lambda, its BODY is emitted in
//! place of the per-element call, parameters substituted with the loop
//! locals — the handwritten twin's shape (`a = (a + x0) % p` instead of
//! `a = f(a, x0)`). The strictness gates are computed on the original
//! function value exactly as before; only the call's emission changes,
//! and the body is the same function body, so per-element semantics are
//! unchanged. `pipe_inline_target` carries the relocation gates (shadow
//! and capture questions); the loop locals are registered as TIR-visible
//! (concrete when WHNF-known) so the substituted parameters emit as bare
//! reads, and an unproven-WHNF body result is force-wrapped wherever the
//! loop needs the value natively (filter conditions, the accumulator).
//!
//! SOUNDNESS.
//!
//! * WHEN IT RUNS — the IIFE evaluates where the original call expression
//!   stood; a lazy position still suspends the whole expression, so
//!   nothing runs earlier than the original call would have.
//! * STRICTNESS GATES — eager per-element evaluation is sound only when
//!   the lazy pipeline would have demanded exactly the same work, so
//!   EVERY function in the pipeline must be provably strict in the
//!   parameter that receives the element:
//!     - the fold F in BOTH parameters (then every `f acc x` forced the
//!       element, and foldl' itself seq'ed the accumulator per step);
//!     - every map's G and every filter's P in their one parameter. A
//!       spine-strict consumer runs every filter's P (inclusion must be
//!       decided per cell) and demands every map output on the survivor
//!       path, so with strict stage functions demand reaches the source
//!       unconditionally — without a stage's row, a lazy G or P
//!       (`const 1`, `\_ -> True`) would leave inner elements UNDEMANDED
//!       in the lazy pipeline while the loop computed them (a bottom the
//!       original never hit), so any unproven stage declines the fusion.
//!   A function value proves its row three ways: a NAMED function's
//!   demand row (module-level or where-bound, through the mono
//!   specialization's spec_origin), possibly partially applied (the row's
//!   tail covers the remaining parameters); a first-class OPERATOR
//!   (`(+)` and friends) at native scalar types; or a LAMBDA whose body
//!   syntactically forces the parameter on every path (the conservative
//!   `forces_param` walk — sections desugar to lambdas, so `(* 3)`
//!   qualifies).
//!   `take` has no function and needs no row; `length` demands no element
//!   values at all, so its extraction and stage handling differ (below).
//! * ORDER — elements flow left to right, and per element the stages run
//!   source-outward (transform, then test, then fold), exactly the order
//!   the demand-driven walk forced them; a filter guards only the stages
//!   outside it, so `map h (filter p …)` applies h to survivors only,
//!   as written. Bottoms inside the F/Z/stage EXPRESSIONS surface in the
//!   original left-to-right evaluation order of the nested calls; the
//!   eager Z can surface a Z-bottom before a first-element bottom where
//!   the lazy fold interleaved them — both runs raise, and which bottom
//!   wins is imprecise-exception latitude (the stance every
//!   eager-argument rule in this backend takes).
//! * TAKE — a take stage owns a budget counter. It DECREMENTS at the
//!   stage's position (only elements that reach it — surviving the
//!   filters inside it — consume budget). Its exhaustion CHECK runs in
//!   three places, and every take in the chain — at any position — is
//!   checked in all three, because a spent take anywhere ends the pull of
//!   everything inside it and hands `[]` to everything outside it: the
//!   result is the seed, nothing else is touched.
//!     1. ONCE, at the budget's own position in the prologue: the budget
//!        expression evaluates where the original `take n …` call did
//!        (a bottom budget raises first, like the lazy `take ⊥ xs`), and
//!        the check follows it immediately — before any stage function,
//!        budget or source expression INSIDE that take is bound. The lazy
//!        `take n xs` decides on n before it demands xs, so `take 0 ⊥`
//!        is `[]` without forcing ⊥, and `take 0 (map g (take ⊥ ys))`
//!        never evaluates the inner budget. A stage function OUTSIDE an
//!        exhausted take is still bound: the gates admit only named
//!        functions, operators, partial applications, compositions and
//!        lambdas, and binding any of those builds a closure and
//!        evaluates nothing. The source — a leaf list, or a range's
//!        bounds — is bound only after every budget has been checked.
//!     2. at the TOP of the loop, before the source is advanced or a cell
//!        is forced: when a take's budget is spent the lazy pipeline
//!        stops pulling entirely, so no cell is forced, no inner filter
//!        runs, and no further source element is touched. `take 0
//!        (⊥ : …)` returns without forcing the head, exactly as the lazy
//!        `take` would.
//!     3. on a LEAF source, after the body too, before the tail advance:
//!        the element that spends the last budget must not force the
//!        next cell's suspension (`take 2 (filter odd (1 : 3 : ⊥))` never
//!        touches ⊥).
//! * LENGTH — `length` forces the spine, never the elements: a Map stage
//!   with no Filter outside it produces values nothing demands, so those
//!   stages are DROPPED from the loop entirely — the lazy pipeline
//!   passes their functions as unforced thunks and never applies them,
//!   so a dropped stage leaves no trace and needs no strictness gate
//!   (`length (map ⊥ xs)` fuses to a pure count, as GHC computes it).
//!   Elements are extracted UNFORCED unless a Filter remains (a strict
//!   P is then the demand, as in the lazy pipeline); with no remaining
//!   stage the loop just counts the source. The count starts at 0 and
//!   the result is a native Int.
//! * SUM — `sum` at Int/Number is the strict left fold with native `+`
//!   (GHC's list sum is the same left-associated walk; Int wraps like
//!   every native Int op, Number is IEEE addition in GHC's order). The
//!   zero literal matches the result type (0 / 0.0). Other element types
//!   (Integer reaches codegen as a named `add_Integer` fold instead)
//!   decline.
//! * NATIVE OPERANDS — every value the loop itself compares or operates
//!   on natively must be DELIVERED WHNF, because there is no callee left
//!   to force it: the range bounds, a take budget, and a Native step's
//!   initial accumulator bind through `site_forced_arg_ast` (a do-bound
//!   variable is otherwise a raw thunk — found by the fuzzer the moment
//!   sum/length made fused pipelines generatable). A Native step's
//!   ELEMENT operand is WHNF from the source (range integers, forced
//!   extraction) and through named map stages (the WHNF-return claim at
//!   these native-scalar types), but a lambda or local-function map can
//!   return a raw captured thunk, so the step forces after those.
//!   CallF needs none of this: F is gated strict in both parameters.
//! * CALLING CONVENTION — the N-ary eta-padding convention guarantees a
//!   function VALUE of type `a -> b` is callable flat with one argument
//!   (and `b -> a -> b` with two): emitted parameter lists are padded to
//!   the type's arrow count and call sites pass outstanding arguments in
//!   one flat call. The runtime generics (`map(f, xs)` calling
//!   `f(xs[1])`) already lean on exactly this. A partial application
//!   bound as a stage local is a closure the same convention covers.
//! * NAMES — every consumer, stage and source is recognized by its SOURCE
//!   identity, `CodeGen::fn_origin` (mod.rs): a mono specialization
//!   resolves to the function it was generated from, and a class method's
//!   implementation at an instance (`foldl'·[]`) to the method, through
//!   `ast::minted_parts`. No generated spelling is matched here — the
//!   checker and mono own those spellings, and a hand-copied `foldl'_[a]`
//!   kept the `foldl'` consumer dead for two months while every fusion
//!   test checked values only (Q44). Which instance a `foldl'` use was
//!   dispatched to is read off the structure argument's type (a list),
//!   not off the name. Prelude names are not shadowable at top level, and
//!   `enumFromTo_Int` is compiler-namespaced, so only LOCAL shadowing is
//!   checked, on every matched name.
//! * RANGE EDGE — the loop is GHC's `eftInt` in loop form, the shape
//!   the Prelude's `enumFromTo_Int` has: emptiness (`i > hi`) is decided
//!   ONCE before the loop, and inside it the exit is the equality `i ==
//!   hi` AFTER the element's body and BEFORE the increment. So `i <= hi`
//!   holds whenever `i + 1` is computed and `maxBound + 1` is never
//!   formed — on an integer host that sum wraps to minBound and a `while
//!   i <= hi` head never fails (N11: `length [maxBound - 2 .. maxBound]`
//!   hung); on a doubles-only host it is absorbed, the same hang. One
//!   comparison per element, as the head test was: the empty-range test
//!   moved out of the loop and the equality took its place.
//! * LEAF SOURCE — an arbitrary list expression is walked
//!   `__force`/`__mll_head`/`__mll_tail` like every runtime consumer;
//!   the element is forced at extraction exactly when the gated pipeline
//!   proves the lazy walk forced it (always for foldl'/sum; for length
//!   only when a filter remains). A bare `foldl' f z xs` with no stages
//!   has no intermediate structure to remove and stays on the general
//!   path.

use crate::tir::*;
use crate::types::Ty;
use super::CodeGen;
use super::function::{FnSpillScope, VarsSnapshot};
use super::lua::{Block, Expr, FuncBody, Stmt};

/// One pipeline stage. Collected outermost-first, applied source-first.
enum Stage<'a> {
    Map(&'a TExpr),
    Filter(&'a TExpr),
    Take(&'a TExpr),
}

enum Source<'a> {
    Range(&'a TExpr, &'a TExpr),
    Leaf(&'a TExpr),
}

/// What consumes the surviving elements.
enum Consumer<'a> {
    /// `foldl' F Z` — F called per element (or a native operator step).
    Fold { f: &'a TExpr, z: &'a TExpr },
    /// `sum` at Int/Number — native `+`, zero literal by type.
    Sum { float: bool },
    /// `length` — counts; element values undemanded.
    Length,
}

/// The per-element accumulator step.
enum StepKind {
    /// `a = __mll_fu_f(a, x)`
    CallF,
    /// The fold function's BODY emitted in place of the call — an inline
    /// candidate (module or where-local) or a direct cheap lambda, its
    /// parameters substituted with the accumulator and element locals
    /// (see `pipe_inline_target`). `tys` are the two parameter types
    /// from the fold function's own arrow type, stamped on the
    /// substituted variables so the body's operators weigh them as the
    /// originals.
    InlineF { params: Vec<String>, body: TExpr, tys: Vec<Ty> },
    /// `a = a <op> x` — a native scalar operator fold (`(+)` at Int).
    Native(&'static str),
    /// `a = a + 1` — length's count; the element value is unused.
    Count,
}

/// A stage's compiled form, source-first order. A map's bool records
/// whether its RESULT is provably WHNF: a module-level/prelude function
/// (spine-headed by a non-local Var) is covered by the WHNF-return claim
/// at these native-scalar element types; a lambda or a local function
/// value can return a raw captured thunk, so a NATIVE step after it must
/// force (CallF's fold forces both parameters itself).
enum StageLocal {
    Filter(String),
    Map(String, bool),
    /// A filter whose predicate BODY is emitted in place of the call
    /// (param, body, the parameter's type).
    FilterInline(String, TExpr, Ty),
    /// A map whose function BODY is emitted in place of the call.
    MapInline(String, TExpr, Ty),
    /// A take budget counter (checked once at its binding and at the
    /// loop top, decremented in place).
    Take(String),
}

fn strip_parens(mut e: &TExpr) -> &TExpr {
    while let TExprKind::Paren(p) = &e.kind {
        e = p.as_ref();
    }
    e
}

/// `(head, args)` of an application spine, args in application order.
fn spine(e: &TExpr) -> (&TExpr, Vec<&TExpr>) {
    let mut args = Vec::new();
    let mut h = e;
    while let TExprKind::App(f, a) = &h.kind {
        args.push(a.as_ref());
        h = f.as_ref();
    }
    args.reverse();
    (strip_parens(h), args)
}

/// Operators whose native Lua emission forces both operands.
fn strict_scalar_op(op: &str) -> bool {
    matches!(op, "+" | "-" | "*" | "/" | "^" | "div" | "mod" | "rem" | "quot"
        | "==" | "/=" | "<" | ">" | "<=" | ">=")
}

/// Is `ty` a scalar the native operators handle directly?
fn native_scalar(ty: &Ty) -> bool {
    matches!(ty, Ty::Con(n) if n == "Int" || n == "Number" || n == "Double")
}

/// Peel `n` arrows off a function type; the argument types peeled.
fn arrow_args(ty: &Ty, n: usize) -> Option<Vec<&Ty>> {
    let mut out = Vec::new();
    let mut cur = ty;
    for _ in 0..n {
        let Ty::Arrow(a, b, _) = cur else { return None };
        out.push(a.as_ref());
        cur = b.as_ref();
    }
    Some(out)
}

impl CodeGen {
    /// Does evaluating `e` to WHNF force the variable `p` on every path?
    /// Conservative and syntactic: false when unsure. Used to judge a
    /// lambda's parameter strictness (sections desugar to lambdas).
    /// `shadow` names the lambda's OTHER parameters and the `let` binders
    /// met on the way down: a call through one of those names is a call
    /// of an unknown local value, never of the module function it
    /// shadows, so no demand row is consulted for it.
    ///
    /// Each arm claims exactly what WHNF evaluation of that form does:
    /// a `Var` is forced by being evaluated; `negate` and the arithmetic
    /// and comparison operators force both operands (`shared_op_operands`,
    /// the rule the demand analyzer uses for the same `InfixApp` forms),
    /// `seq` forces both (the left to WHNF before the right, which is
    /// the result), `&&`/`||`/`++` force only the left (the right runs
    /// conditionally or stays suspended); an `if` forces its condition
    /// and whatever BOTH branches force; a `case` forces its scrutinee
    /// only when the first branch's pattern scrutinizes the value — an
    /// irrefutable first pattern binds it unevaluated (`\x -> case x of
    /// y -> 1` never touches x; the rule demand.rs applies to named
    /// functions) — and branch bodies are not judged (they bind pattern
    /// variables; staying out of them needs no scope bookkeeping); a
    /// `let` forces what its body forces unless it rebinds `p`; a
    /// saturated call forces the arguments in the callee's strict
    /// positions, and calling `p` itself forces `p`; a lambda, a
    /// literal, a constructor, a tuple and every other form force
    /// nothing.
    fn forces_param(&self, e: &TExpr, p: &str, shadow: &[&str]) -> bool {
        match &e.kind {
            TExprKind::Paren(i) | TExprKind::Negate(i) => self.forces_param(i, p, shadow),
            TExprKind::Var(n) => n == p,
            TExprKind::InfixApp { op, lhs, rhs } => {
                if strict_scalar_op(op) || op == "seq" {
                    self.forces_param(lhs, p, shadow) || self.forces_param(rhs, p, shadow)
                } else if matches!(op.as_str(), "&&" | "||" | "++") {
                    self.forces_param(lhs, p, shadow)
                } else {
                    false
                }
            }
            TExprKind::If { cond, then_branch, else_branch } => {
                self.forces_param(cond, p, shadow)
                    || (self.forces_param(then_branch, p, shadow)
                        && self.forces_param(else_branch, p, shadow))
            }
            // Keyed on the FIRST pattern like every emitter and analysis:
            // an irrefutable first pattern binds the scrutinee unevaluated
            // (later branches are unreachable), so the scrutinee is forced
            // only when that pattern inspects the value.
            TExprKind::Case { scrutinee, branches } => {
                branches.first().is_none_or(|b| b.pattern.forces_scrutinee())
                    && self.forces_param(scrutinee, p, shadow)
            }
            TExprKind::Let { binds, body } => {
                if binds.iter().any(|b| b.name == p) {
                    false // shadowed; the outer p is not this p
                } else {
                    let mut inner: Vec<&str> = shadow.to_vec();
                    inner.extend(binds.iter().map(|b| b.name.as_str()));
                    self.forces_param(body, p, &inner)
                }
            }
            TExprKind::App(..) => {
                let (h, sp) = spine(e);
                if let TExprKind::Var(n) = &h.kind {
                    if n == p {
                        return true; // calling p forces p itself
                    }
                    if shadow.contains(&n.as_str()) {
                        return false; // an unknown local function value
                    }
                    // A saturated call of a function with a demand row:
                    // its strict positions are forced.
                    if let Some(row) = self.callee_strict_row(n)
                        && row.len() == sp.len()
                    {
                        return sp
                            .iter()
                            .zip(row.iter())
                            .any(|(a, s)| *s && self.forces_param(a, p, shadow));
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// The strictness row of the function VALUE `e` at `arity` remaining
    /// parameters, when provable: a named function's demand row (its tail
    /// after any partially applied arguments), a first-class operator at
    /// native scalar types, or a lambda judged by `forces_param`.
    fn fn_value_strictness(&self, e: &TExpr, arity: usize) -> Option<Vec<bool>> {
        let e = strip_parens(e);
        // A section over an operand that is work is the lambda under a
        // `let` binding that operand (`(< maximum xs)` is
        // `let __op = maximum xs in \__sec -> __sec < __op`, GHC's own
        // desugaring — see `modules.rs` `Rename::section`): the function
        // value is the lambda, as strict as the lambda is; the binding is
        // a name of its own, never one of the lambda's parameters.
        if let TExprKind::Let { body, .. } = &e.kind {
            return self.fn_value_strictness(body, arity);
        }
        if let TExprKind::Lambda { params, body } = &e.kind {
            if params.len() != arity {
                return None;
            }
            return Some(
                params
                    .iter()
                    .map(|(p, _)| {
                        let others: Vec<&str> = params
                            .iter()
                            .map(|(q, _)| q.as_str())
                            .filter(|q| *q != p)
                            .collect();
                        self.forces_param(body, p, &others)
                    })
                    .collect(),
            );
        }
        if let TExprKind::OpFunc(op) = &e.kind {
            if strict_scalar_op(op)
                && arrow_args(&e.ty, arity)
                    .is_some_and(|args| args.iter().all(|t| native_scalar(t)))
            {
                return Some(vec![true; arity]);
            }
            return None;
        }
        // A composed value `f . g` used directly as a stage: strict as a
        // unary value when both sides are (matching the demand analyzer's
        // composition rule for the applied spelling).
        if let TExprKind::InfixApp { op, lhs, rhs } = &e.kind
            && op == "."
            && arity == 1
        {
            return (self.fn_value_strictness(lhs, 1) == Some(vec![true])
                && self.fn_value_strictness(rhs, 1) == Some(vec![true]))
            .then(|| vec![true]);
        }
        let (h, sp) = spine(e);
        if let TExprKind::Var(n) = &h.kind
            && let Some(row) = self.callee_strict_row(n)
            && row.len() == sp.len() + arity
        {
            return Some(row[sp.len()..].to_vec());
        }
        None
    }

    /// A pipeline function VALUE whose body can be emitted in place of
    /// its per-element call: a bare Var naming an inline candidate (a
    /// where-local one, or a module-level one when no local binding
    /// shadows the name), or a direct lambda with a cheap body (sections
    /// desugar to lambdas, so `(* 3)` qualifies). Cheap bodies contain
    /// no binders, so the substitution cannot capture; two relocation
    /// gates remain: a parameter used as a backtick OPERATOR is not
    /// substitutable (an InfixApp op is a string, not a Var node; a cheap
    /// body's identifier-shaped ops are the claimed `div`/`mod`/`quot`/
    /// `rem`, which no parameter spells, so this gate cannot fire today
    /// — see `subst_would_capture`), and
    /// every OTHER name the body references must not be locally shadowed
    /// at this site — the body must resolve its module-level names here
    /// exactly as at its definition (the where-local registration
    /// already refused bodies referencing any local). The fusion
    /// strictness gates are untouched — inlining only replaces the
    /// call's emission with the same body.
    fn pipe_inline_target(&self, e: &TExpr, arity: usize) -> Option<(Vec<String>, TExpr)> {
        let e = strip_parens(e);
        let (params, body) = match &e.kind {
            TExprKind::Lambda { params, body } if params.len() == arity => (
                params.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>(),
                body.as_ref().clone(),
            ),
            TExprKind::Var(n) => {
                let (params, body) = self.local_inline_fns.get(n).cloned().or_else(|| {
                    if self.is_local_shadowed(n) {
                        None
                    } else {
                        self.inline_fns.get(n).map(|(p, b, _)| (p.clone(), b.clone()))
                    }
                })?;
                if params.len() != arity {
                    return None;
                }
                (params, body)
            }
            _ => return None,
        };
        if !Self::is_cheap(&body) {
            return None;
        }
        let mut op_uses = std::collections::HashSet::new();
        Self::collect_infix_op_uses(&body, &mut op_uses);
        if params.iter().any(|p| op_uses.contains(p)) {
            return None;
        }
        let mut fv = std::collections::HashSet::new();
        Self::collect_var_refs(&body, &mut fv);
        if fv.iter().any(|v| !params.contains(v) && self.is_local_shadowed(v)) {
            return None;
        }
        Some((params, body))
    }

    /// The inline target's body emitted with its parameters substituted
    /// by the named loop locals (typed as the original parameters).
    /// Returns the emission and whether its VALUE is provably WHNF
    /// (`expr_yields_whnf` on the substituted body — a substituted
    /// parameter emits as a bare concrete read or a `__force`, WHNF
    /// either way, so cheap op-tree bodies qualify; an unproven body is
    /// force-wrapped by the caller wherever the loop needs the value
    /// natively).
    fn pipe_inline_emit(
        &mut self,
        params: &[String],
        body: &TExpr,
        args: &[(&str, &Ty)],
    ) -> (Expr, bool) {
        let arg_texprs: Vec<TExpr> = args
            .iter()
            .map(|(n, ty)| TExpr::new(TExprKind::Var((*n).to_string()), (*ty).clone()))
            .collect();
        let mut subst = std::collections::HashMap::new();
        for (p, a) in params.iter().zip(arg_texprs.iter()) {
            subst.insert(p.clone(), a);
        }
        let body2 = Self::subst_texpr(body, &subst);
        let whnf = self.expr_yields_whnf(&body2);
        (self.expr_ast(&body2), whnf)
    }

    /// `if <budget> <= 0 then return __mll_fu_a end` — a take's exhaustion
    /// check: a spent budget ends the pipeline with the accumulator as it
    /// stands (see SOUNDNESS: TAKE for the three places it is emitted).
    fn take_exhausted_stmt(budget: &str) -> Stmt {
        Stmt::If {
            cond: Expr::binop("<=", Expr::name(budget), Expr::lit("0")),
            then_b: Block(vec![Stmt::Return(Expr::name("__mll_fu_a"))]),
            elseifs: vec![],
            else_b: None,
        }
    }

    /// The accumulator step for one surviving element (`cur` is always a
    /// bare loop local).
    fn fused_step_stmt(&mut self, step: &StepKind, cur: &str, cur_whnf: bool) -> Stmt {
        match step {
            StepKind::CallF => Stmt::Assign(
                "__mll_fu_a".into(),
                Expr::call_named(
                    "__mll_fu_f",
                    vec![Expr::name("__mll_fu_a"), Expr::name(cur)],
                ),
            ),
            // The fold body in place of the call. The accumulator local
            // is registered concrete, so an unproven-WHNF body is
            // force-wrapped to keep that claim true for the next
            // iteration's substituted reads.
            StepKind::InlineF { params, body, tys } => {
                let (e, whnf) = self.pipe_inline_emit(
                    params,
                    body,
                    &[("__mll_fu_a", &tys[0]), (cur, &tys[1])],
                );
                let e = if whnf { e } else { Expr::force(e) };
                Stmt::Assign("__mll_fu_a".into(), e)
            }
            // The native operator needs a WHNF operand; a lambda map
            // stage's result can be a raw captured thunk.
            StepKind::Native(op) => Stmt::Assign(
                "__mll_fu_a".into(),
                Expr::binop(
                    *op,
                    Expr::name("__mll_fu_a"),
                    if cur_whnf { Expr::name(cur) } else { Expr::force(Expr::name(cur)) },
                ),
            ),
            StepKind::Count => Stmt::Assign(
                "__mll_fu_a".into(),
                Expr::binop("+", Expr::name("__mll_fu_a"), Expr::lit("1")),
            ),
        }
    }

    /// The per-element body: stages applied source-first (reverse of the
    /// collected outermost-first order), the accumulator step innermost.
    /// A map binds a fresh element local; a filter nests everything
    /// after it; a take decrements its budget (exhaustion is checked at
    /// the loop top). Inlined stages emit their substituted bodies in
    /// place of the calls; a filter condition must be an actual boolean
    /// (a thunk table is truthy), so an unproven-WHNF predicate body is
    /// force-wrapped.
    fn fused_body_stmts(
        &mut self,
        source_first: &[StageLocal],
        cur: &str,
        cur_whnf: bool,
        next_x: &mut usize,
        step: &StepKind,
    ) -> Vec<Stmt> {
        match source_first.split_first() {
            None => vec![self.fused_step_stmt(step, cur, cur_whnf)],
            Some((StageLocal::Filter(n), rest)) => vec![Stmt::If {
                cond: Expr::call_named(n, vec![Expr::name(cur)]),
                then_b: Block(self.fused_body_stmts(rest, cur, cur_whnf, next_x, step)),
                elseifs: vec![],
                else_b: None,
            }],
            Some((StageLocal::FilterInline(param, body, ty), rest)) => {
                let (ce, whnf) = self.pipe_inline_emit(
                    std::slice::from_ref(param),
                    body,
                    &[(cur, ty)],
                );
                let cond = if whnf { ce } else { Expr::force(ce) };
                vec![Stmt::If {
                    cond,
                    then_b: Block(self.fused_body_stmts(rest, cur, cur_whnf, next_x, step)),
                    elseifs: vec![],
                    else_b: None,
                }]
            }
            Some((StageLocal::Map(n, whnf_result), rest)) => {
                let xn = format!("__mll_fu_x{next_x}");
                *next_x += 1;
                let mut out = vec![Stmt::Local(
                    vec![xn.clone()],
                    Some(Expr::call_named(n, vec![Expr::name(cur)])),
                )];
                self.bind_local_name(&xn);
                if *whnf_result {
                    self.concrete_vars.insert(xn.clone());
                }
                out.extend(self.fused_body_stmts(rest, &xn, *whnf_result, next_x, step));
                out
            }
            Some((StageLocal::MapInline(param, body, ty), rest)) => {
                let xn = format!("__mll_fu_x{next_x}");
                *next_x += 1;
                let (e, whnf) = self.pipe_inline_emit(
                    std::slice::from_ref(param),
                    body,
                    &[(cur, ty)],
                );
                let mut out = vec![Stmt::Local(vec![xn.clone()], Some(e))];
                self.bind_local_name(&xn);
                if whnf {
                    self.concrete_vars.insert(xn.clone());
                }
                out.extend(self.fused_body_stmts(rest, &xn, whnf, next_x, step));
                out
            }
            Some((StageLocal::Take(n), rest)) => {
                let mut out = vec![Stmt::Assign(
                    n.clone(),
                    Expr::binop("-", Expr::name(n), Expr::lit("1")),
                )];
                out.extend(self.fused_body_stmts(rest, cur, cur_whnf, next_x, step));
                out
            }
        }
    }

    pub(super) fn try_fused_list_pipeline(
        &mut self,
        f: &TExpr,
        args: &[&TExpr],
    ) -> Option<Expr> {
        let TExprKind::Var(name) = &f.kind else { return None };
        if self.is_local_shadowed(name) {
            return None;
        }
        // Every recognizer below asks for a name's SOURCE identity through
        // `fn_origin` (mod.rs), never for its spelling: `foldl'`, `sum` and
        // `length` arrive as specializations of the list instance's
        // implementations, the stages and the range source as the
        // runtime's own names.
        let consumer = match (self.fn_origin(name), args.len()) {
            // `foldl'`, `sum` and `length` are Foldable class methods: at
            // list type mono dispatches each to the `[]` instance's
            // implementation and specializes that, and `fn_origin` reads
            // both back to the method. Which instance's fold this is, the
            // structure argument's type says: an instance is decided by
            // its head type, so a list-typed argument makes it the list
            // instance's strict fold — the one this loop is the shape of
            // (the list instance's `sum` and `length` are `foldl'` with
            // `+` and a count, lib/Prelude.mll). Any other structure (a
            // Maybe, a user Foldable, whose `sum` may be its own) stays
            // the general call.
            ("foldl'", 3) if matches!(args[2].ty, Ty::List(_)) => {
                Consumer::Fold { f: args[0], z: args[1] }
            }
            ("sum", 1) if matches!(args[0].ty, Ty::List(_)) => {
                // The element/result type: sum :: [a] -> a.
                let Ty::Arrow(_, ret, _) = &f.ty else { return None };
                if !native_scalar(ret) {
                    return None;
                }
                Consumer::Sum {
                    float: !matches!(ret.as_ref(), Ty::Con(n) if n == "Int"),
                }
            }
            ("length", 1) if matches!(args[0].ty, Ty::List(_)) => Consumer::Length,
            _ => return None,
        };

        // The fold function's step: a named/lambda value called per
        // element, or a native operator applied in place. Every gate
        // failure declines to the general path.
        let step = match &consumer {
            Consumer::Fold { f: fold_f, .. } => {
                let ff = strip_parens(fold_f);
                if let TExprKind::OpFunc(op) = &ff.kind
                    && matches!(op.as_str(), "+" | "-" | "*")
                    && arrow_args(&ff.ty, 2)
                        .is_some_and(|a| a.iter().all(|t| native_scalar(t)))
                {
                    // (+)/(-)/(*) at native scalars: strict both, and the
                    // step needs no function value at all.
                    match op.as_str() {
                        "+" => StepKind::Native("+"),
                        "-" => StepKind::Native("-"),
                        _ => StepKind::Native("*"),
                    }
                } else {
                    let row = self.fn_value_strictness(fold_f, 2)?;
                    if !(row[0] && row[1]) {
                        return None;
                    }
                    // Gated strict in both — now try to emit the body in
                    // place of the per-element call. The parameter types
                    // come from the fold value's own arrow type.
                    match (self.pipe_inline_target(fold_f, 2), arrow_args(&strip_parens(fold_f).ty, 2)) {
                        (Some((params, body)), Some(tys)) => StepKind::InlineF {
                            params,
                            body,
                            tys: tys.into_iter().cloned().collect(),
                        },
                        _ => StepKind::CallF,
                    }
                }
            }
            Consumer::Sum { .. } => StepKind::Native("+"),
            Consumer::Length => StepKind::Count,
        };

        // Collect stages outermost-first down to the source, gating every
        // map/filter function's strictness as they appear.
        let mut stages: Vec<Stage> = Vec::new();
        let mut chain = match &consumer {
            Consumer::Fold { .. } => args[2],
            _ => args[0],
        };
        let source = loop {
            let c = strip_parens(chain);
            let (h, sp) = spine(c);
            match &h.kind {
                TExprKind::Var(n)
                    if self.fn_origin(n) == "map"
                        && sp.len() == 2
                        && !self.is_local_shadowed(n) =>
                {
                    stages.push(Stage::Map(sp[0]));
                    chain = sp[1];
                }
                TExprKind::Var(n)
                    if self.fn_origin(n) == "filter"
                        && sp.len() == 2
                        && !self.is_local_shadowed(n) =>
                {
                    stages.push(Stage::Filter(sp[0]));
                    chain = sp[1];
                }
                TExprKind::Var(n)
                    if self.fn_origin(n) == "take"
                        && sp.len() == 2
                        && !self.is_local_shadowed(n) =>
                {
                    stages.push(Stage::Take(sp[0]));
                    chain = sp[1];
                }
                TExprKind::Var(n)
                    if self.fn_origin(n) == "enumFromTo_Int"
                        && sp.len() == 2
                        && !self.is_local_shadowed(n) =>
                {
                    break Source::Range(sp[0], sp[1]);
                }
                _ => break Source::Leaf(c),
            }
        };
        if stages.is_empty() && matches!(source, Source::Leaf(_)) {
            return None;
        }

        // length demands no element values: a Map with no Filter outside
        // it is DROPPED from the loop entirely — the lazy pipeline passes
        // its function as an unforced thunk and never applies it, so the
        // dropped stage leaves no trace (not even an evaluation of its
        // function expression), and it needs no strictness gate.
        if matches!(consumer, Consumer::Length) {
            let mut seen_filter = false;
            let mut kept = Vec::new();
            for st in stages {
                match st {
                    Stage::Map(_) if !seen_filter => {}
                    Stage::Filter(_) => {
                        seen_filter = true;
                        kept.push(st);
                    }
                    other => kept.push(other),
                }
            }
            stages = kept;
            if stages.is_empty() && matches!(source, Source::Leaf(_)) {
                // A pure spine count of a leaf is what the runtime length
                // already does; nothing to deforest.
                return None;
            }
        }
        // Gate every REMAINING stage function (see SOUNDNESS: a lazy G or
        // P would leave elements the loop computes undemanded).
        for st in &stages {
            match st {
                Stage::Map(g) | Stage::Filter(g) => {
                    if self.fn_value_strictness(g, 1) != Some(vec![true]) {
                        return None;
                    }
                }
                Stage::Take(_) => {}
            }
        }
        // For foldl'/sum the gated pipeline forces every element; for
        // length only a remaining filter's strict P demands them.
        let force_elem = !matches!(consumer, Consumer::Length)
            || stages.iter().any(|s| matches!(s, Stage::Filter(_)));

        // ---- emission (an IIFE: its own Lua function scope) ----
        let scope = VarsSnapshot::capture(self);
        let spill = FnSpillScope::enter(self);
        let mut stmts: Vec<Stmt> = Vec::new();

        // Bind F, Z and the stage functions once, in the original
        // left-to-right evaluation order of the nested calls.
        match &consumer {
            Consumer::Fold { f: fold_f, z } => {
                if matches!(step, StepKind::CallF) {
                    let f_e = self.forced_ast(fold_f);
                    stmts.push(Stmt::Local(vec!["__mll_fu_f".into()], Some(f_e)));
                }
                // CallF's F forces the accumulator itself (row[0]); a
                // NATIVE step uses it raw in an operator, and an INLINED
                // body reads it as a bare concrete local — both need it
                // delivered WHNF (a do-bound `z` is a thunk otherwise;
                // the fold is gated strict in the accumulator, so every
                // demanded result forced z anyway).
                let z_e = if matches!(step, StepKind::CallF) {
                    self.arg_ast(z, true)
                } else {
                    self.site_forced_arg_ast(z)
                };
                stmts.push(Stmt::Local(vec!["__mll_fu_a".into()], Some(z_e)));
            }
            Consumer::Sum { float } => {
                let zero = if *float { "0.0" } else { "0" };
                stmts.push(Stmt::Local(
                    vec!["__mll_fu_a".into()],
                    Some(Expr::lit(zero)),
                ));
            }
            Consumer::Length => {
                stmts.push(Stmt::Local(
                    vec!["__mll_fu_a".into()],
                    Some(Expr::lit("0")),
                ));
            }
        }
        let mut stage_locals: Vec<StageLocal> = Vec::new();
        let mut take_counters: Vec<String> = Vec::new();
        for (i, st) in stages.iter().enumerate() {
            match st {
                Stage::Map(g) => {
                    // An inlinable stage function never evaluates its
                    // expression at all — a bare Var or lambda is a
                    // closure build with no observable evaluation, so
                    // skipping the binding leaves no trace.
                    if let (Some((params, body)), Some(tys)) =
                        (self.pipe_inline_target(g, 1), arrow_args(&strip_parens(g).ty, 1))
                    {
                        stage_locals.push(StageLocal::MapInline(
                            params.into_iter().next().expect("arity-1 inline target"),
                            body,
                            tys[0].clone(),
                        ));
                        continue;
                    }
                    let n = format!("__mll_fu_s{i}");
                    let whnf_result = {
                        let (h, _) = spine(strip_parens(g));
                        matches!(&h.kind, TExprKind::Var(v)
                            if !self.is_local_shadowed(v))
                    };
                    let fe = self.forced_ast(g);
                    stmts.push(Stmt::Local(vec![n.clone()], Some(fe)));
                    stage_locals.push(StageLocal::Map(n, whnf_result));
                }
                Stage::Filter(p) => {
                    if let (Some((params, body)), Some(tys)) =
                        (self.pipe_inline_target(p, 1), arrow_args(&strip_parens(p).ty, 1))
                    {
                        stage_locals.push(StageLocal::FilterInline(
                            params.into_iter().next().expect("arity-1 inline target"),
                            body,
                            tys[0].clone(),
                        ));
                        continue;
                    }
                    let n = format!("__mll_fu_s{i}");
                    let fe = self.forced_ast(p);
                    stmts.push(Stmt::Local(vec![n.clone()], Some(fe)));
                    stage_locals.push(StageLocal::Filter(n));
                }
                Stage::Take(ne) => {
                    let n = format!("__mll_fu_k{i}");
                    // The budget is compared and decremented natively:
                    // it must arrive WHNF (a do-bound count is a thunk).
                    let e = self.site_forced_arg_ast(ne);
                    stmts.push(Stmt::Local(vec![n.clone()], Some(e)));
                    // Decided HERE, at the take's own position: a spent
                    // budget returns the seed before anything inside the
                    // take — an inner stage function, an inner budget,
                    // the source — is evaluated (see SOUNDNESS: TAKE).
                    stmts.push(Self::take_exhausted_stmt(&n));
                    take_counters.push(n.clone());
                    stage_locals.push(StageLocal::Take(n));
                }
            }
        }

        // TIR-visible loop locals for the inlined bodies: registered so a
        // substituted parameter emits as a bare (concrete) local read.
        // The accumulator and source element are WHNF by construction
        // (site-forced z, force-wrapped step results, range integers /
        // forced leaf extraction); a map result's concreteness follows
        // its provable WHNF-ness, and an unproven one is read through
        // `__force` exactly like any lazy local. The scope snapshot
        // captured above unregisters everything on exit.
        self.bind_local_name("__mll_fu_a");
        self.concrete_vars.insert("__mll_fu_a".to_string());
        self.bind_local_name("__mll_fu_x");
        self.concrete_vars.insert("__mll_fu_x".to_string());
        let source_first: Vec<StageLocal> =
            stage_locals.into_iter().rev().collect();
        let mut next_x = 0usize;
        // The initial element is WHNF for a range (a native integer) and
        // for a forced leaf extraction; length's unforced extraction never
        // feeds a Native step (its step is Count) and, with every leading
        // map dropped, never feeds an inlined body either.
        let body = self.fused_body_stmts(
            &source_first,
            "__mll_fu_x",
            true,
            &mut next_x,
            &step,
        );

        // Every take's exhaustion check runs FIRST in each iteration,
        // before the source is advanced or a cell is forced: a spent
        // budget means the lazy pipeline stopped pulling entirely.
        let mut loop_head: Vec<Stmt> = take_counters
            .iter()
            .map(|k| Self::take_exhausted_stmt(k))
            .collect();

        // The source loop. Exit is `return` from inside — WhileTrue's
        // divergence contract — so no statement follows the loop.
        match source {
            Source::Range(a, b) => {
                // Compared and incremented natively: delivered WHNF (the
                // general enumFromTo_Int forces its bounds at entry).
                let a_e = self.site_forced_arg_ast(a);
                let b_e = self.site_forced_arg_ast(b);
                stmts.push(Stmt::Local(vec!["__mll_fu_i".into()], Some(a_e)));
                stmts.push(Stmt::Local(vec!["__mll_fu_hi".into()], Some(b_e)));
                // eftInt's shape (see RANGE EDGE): the emptiness test runs
                // ONCE before the loop, and inside it the exit is the
                // equality test after the body, before the increment — so
                // `i <= hi` holds whenever `i + 1` is computed and
                // `maxBound + 1` is never formed. One comparison per
                // element, as the `i > hi` loop head had.
                let exit_seed = Block(vec![Stmt::Return(Expr::name("__mll_fu_a"))]);
                stmts.push(Stmt::If {
                    cond: Expr::binop(
                        ">",
                        Expr::name("__mll_fu_i"),
                        Expr::name("__mll_fu_hi"),
                    ),
                    then_b: exit_seed.clone(),
                    elseifs: vec![],
                    else_b: None,
                });
                let mut loop_body = std::mem::take(&mut loop_head);
                loop_body.push(Stmt::Local(
                    vec!["__mll_fu_x".into()],
                    Some(Expr::name("__mll_fu_i")),
                ));
                loop_body.extend(body);
                // The last element's body has run; a spent take budget
                // needs no check here (`i + 1` cannot bottom, and the next
                // iteration's top check returns — see the leaf source).
                loop_body.push(Stmt::If {
                    cond: Expr::binop(
                        "==",
                        Expr::name("__mll_fu_i"),
                        Expr::name("__mll_fu_hi"),
                    ),
                    then_b: exit_seed,
                    elseifs: vec![],
                    else_b: None,
                });
                loop_body.push(Stmt::Assign(
                    "__mll_fu_i".into(),
                    Expr::binop("+", Expr::name("__mll_fu_i"), Expr::lit("1")),
                ));
                stmts.push(Stmt::WhileTrue(Block(loop_body)));
            }
            Source::Leaf(l) => {
                let l_e = self.forced_ast(l);
                stmts.push(Stmt::Local(vec!["__mll_fu_l".into()], Some(l_e)));
                let mut loop_body = std::mem::take(&mut loop_head);
                loop_body.push(Stmt::If {
                    cond: Expr::binop(
                        "==",
                        Expr::name("__mll_fu_l"),
                        Expr::lit("nil"),
                    ),
                    then_b: Block(vec![Stmt::Return(Expr::name("__mll_fu_a"))]),
                    elseifs: vec![],
                    else_b: None,
                });
                // Forced exactly when the gated pipeline proves the lazy
                // walk forced it (see SOUNDNESS: LENGTH).
                let head = Expr::call_named(
                    "__mll_head",
                    vec![Expr::name("__mll_fu_l")],
                );
                let extract = if force_elem { Expr::force(head) } else { head };
                loop_body.push(Stmt::Local(
                    vec!["__mll_fu_x".into()],
                    Some(extract),
                ));
                loop_body.extend(body);
                // A budget spent by THIS element means the lazy pipeline
                // never pulls another cell: re-check before the tail
                // advance, which would force the next cell's suspension
                // (`take 2 (filter odd (1 : 3 : ⊥))` must not touch ⊥).
                // The range source needs no such check — `i + 1` cannot
                // bottom, and the next iteration's top check returns.
                for k in &take_counters {
                    loop_body.push(Self::take_exhausted_stmt(k));
                }
                loop_body.push(Stmt::Assign(
                    "__mll_fu_l".into(),
                    Expr::call_named("__mll_tail", vec![Expr::name("__mll_fu_l")]),
                ));
                stmts.push(Stmt::WhileTrue(Block(loop_body)));
            }
        }

        spill.exit(self);
        scope.restore(self);
        Some(Expr::call(
            Expr::paren(Expr::Func(vec![], FuncBody::Block(Block(stmts)))),
            vec![],
        ))
    }
}

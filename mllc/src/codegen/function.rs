//! Top-level function emission: clause dispatch and where-binding groups.
//!
//! `function_stmts` builds each function as one N-ary Lua function
//! (`Stmt::Function` with clause parameters plus `_eta` padding) and hands
//! multi-clause or refutable definitions to the pattern-match builders. The
//! `where_*` family builds a clause's where bindings: function groups are
//! forward-declared and then assigned so mutual recursion resolves, value
//! bindings are assigned strictly only when `strict_binding_ok` proves it
//! sound, and the clause's local strictness and demand rows are installed
//! for the scope and restored at exit so they never leak into a sibling
//! clause. `function_stmts` is the streaming boundary kept for the module
//! layer.

use crate::tir::*;
use crate::types::Ty;
use super::CodeGen;
use super::lua::{Block, Expr, FnTarget, FuncBody, Stmt};
use super::names::{sanitize_name};
use super::util::{count_arrows, expr_evaluates_global_ref, expr_references_name};
use super::strictness::{bare_var_alias, strict_binding_safe};

/// A snapshot of every `CodeGen` field that constitutes lexical-scope state.
///
/// This struct IS the field list: every scope save/restore in the code
/// generator goes through it, so adding a scope-scoped field to `CodeGen`
/// means adding it here — once — and every site inherits it. The hand-cloned
/// per-site subsets this replaces produced a series of leak bugs, each one a
/// site forgetting one field.
///
/// `capture` clones the full set. `restore` writes the full set back. The
/// `restore_*` variants write back a documented subset — they exist because
/// some scope exits deliberately let part of the state persist (each variant
/// says which part and why; the call sites carry the site-specific rationale).
pub(super) struct ScopeSnapshot {
    /// Names known to hold WHNF values (references skip `__force`).
    concrete_vars: std::collections::HashSet<String>,
    /// Locally-bound names; they shadow `fn_table` slots in `lua_ref`.
    local_vars: std::collections::HashSet<String>,
    /// Count of `local` declarations in the current function scope
    /// (drives the 200-local `_v` spill).
    local_count: usize,
    /// Spilled-local name -> full spill lvalue (`_v[3]`, `_v2[1]`, …).
    var_slots: std::collections::HashMap<String, String>,
    /// Next free `_v` index.
    var_slots_next: usize,
    /// Whether `local _v = {}` has been emitted in the current scope.
    var_table_emitted: bool,
    /// Strictness rows of the where-local functions in scope.
    local_strict_params: std::collections::HashMap<String, Vec<bool>>,
    /// Evaluation rows of the action-returning ones among them.
    local_eval_params: std::collections::HashMap<String, Vec<bool>>,
    /// Structured twin of `local_strict_params`: their demand rows.
    local_demand_rows: std::collections::HashMap<String, crate::demand::LocalRows>,
    /// Where-bound inline candidates in scope (fused-pipeline inliner).
    local_inline_fns: std::collections::HashMap<String, (Vec<String>, crate::tir::TExpr)>,
    /// Emitted parameter counts of the where-local functions in scope (the
    /// local analog of `fixed_arity`): a GENERALIZED where-fn (A19) can be
    /// used at an instantiation with more arrows than its emitted closure
    /// has parameters, and the call must split exactly as for a top-level
    /// callee — locals used to be exempt from `known_callee_arity` on the
    /// grounds that local bindings are monomorphic, which A19 ended.
    local_fn_arity: std::collections::HashMap<String, usize>,
}

impl ScopeSnapshot {
    pub(super) fn capture(cg: &CodeGen) -> Self {
        ScopeSnapshot {
            concrete_vars: cg.concrete_vars.clone(),
            local_vars: cg.local_vars.clone(),
            local_count: cg.local_count,
            var_slots: cg.var_slots.clone(),
            var_slots_next: cg.var_slots_next,
            var_table_emitted: cg.var_table_emitted,
            local_strict_params: cg.local_strict_params.clone(),
            local_eval_params: cg.local_eval_params.clone(),
            local_demand_rows: cg.local_demand_rows.clone(),
            local_inline_fns: cg.local_inline_fns.clone(),
            local_fn_arity: cg.local_fn_arity.clone(),
        }
    }

    /// Full restore: every scope field returns to its captured value.
    pub(super) fn restore(self, cg: &mut CodeGen) {
        cg.concrete_vars = self.concrete_vars;
        cg.local_vars = self.local_vars;
        cg.local_count = self.local_count;
        cg.var_slots = self.var_slots;
        cg.var_slots_next = self.var_slots_next;
        cg.var_table_emitted = self.var_table_emitted;
        cg.local_strict_params = self.local_strict_params;
        cg.local_eval_params = self.local_eval_params;
        cg.local_demand_rows = self.local_demand_rows;
        cg.local_inline_fns = self.local_inline_fns;
        cg.local_fn_arity = self.local_fn_arity;
    }
}

/// Narrow snapshot of name visibility (`local_vars`) and concreteness
/// (`concrete_vars`) — the pair every expression-level scope saves and
/// restores (guarded-case closures, let-IIFEs, lambdas, do-block binder
/// scopes, the inliner's lambdas, the where-group function bodies). These
/// sites never reset the slot counters, so locals declared inside the
/// nested emission deliberately stay counted toward the enclosing function's
/// `_v` spill budget, and any where-scope rows are restored by the pattern
/// emitters themselves. A full [`ScopeSnapshot`] at these per-node sites
/// cloned five collections — two of them module-sized — to write back two;
/// and two sites hand-rolled exactly this pair, the drift the snapshot types
/// exist to prevent.
pub(super) struct VarsSnapshot {
    local_vars: std::collections::HashSet<String>,
    concrete_vars: std::collections::HashSet<String>,
}

impl VarsSnapshot {
    pub(super) fn capture(cg: &CodeGen) -> Self {
        VarsSnapshot { local_vars: cg.local_vars.clone(), concrete_vars: cg.concrete_vars.clone() }
    }
    pub(super) fn restore(self, cg: &mut CodeGen) {
        cg.local_vars = self.local_vars;
        cg.concrete_vars = self.concrete_vars;
    }
}

/// Snapshot of the four scope-managed local-function maps alone, for a
/// `let` group emitted inside an expression or a bind chain: the group's
/// registrations (register_local_fn_groups) must not outlive the let's
/// scope, while the enclosing Lua function scope — its locals, slots and
/// concreteness — is managed by the enclosing emitter's own snapshot.
pub(super) struct LocalRowsSnapshot {
    local_strict_params: std::collections::HashMap<String, Vec<bool>>,
    local_eval_params: std::collections::HashMap<String, Vec<bool>>,
    local_demand_rows: std::collections::HashMap<String, crate::demand::LocalRows>,
    local_inline_fns: std::collections::HashMap<String, (Vec<String>, crate::tir::TExpr)>,
    local_fn_arity: std::collections::HashMap<String, usize>,
}

impl LocalRowsSnapshot {
    pub(super) fn capture(cg: &CodeGen) -> Self {
        LocalRowsSnapshot {
            local_strict_params: cg.local_strict_params.clone(),
            local_eval_params: cg.local_eval_params.clone(),
            local_demand_rows: cg.local_demand_rows.clone(),
            local_inline_fns: cg.local_inline_fns.clone(),
            local_fn_arity: cg.local_fn_arity.clone(),
        }
    }
    pub(super) fn restore(self, cg: &mut CodeGen) {
        cg.local_strict_params = self.local_strict_params;
        cg.local_eval_params = self.local_eval_params;
        cg.local_demand_rows = self.local_demand_rows;
        cg.local_inline_fns = self.local_inline_fns;
        cg.local_fn_arity = self.local_fn_arity;
    }
}

/// Spill scope for an emitted INNER Lua function (a lambda, a let or
/// guarded-case IIFE, a where-group function, a where-IIFE). The inner
/// function has its own 200-local budget, and its spilled locals are
/// per-invocation state — spilling them into the ENCLOSING function's
/// table (which the shared counters used to do) turned them into shared
/// upvalue slots that a recursive call clobbers in its caller's frame.
/// Entering resets the slot counters and switches to a depth-unique table
/// name (`_v2`, `_v3`, …) so the inner `local _vN = {}` never shadows an
/// enclosing table the body still references; entries for OUTER spilled
/// locals stay in `var_slots`, so references to them keep resolving to the
/// enclosing table as genuine upvalues. Exit restores everything.
pub(super) struct FnSpillScope {
    local_count: usize,
    var_slots: std::collections::HashMap<String, String>,
    var_slots_next: usize,
    var_table_emitted: bool,
    spill_table: String,
    spill_depth: usize,
}

impl FnSpillScope {
    pub(super) fn enter(cg: &mut CodeGen) -> Self {
        let saved = FnSpillScope {
            local_count: cg.local_count,
            var_slots: cg.var_slots.clone(),
            var_slots_next: cg.var_slots_next,
            var_table_emitted: cg.var_table_emitted,
            spill_table: cg.spill_table.clone(),
            spill_depth: cg.spill_depth,
        };
        cg.local_count = 0;
        cg.var_slots_next = 0;
        cg.var_table_emitted = false;
        cg.spill_depth += 1;
        cg.spill_table = format!("_v{}", cg.spill_depth + 1);
        saved
    }
    pub(super) fn exit(self, cg: &mut CodeGen) {
        cg.local_count = self.local_count;
        cg.var_slots = self.var_slots;
        cg.var_slots_next = self.var_slots_next;
        cg.var_table_emitted = self.var_table_emitted;
        cg.spill_table = self.spill_table;
        cg.spill_depth = self.spill_depth;
    }
}

impl CodeGen {
    /// Will this binding's slot hold a directly-usable (WHNF) value from the
    /// moment it is assigned — i.e. never a thunk? Seeds `concrete_vars` at
    /// forward-declaration time (see the module layout), where a reference
    /// emitted EARLIER than the binding must already know whether to
    /// `__force` it. The answer must be exact on the `true` side: a missed
    /// force hands a raw thunk to strict positions (an `if` condition read a
    /// thunked False CAF as a truthy table). `false` merely emits an
    /// idempotent extra force. Mirrors the branch structure of
    /// `function_stmts`' value-binding arm, which debug_asserts agreement.
    pub(super) fn slot_always_whnf(&self, func: &TFunction) -> bool {
        let clauses = &func.clauses;
        let Some(first) = clauses.first() else { return true };
        let type_arity = count_arrows(&func.ty);
        let pat_arity = if first.patterns.is_empty() { 0 } else { first.patterns.len() };
        let eta_count = type_arity.saturating_sub(pat_arity);
        if !(clauses.len() == 1 && first.patterns.is_empty() && eta_count == 0) {
            // A real (or eta-expanded point-free) function: the slot holds a
            // Lua function value. (A guarded ZERO-pattern clause is NOT a
            // function — it falls through to the value rules below.)
            return true;
        }
        // Value binding: the arms of function_stmts that stay concrete.
        // The action-closure arm (`is_closure_value`), then the ordinary
        // value rules — which an action that must be EVALUATED to find
        // what it performs follows like any other value.
        if self.is_closure_value(func) {
            return true;
        }
        if !first.guards.is_empty() {
            // A guarded value binding (`x | c = a | otherwise = b`) is
            // desugared by function_stmts into a guard-chain CAF; the
            // chain (an `if` with an error fallback) is never a cheap
            // expression, so the slot is always thunked.
            return false;
        }
        // No question about the binding's own name is asked here: a value
        // that mentions itself is stored and read like every other (see
        // the value-binding arm of function_stmts).
        let first_body = first.plain_body();
        first.where_binds.is_empty()
            && Self::is_cheap(first_body)
            && !Self::contains_trapping_op(first_body)
            && !expr_evaluates_global_ref(first_body)
    }

    /// Is this nullary value binding emitted as a Lua function holding its
    /// flattened body — the `Ty::Forall` CAF wrapper, or an IO/LuaIO action
    /// with nothing to evaluate before its first effect
    /// (`deferring_actions`), whose closure IS the action value? An action
    /// whose body must be evaluated first (`main = if debug then a else
    /// b`, `x = error "boom" :: IO ()`, `run = loop 0` over a `loop` that
    /// selects) is a value like any other: a CAF holding the action its
    /// body evaluates to, evaluated once, when first demanded.
    pub(super) fn is_closure_value(&self, func: &TFunction) -> bool {
        match &func.ty {
            Ty::Forall(_, _) => true,
            // (A dictionary-taking nullary action is no value binding:
            // the function arm emits it as a Lua function over its
            // dictionaries, and its slot is concrete as every function
            // slot is.)
            Ty::IO(_) | Ty::LuaIO(_, _) => {
                self.deferring_actions.contains(&func.name) || !func.dict_params.is_empty()
            }
            _ => false,
        }
    }

    /// A nullary IO/LuaIO value binding as `function_stmts`' value arm
    /// sees it: one clause, no patterns, no guards, nothing to eta-expand,
    /// no dictionary parameters.
    pub(super) fn is_nullary_action_value(func: &TFunction) -> bool {
        let desugared;
        let func = match Self::desugar_guarded_value(func, &func.name) {
            Some(f) => { desugared = f; &desugared }
            None => func,
        };
        let [clause] = func.clauses.as_slice() else { return false };
        clause.patterns.is_empty()
            && clause.guards.is_empty()
            && func.dict_params.is_empty()
            && count_arrows(&func.ty) == 0
            && matches!(&func.ty, Ty::IO(_) | Ty::LuaIO(_, _))
    }

    /// How many VALUE parameters `function_stmts` emits for this definition —
    /// its clause patterns plus the `_eta` padding that brings the parameter
    /// list up to the declared type's arrow count. This is the arity every
    /// call site must respect under the N-ary convention, and it is fixed by
    /// the DECLARED type: a use at an instantiation that turns the result
    /// variable into a function (`const inc "x" 3`, where `const :: a -> b ->
    /// a` is emitted with two parameters) has MORE outstanding arguments than
    /// the callee takes, and Lua silently discards the excess. `known_callee_arity`
    /// reads this to split such a call into a saturating one plus an
    /// application of its result (see `split_call_ast`).
    ///
    /// Dictionary parameters are not counted: they precede the value
    /// parameters and are supplied by the DictCall lowering, not by the value
    /// spine. A value binding (no patterns, nothing to eta-expand) is 0 — its
    /// slot holds a value or a nullary action, never a function of arguments.
    ///
    /// The two function-emitting arms of `function_stmts` debug_assert their
    /// emitted parameter list against this, so the prediction and the emission
    /// cannot drift (the same discipline as `slot_always_whnf` and
    /// `direct_perform_arity`).
    pub(super) fn emitted_value_arity(func: &TFunction) -> usize {
        let Some(first) = func.clauses.first() else { return 0 };
        let pat_arity = func.clauses.iter().map(|c| c.patterns.len()).max().unwrap_or(0);
        pat_arity + count_arrows(&func.ty).saturating_sub(first.patterns.len())
    }

    /// Is this binding emitted DIRECT-PERFORM — with a Lua function whose
    /// body IS the IO action, so calling it saturated performs and returns
    /// a result in the runners' range (see the __mll_run contract in the
    /// runtime)? `Some(n)` gives the saturating argument count. Two arms of
    /// `function_stmts` emit that way, and this predicate mirrors their
    /// branch structure exactly (function_stmts checks agreement at each
    /// arm, so the two cannot drift):
    ///
    ///  * the nullary IO/LuaIO value arm (`main :: IO ()`, `loop :: IO a`):
    ///    one clause, no patterns, no guards, nothing to eta-expand, and a
    ///    body with nothing to evaluate before its first effect
    ///    (`is_closure_value`) — the slot holds the action closure itself,
    ///    which is the action VALUE the name denotes; the `Ty::Forall` CAF
    ///    wrapper that arm also emits is a deferred value, not a performing
    ///    action, so it is excluded, and so is an action that must be
    ///    evaluated first, whose slot holds a suspension of its value;
    ///  * the performer of a performer / action-builder pair
    ///    (`splits_performer`) — the name's own slot holds the builder.
    ///
    /// Both decline dictionary-taking functions: their call spine carries
    /// dictionary arguments the saturation count cannot see. Multi-clause
    /// and guarded functions are two-level builders (dispatch returns an
    /// action closure) and are never direct-perform. Consumed by
    /// `module_stmts` to seed `direct_perform_fns` before emission.
    pub(super) fn direct_perform_arity(&self, func: &TFunction) -> Option<usize> {
        // A guarded value binding is rewritten first, exactly as
        // function_stmts does — after the rewrite it is a plain value
        // clause (an action-typed one has an `if` chain for its body, and
        // is never a deferring closure).
        let desugared;
        let func = match Self::desugar_guarded_value(func, &func.name) {
            Some(f) => { desugared = f; &desugared }
            None => func,
        };
        if !func.dict_params.is_empty() {
            return None;
        }
        let [clause] = func.clauses.as_slice() else { return None };
        if !clause.guards.is_empty() {
            return None;
        }
        let type_arity = count_arrows(&func.ty);
        let eta_count = type_arity.saturating_sub(clause.patterns.len());
        if eta_count > 0 {
            return None;
        }
        if clause.patterns.is_empty() {
            return (matches!(&func.ty, Ty::IO(_) | Ty::LuaIO(_, _))
                && self.is_closure_value(func))
            .then_some(0);
        }
        Self::splits_performer(func).then_some(clause.patterns.len())
    }

    /// Is this function emitted as a PERFORMER / ACTION-BUILDER pair? The
    /// single-clause, guard-free, all-simple-pattern arm of `function_stmts`
    /// whose type returns an IO/LuaIO action (nothing to eta-expand, not an
    /// ST action, and not the nullary value arm — at least one value or
    /// dictionary parameter) flattens its body into statements that run
    /// the action's effects when the Lua function is CALLED. That Lua
    /// function is the performer; it lives in its own slot
    /// (`performer_slots`) and is reached only by a saturated call in
    /// action-run position (`perform_call_ast`). The function's own slot —
    /// what its name denotes everywhere else: a call in value position, a
    /// first-class reference, a partial application, a dictionary entry,
    /// an export — holds the action builder: a closure around the
    /// performer call when the clause has nothing to evaluate before its
    /// first effect (`deferring_actions`), and otherwise the clause emitted
    /// once more as a function that evaluates the selection and returns the
    /// selected action (`evaluating_builder_block`). So calling the function
    /// value never performs, exactly as applying a Haskell function that
    /// returns `IO a` only evaluates to the action. Mirrors the arm's dispatch
    /// (function_stmts records which arm it took and checks it against
    /// this, the `slot_always_whnf` discipline).
    pub(super) fn splits_performer(func: &TFunction) -> bool {
        let desugared;
        let func = match Self::desugar_guarded_value(func, &func.name) {
            Some(f) => { desugared = f; &desugared }
            None => func,
        };
        let [clause] = func.clauses.as_slice() else { return false };
        if !clause.guards.is_empty() {
            return false;
        }
        if count_arrows(&func.ty) > clause.patterns.len() {
            return false;
        }
        if clause.patterns.is_empty() && func.dict_params.is_empty() {
            return false;
        }
        Self::emission_all_simple(clause)
            && !Self::returns_st(&func.ty)
            && Self::returns_action(&func.ty)
    }

    /// A guarded VALUE binding — one clause, zero patterns, nothing to
    /// eta-expand — is a CAF whose body is its guard chain. Rewrite it
    /// into a plain value clause whose body is the desugared chain (nested
    /// `if` with a non-exhaustive-guards error fallback, the same lowering
    /// where-bindings get in the parser), so the value-binding arm handles
    /// it. Without this the clause fell through to the function arm and
    /// was emitted as a NULLARY Lua function while `slot_always_whnf`
    /// predicted a WHNF value — use sites then read the slot bare and did
    /// arithmetic on a function value. An IO/LuaIO action is such a value
    /// too: `x | c = a | otherwise = b` is the action its guards select,
    /// evaluated once, when first demanded — the chain is an `if`, so the
    /// binding is never a deferring closure (`is_closure_value`). (Action
    /// types were once excluded here; the nullary function emitted for
    /// them was run as if it were the action, so its guard chain ran and
    /// the action it selected was returned as the RESULT, unperformed.)
    /// The `Ty::Forall` CAF wrapper keeps the function arm. `shown` is the
    /// binding's name for the runtime error message (its source name, not
    /// its canonical one).
    pub(super) fn desugar_guarded_value(func: &TFunction, shown: &str) -> Option<TFunction> {
        let [clause] = func.clauses.as_slice() else { return None };
        if clause.guards.is_empty()
            || !clause.patterns.is_empty()
            || count_arrows(&func.ty) != 0
            || matches!(&func.ty, Ty::Forall(_, _))
        {
            return None;
        }
        let fallback = TExpr::new(
            TExprKind::App(
                Box::new(TExpr::new(TExprKind::Var("error".into()), Ty::Unit)),
                Box::new(TExpr::new(
                    TExprKind::Lit(TLiteral::Str(
                        crate::ast::function_failure(shown).into_bytes(),
                    )),
                    Ty::Con("String".into()),
                )),
            ),
            func.ty.clone(),
        );
        let chain = clause.guards.iter().rev().fold(fallback, |els, g| {
            TExpr::new(
                TExprKind::If {
                    cond: Box::new(g.condition.clone()),
                    then_branch: Box::new(g.body.clone()),
                    else_branch: Box::new(els),
                },
                func.ty.clone(),
            )
        });
        let mut func = func.clone();
        func.clauses[0].guards = Vec::new();
        func.clauses[0].body = Some(chain);
        Some(func)
    }

    /// The statements of one top-level function, whose match fall-off
    /// names it as the program does (`failure_name`).
    pub(super) fn function_stmts(&mut self, func: &TFunction) -> Vec<Stmt> {
        let shown = self.failure_name(&func.name);
        let saved = self.fn_fall_off.replace(shown.clone());
        let stmts = self.function_stmts_named(func, &shown);
        self.fn_fall_off = saved;
        stmts
    }

    /// A definition's name in the text of its match failure: the source
    /// name it was generated from — the method `k` for an instance's
    /// `k·Bool`, `f` for a specialization of `f` — in the spelling its
    /// module wrote.
    fn failure_name(&self, name: &str) -> String {
        let stem = self.fn_origin(name);
        let written = self.source_names.get(stem).map(String::as_str).unwrap_or(stem);
        crate::lexer::unqualified(written).to_string()
    }

    fn function_stmts_named(&mut self, func: &TFunction, shown: &str) -> Vec<Stmt> {
        // Guarded value bindings become guard-chain CAFs first — see
        // `desugar_guarded_value` (and its mirror rule in `slot_always_whnf`).
        let desugared;
        let func = match Self::desugar_guarded_value(func, shown) {
            Some(f) => { desugared = f; &desugared }
            None => func,
        };
        let lua_name = sanitize_name(&func.name);
        let clauses = &func.clauses;
        // The direct-perform outcome this emission actually takes (`Some(n)`
        // at the two arms whose Lua function body IS the action). Every exit
        // checks it against the module-level prediction
        // (`direct_perform_arity` via `direct_perform_fns`), on BOTH sides:
        // a predicted-but-not-emitted entry would let a caller drop the
        // runner around an unperformed action; an emitted-but-unpredicted
        // arm merely loses the bare tail. See check_direct_perform_prediction.
        let mut emitted_direct_perform: Option<usize> = None;
        self.run_entry_forces.clear();
        let scope = ScopeSnapshot::capture(self);
        self.local_count = 0;
        self.var_slots.clear();
        self.var_slots_next = 0;
        self.var_table_emitted = false;
        self.spill_table = "_v".to_string();
        self.spill_depth = 0;
        // The demand the whole program provably places on this function's
        // result (deep only when every call site applies it) — seeds the
        // demanded-binding analysis of result-position expressions.
        self.cur_result_demand = self.demand_info.rows.result_demand(&func.name);

        if clauses.is_empty() {
            scope.restore(self);
            self.check_direct_perform_prediction(func, emitted_direct_perform);
            return Vec::new();
        }

        // Eta-expand: if the function has fewer patterns than type arrows,
        // add extra params so the Lua function matches the expected arity.
        // This handles point-free definitions like: f x = g x  (written as f = g)
        let type_arity = count_arrows(&func.ty);
        let pat_arity = if clauses[0].patterns.is_empty() { 0 } else { clauses[0].patterns.len() };
        let eta_count = type_arity.saturating_sub(pat_arity);

        if clauses.len() == 1 && clauses[0].patterns.is_empty() && clauses[0].guards.is_empty()
            && eta_count == 0 && func.dict_params.is_empty() {
            // A genuine value binding: no parameters and the type has no
            // outstanding arrows to eta-expand — and no DICTIONARY
            // parameters: a parameterized instance's dictform for a
            // NULLARY method (`def = [def]` in the `[a]` instance) has
            // empty patterns but takes its context's dictionaries, and
            // this arm once emitted it as a CAF thunk with the dictionary
            // parameter left as a free (nil) global (F23). With dict
            // params it falls through to the function branch, which emits
            // a real function over them.
            // A point-free *function* alias
            // (`f = g`, where the type still has arrows so eta_count > 0) is
            // NOT handled here — it falls through to the function branch, which
            // eta-expands it into a real callable that looks the referent up at
            // call time. Emitting it as a value instead would either capture a
            // not-yet-assigned slot (forward reference -> nil) or leave a thunk
            // where callers expect a directly-callable function.
            // Check if this is a value binding (non-function type) or a
            // zero-arg function (IO action / thunk)
            let is_io_action = self.is_closure_value(func);

            // Which arm emits the value is decided by the value's own shape
            // and never by whether it mentions the binding's name. A value
            // that refers to itself (`xs = 1 : map (+ 1) xs`, `p = (1, \x ->
            // fst p + x)`) is the one-element case of values that refer to
            // each other, and needs nothing of its own: the reference is a
            // read of the binding's slot like any other. Read at load time
            // (outside a lambda) it disqualifies the eager arm exactly as a
            // read of any other binding does (`expr_evaluates_global_ref`),
            // so the value is suspended and the read happens when the thunk
            // runs, after the slot is assigned; forced from inside its own
            // evaluation it is the ⊥ GHC reports as `<<loop>>`.
            let mut stmts = Vec::new();
            let is_concrete;
            if is_io_action {
                // Wrap in a function (IO action, needs to be called)
                // Use the IO bind-chain builder to flatten do-block let/bind
                // chains into sequential local statements instead of nested
                // IIFEs.
                let target = self.fn_target(&lua_name);
                let demanded = self.clause_demanded(&clauses[0], true);
                // The where-locals live inside the emitted Lua function only;
                // their registration ends with its body, before the
                // definition's own target is written.
                let where_scope = VarsSnapshot::capture(self);
                let mut body = self.where_binds_stmts(&clauses[0], demanded);
                // Direct-perform: the emitted function's body IS the action,
                // so a saturated tail call to it (from its own body or any
                // other) may return bare — see direct_perform_arity, which
                // predicted this arm's outcome for the module-level map,
                // and action_run_ast. Only for genuine IO/LuaIO — the
                // Ty::Forall CAF wrapper this arm also emits is a deferred
                // value, not a performing action.
                if matches!(&func.ty, Ty::IO(_) | Ty::LuaIO(_, _)) && func.dict_params.is_empty() {
                    emitted_direct_perform = Some(0);
                }
                body.extend(self.bind_chain_block(clauses[0].plain_body(), true).0);
                where_scope.restore(self);
                stmts.push(Stmt::Function { target, params: Vec::new(), body: Block(body) });
                is_concrete = true;
            } else if clauses[0].where_binds.is_empty() && Self::is_cheap(clauses[0].plain_body())
                && !Self::contains_trapping_op(clauses[0].plain_body())
                && !expr_evaluates_global_ref(clauses[0].plain_body()) {
                // Cheap value binding that does not eagerly dereference another
                // top-level binding — safe to evaluate eagerly at module load.
                // A binding like `y = x` or `useX = x + 1` that reads a global
                // (possibly defined later in the file) falls through to the
                // thunk branch below, deferring the read past module load when
                // the slot is still nil.
                // A trapping op (a literal zero divisor the folds declined)
                // must NOT run at load: the CAF is ⊥, and GHC raises it only
                // if the binding is ever demanded — so it stays a thunk.
                let rhs = self.expr_ast(clauses[0].plain_body());
                stmts.push(self.var_decl_stmt(&lua_name, rhs));
                is_concrete = true;
            } else if clauses[0].where_binds.is_empty() {
                // Expensive value binding with no where clause — thunk
                let rhs = self.expr_ast(clauses[0].plain_body());
                stmts.push(self.var_decl_stmt(&lua_name, Expr::thunk(rhs)));
                is_concrete = false;
            } else {
                // Value binding with where clause — wrap in thunked IIFE to scope the locals.
                // Same containment as the IO arm above: the where names are
                // locals of the IIFE.
                let where_scope = VarsSnapshot::capture(self);
                // The thunked IIFE is its own Lua function scope.
                let spill = FnSpillScope::enter(self);
                // A value: an action-typed one is evaluated by this
                // thunk, never performed by it.
                let demanded = self.clause_demanded(&clauses[0], false);
                let mut body = self.where_binds_stmts(&clauses[0], demanded);
                body.push(Stmt::Return(self.expr_ast(clauses[0].plain_body())));
                spill.exit(self);
                where_scope.restore(self);
                let thunk = Expr::call_named(
                    "__thunk",
                    vec![Expr::Func(vec![], FuncBody::Block(Block(body)))],
                );
                stmts.push(self.var_decl_stmt(&lua_name, thunk));
                is_concrete = false;
            }
            stmts.push(Stmt::Raw(String::new()));
            // A value binding leaves NOTHING behind in the scope state: its
            // value lives in the name's own definition target
            // (`var_decl_stmt`: the `__mll_fn` slot of a source-level name,
            // a module-scope `local` for a compiler-generated `__mll_` one,
            // which `lua_ref` reads by its bare name without any
            // registration), and that is what every reference to the name
            // resolves to — from a definition emitted earlier, from one
            // emitted later, and from the binding's own body. Every name
            // its body bound was a local of that body. (This arm once kept `local_vars` as grown, for a
            // binding that mentioned its own name and was written to a bare
            // Lua name instead of its slot: later definitions then read the
            // bare name, earlier ones the slot nobody assigned — and a
            // binding whose body merely bound a LOCAL of its own spelling
            // took the same path. Q83.)
            scope.restore(self);
            // The forward-declaration seeding predicted this outcome from the
            // same predicate; a mismatch means an earlier-emitted reference
            // already chose its force wrongly — a wrongly-unforced (or
            // doubly-forced) value in already-emitted code, so this must
            // fail the compile in release builds too (F11), not just
            // debug-assert.
            if is_concrete != self.slot_always_whnf(func) && self.internal_error.is_none() {
                self.internal_error = Some(format!(
                    "internal: slot_always_whnf out of sync with function_stmts \
                     for '{}' (predicted {}, emitted {}) — an already-emitted \
                     reference chose its force from the wrong belief; please \
                     report this",
                    func.name,
                    self.slot_always_whnf(func),
                    is_concrete
                ));
            }
            if is_concrete {
                self.concrete_vars.insert(lua_name);
            } else {
                // Thunked value — must NOT be concrete (needs __force)
                self.concrete_vars.remove(&lua_name);
            }
            self.check_direct_perform_prediction(func, emitted_direct_perform);
            return stmts;
        }

        if Self::emission_single_clause(func) {
            let clause = &clauses[0];
            // Set by the action arm below: the body is a performer, and
            // the function's own slot gets its action builder.
            let mut split_performer = false;
            let dict_param_names: Vec<String> = func.dict_params.iter().map(|(_, p)| sanitize_name(p)).collect();
            let mut params: Vec<String> = (0..clause.patterns.len()).map(|i| format!("_arg{}", i)).collect();
            let eta_params: Vec<String> = (0..eta_count).map(|i| format!("_eta{}", i)).collect();
            params.extend(eta_params.iter().cloned());
            debug_assert_eq!(params.len(), Self::emitted_value_arity(func),
                "emitted_value_arity disagrees with the single-clause emission of '{}'",
                func.name);
            let mut all_params = dict_param_names.clone();
            all_params.extend(params.iter().cloned());
            let target = self.fn_target(&lua_name);
            let mut body = Vec::new();
            // The function name is concrete (it's a function value) — allow
            // self-recursive calls to skip __force
            self.concrete_vars.insert(lua_name.clone());
            // The Lua parameters are binders (bind_params: bound, and
            // counted as the function's first locals): a dictionary
            // parameter is a table value and is claimed at once; `_argN` is
            // claimed per its convention row below.
            self.bind_params(&all_params);
            for dp in &dict_param_names { self.concrete_vars.insert(dp.clone()); }

            let all_simple = Self::emission_all_simple(clause);
            if all_simple {
                // Bind each parameter per its convention row (see
                // analyze_param_conventions — the same row every call site
                // reads): Cheap and SiteForced bind bare and concrete (their
                // WHNF-ness is the call sites' obligation), EntryForced
                // forces once at entry, Lazy stays a raw thunk-or-value.
                let conv_row = self.param_conv.get(&func.name).cloned();
                for (i, pat) in clause.patterns.iter().enumerate() {
                    if let TPattern::Var(v, _) = pat {
                        let sname = sanitize_name(v);
                        let conv = conv_row.as_ref().and_then(|r| r.get(i)).copied()
                            .unwrap_or(super::analysis::ParamConv::Lazy);
                        let (pre, decl) = self.declare_local_parts(&sname);
                        if let Some(s) = pre { body.push(s); }
                        match conv {
                            super::analysis::ParamConv::Cheap => {
                                body.push(decl.stmt(Expr::name(format!("_arg{}", i))));
                                self.concrete_vars.insert(sname);
                            }
                            super::analysis::ParamConv::SiteForced => {
                                // Every call site passes WHNF; refutation
                                // builds check the claim at entry.
                                body.push(decl.stmt(self.claim_checked(
                                    "__assert_whnf",
                                    Expr::name(format!("_arg{}", i)),
                                )));
                                self.concrete_vars.insert(sname);
                            }
                            super::analysis::ParamConv::EntryForced => {
                                body.push(decl.stmt(Expr::force(Expr::name(format!("_arg{}", i)))));
                                self.concrete_vars.insert(sname);
                            }
                            super::analysis::ParamConv::Lazy => {
                                body.push(decl.stmt(Expr::name(format!("_arg{}", i))));
                            }
                        }
                    }
                }
                // What this Lua function does with the clause's action,
                // which decides where the where group lives and what its
                // eager bindings may count as demanded (clause_demanded):
                // an ST function whose body has nothing to evaluate before
                // its first effect returns ONE closure over the whole
                // clause, where group included — the group's values are
                // then evaluated when the action runs, exactly like a
                // performer's; a performer runs the clause; every other
                // function evaluates the clause result here, and its where
                // group with it.
                let st = eta_count == 0 && Self::returns_st(&func.ty);
                let st_closure = st
                    && self.action_eval_is_total_under(clause.plain_body(), &|n| {
                        clause.where_binds.iter().any(|b| b.name == n)
                    });
                let performs = eta_count == 0 && !st && Self::returns_action(&func.ty);
                if !st_closure {
                    let demanded = self.clause_demanded(clause, performs);
                    body.extend(self.where_binds_stmts(clause, demanded));
                }
                if eta_count > 0 {
                    // Eta-expand: apply the extra params to the body (see
                    // eta_call_ast for the force-vs-paren callee shapes).
                    let call = self.eta_call_ast(clause.plain_body(), &eta_params);
                    body.push(Stmt::Return(call));
                } else if st_closure {
                    // ST-returning function with nothing to evaluate: the
                    // function returns the action closure over its whole
                    // body (deferred computation). The closure is called
                    // by __mll_run in bind chains. The parameters only its
                    // run forces are forced when it starts.
                    let vars = self.clause_run_force_vars(func, clause);
                    self.run_entry_forces
                        .insert(clause.plain_body() as *const TExpr as usize, vars);
                    let where_scope = VarsSnapshot::capture(self);
                    let demanded = self.clause_demanded(clause, true);
                    let mut chain = self.where_binds_stmts(clause, demanded);
                    chain.extend(self.bind_chain_block(clause.plain_body(), true).0);
                    where_scope.restore(self);
                    body.push(Stmt::Return(Expr::Func(vec![], FuncBody::Block(Block(chain)))));
                } else if st {
                    // ST-returning function whose body SELECTS its action
                    // (an `if`, a `case`, a call): the selection is
                    // evaluated when the function is applied, and each
                    // selected chain is the action closure it returns —
                    // GHC evaluates `f x` to WHNF exactly so. (The whole
                    // body inside one closure deferred the selection into
                    // the performance: `seq (f undefined) ()` returned.)
                    let vars = self.clause_run_force_vars(func, clause);
                    self.register_run_entry_forces(clause.plain_body(), &vars);
                    body.extend(self.bind_chain_block(clause.plain_body(), false).0);
                } else if Self::returns_action(&func.ty) {
                    // IO-returning function: flatten bind chains, performing
                    // sub-actions directly. This Lua function is the
                    // PERFORMER — calling it runs the action — so it goes
                    // to its own slot, and the function's slot gets the
                    // action builder below (see splits_performer).
                    // Direct-perform: a saturated tail call to the
                    // performer (from its own body or any other) performs
                    // and forwards its own runner-normalized result, so it
                    // may return bare — Lua's tail-call form (see
                    // direct_perform_arity, which predicted this arm's
                    // outcome for the module-level map, and
                    // action_run_ast). Dict-taking functions are declined:
                    // their call spine carries dictionary arguments this
                    // saturation count cannot see, so their callers always
                    // go through the builder.
                    if func.dict_params.is_empty() {
                        emitted_direct_perform = Some(clause.patterns.len());
                    }
                    split_performer = true;
                    body.extend(self.bind_chain_block(clause.plain_body(), true).0);
                } else {
                    // Pure function: use the plain bind-chain builder for the
                    // body so If/>>=/>> flatten into statements instead of IIFEs
                    body.extend(self.bind_chain_block(clause.plain_body(), false).0);
                }
            } else {
                // Destructuring clause: the convention row carries the
                // forces_scrutinee decision (EntryForced), or its site-forced
                // upgrade — the sites then deliver the WHNF the match reads.
                let conv_row = self.param_conv.get(&func.name).cloned();
                for (i, p) in params.iter().enumerate() {
                    let conv = conv_row.as_ref().and_then(|r| r.get(i)).copied()
                        .unwrap_or(super::analysis::ParamConv::Lazy);
                    match conv {
                        super::analysis::ParamConv::EntryForced => {
                            body.push(Stmt::Assign(p.clone(), Expr::force(Expr::name(p.clone()))));
                            self.concrete_vars.insert(p.clone());
                        }
                        super::analysis::ParamConv::SiteForced => {
                            if self.whnf_assert {
                                body.push(Stmt::Assign(p.clone(), self.claim_checked(
                                    "__assert_whnf", Expr::name(p.clone()))));
                            }
                            self.concrete_vars.insert(p.clone());
                        }
                        super::analysis::ParamConv::Cheap
                        | super::analysis::ParamConv::Lazy => {}
                    }
                }
                // The clause's where group is NOT emitted here: a where
                // group belongs to the emitter that has just bound the
                // clause's pattern variables, and for a destructuring clause
                // that is clause_intro_stmts (pattern.rs), reached through
                // pattern_match_block below. This arm once emitted the group
                // itself first, before any pattern variable was a local, and
                // clause_intro_stmts emitted it again after the bindings
                // (`where_binds_stmts` forward-declares only names not yet
                // local, so the second copy was bare assignments, not a
                // duplicate `local`): an eager where value read the pattern
                // variables as nil globals — `f (a, b) = a + b + c where c =
                // a * 10` raised "arithmetic on a nil value" — and a lazy one
                // survived only because the second thunk overwrote the first.
                // The all-simple arm above keeps its own emission: its
                // parameters are the pattern variables, bound by the arm
                // itself, and it never enters pattern_match_block.
                // The eta padding must be CONSUMED here too (G9): the match
                // tail applies the clause result to it. This arm once
                // passed none, so a destructuring single-clause function
                // with fewer patterns than arrows and a function-valued
                // body (`showsPrec d (Cx a b) = showParen …` at three
                // arrows) declared `_eta0` and returned the closure
                // unapplied — a saturated call yielded a function value.
                self.register_clauses_run_entry_forces(func);
                body.extend(self.pattern_match_block(&params, clauses, &eta_params).0);
            }
            self.run_entry_forces.clear();
            scope.restore(self);
            let stmts = if split_performer {
                // The builder of a function whose body selects its action
                // evaluates that selection itself — a second emission of
                // the clause, in its own scope.
                let builder = (!self.deferring_actions.contains(&func.name))
                    .then(|| self.evaluating_builder_block(func, clause, &all_params, &dict_param_names));
                self.performer_pair_stmts(func, target, all_params, Block(body), builder)
            } else {
                vec![
                    Stmt::Function { target, params: all_params, body: Block(body) },
                    Stmt::Raw(String::new()),
                ]
            };
            self.concrete_vars.insert(lua_name);
            self.check_direct_perform_prediction(func, emitted_direct_perform);
            return stmts;
        }

        // Multiple clauses or guards
        let dict_param_names: Vec<String> = func.dict_params.iter().map(|(_, p)| sanitize_name(p)).collect();
        let num_params = clauses.iter().map(|c| c.patterns.len()).max().unwrap_or(0);
        let mut params: Vec<String> = (0..num_params).map(|i| format!("_arg{}", i)).collect();
        let eta_params_multi: Vec<String> = (0..eta_count).map(|i| format!("_eta{}", i)).collect();
        params.extend(eta_params_multi.iter().cloned());
        debug_assert_eq!(params.len(), Self::emitted_value_arity(func),
            "emitted_value_arity disagrees with the multi-clause emission of '{}'",
            func.name);
        // Eta padding must be CONSUMED, not just declared: every clause and
        // guard result is applied to the padding parameters by
        // match_tail_stmts, which receives them from the pattern_match_block
        // call below (the single-clause arm above does the same inline;
        // this arm's clause bodies used to ignore them, G9).
        let mut all_params = dict_param_names.clone();
        all_params.extend(params.iter().cloned());
        let target = self.fn_target(&lua_name);
        let mut body = Vec::new();
        self.concrete_vars.insert(lua_name.clone());
        // The Lua parameters are binders (bind_params: bound, and counted
        // as the function's first locals); the dictionary parameters are
        // table values, claimed at once.
        self.bind_params(&all_params);
        for dp in &dict_param_names { self.concrete_vars.insert(dp.clone()); }
        // Bind each parameter per its convention row (see
        // analyze_param_conventions, which folds the first-clause rule
        // (first_clause_forces_on_every_path), the demand row — a guard
        // chain like `go n i | i >= 64 = n | …` would otherwise re-force n
        // and i at every use — and the always-cheap judgment into one
        // decision the call sites share). An arg scrutinized only by LATER
        // clauses, or by the first clause to the right of a column that can
        // fail, stays Lazy and is forced inside the clause conditions — once
        // at the chain split when earlier clauses have failed (see
        // later_clause_force_col), per use otherwise — GHC's top-to-bottom,
        // left-to-right laziness: `zip [] _` must return `[]` without forcing
        // the second argument, and `f (x : _) (y : _) = …; f _ _ = 0` must
        // return 0 for `f [] ⊥`.
        let conv_row = self.param_conv.get(&func.name).cloned();
        for (i, p) in params.iter().enumerate() {
            if i >= num_params { break; }
            let conv = conv_row.as_ref().and_then(|r| r.get(i)).copied()
                .unwrap_or(super::analysis::ParamConv::Lazy);
            match conv {
                super::analysis::ParamConv::EntryForced => {
                    // Forced on every path — force once at entry.
                    body.push(Stmt::Assign(p.clone(), Expr::force(Expr::name(p.clone()))));
                    self.concrete_vars.insert(p.clone());
                }
                super::analysis::ParamConv::SiteForced => {
                    // Forced on every path, and every call site delivers
                    // WHNF; refutation builds check the claim at entry.
                    if self.whnf_assert {
                        body.push(Stmt::Assign(p.clone(), self.claim_checked(
                            "__assert_whnf", Expr::name(p.clone()))));
                    }
                    self.concrete_vars.insert(p.clone());
                }
                super::analysis::ParamConv::Cheap => {
                    // All callers pass concrete values — mark concrete only.
                    self.concrete_vars.insert(p.clone());
                }
                super::analysis::ParamConv::Lazy => {}
            }
        }
        self.register_clauses_run_entry_forces(func);
        body.extend(self.pattern_match_block(&params, clauses, &eta_params_multi).0);
        self.run_entry_forces.clear();
        let stmts = vec![
            Stmt::Function { target, params: all_params, body: Block(body) },
            Stmt::Raw(String::new()),
        ];
        scope.restore(self);
        self.concrete_vars.insert(lua_name);
        self.check_direct_perform_prediction(func, emitted_direct_perform);
        stmts
    }

    /// Apply the `_eta` padding parameters to an emitted clause-result
    /// expression — the consuming half of the N-ary convention
    /// (`count_arrows` in util.rs): the emitted Lua function's parameter
    /// list is padded to the full arrow count and every call site passes
    /// outstanding arguments IN THE SAME flat call, and Lua silently
    /// discards arguments beyond the parameter list — so a body that
    /// returns a function must be applied to the padding here (G9:
    /// `pick True h = h` at four arrows returned `h` unapplied, and a
    /// saturated `pick True f 1 2` printed a function value).
    ///
    /// The body is emitted in CALLEE position (`callee_ast`), which for a
    /// bare name yields the name itself — never the eta-expanded closure a
    /// first-class reference gets (`widened_ref_ast`) — so a fixed-arity body
    /// reached with more padding than it has parameters (`f = const` at three
    /// arrows) is split here instead, exactly as at any other call site.
    /// When the emission is a function literal (a lambda, or the
    /// parenthesized closure a partial application builds), it is WHNF by
    /// construction — a `__force` wrapper would be a no-op the peephole
    /// cannot collapse, because the callee position needs the grouping the
    /// force call happens to provide (Lua cannot call a bare
    /// `function … end`), and it would hide the immediate application from
    /// the beta-reduction peephole. Every other shape keeps the force: the
    /// callee must be a function value, not a thunk.
    ///
    /// A body that is a partial application — an application spine headed
    /// by a name, constructor or operator with exactly the padding's
    /// arrows outstanding (`inc = add (slow 10)`) — applied to the padding
    /// IS the saturated call `add (slow 10) _eta0`, and is emitted as that
    /// call: the ordinary application arm with the padding parameters as
    /// its last arguments. Built as a closure and applied, the partial
    /// application's captured arguments would be bound per call
    /// (`captured_arg_ast` hoists them at closure-build time, which here is
    /// every call) and the closure allocated per call. The saturated form
    /// evaluates each argument exactly as a direct call would — a strict
    /// one in place, a lazy one suspended — and none before the call.
    pub(super) fn eta_call_ast(&mut self, body: &TExpr, eta_params: &[String]) -> Expr {
        if let Some(saturated) = Self::saturate_partial_body(body, eta_params) {
            // The padding parameters enter the call as the typed-IR
            // variables `__eta<i>` — a compiler name is its own Lua
            // spelling — each registered for this emission as a local read
            // through the parameter `_eta<i>` the function declares (the
            // spill-slot map is exactly "the expression a local is read
            // through"). Their reads are forced where a lazily passed
            // argument would be: a caller delivers the padding like any
            // argument, possibly a thunk.
            let saved: Vec<(String, bool, Option<String>)> = eta_params
                .iter()
                .map(|p| {
                    let v = Self::eta_var_name(p);
                    let was_local = self.local_vars.contains(&v);
                    let slot = self.var_slots.insert(v.clone(), p.clone());
                    self.local_vars.insert(v.clone());
                    (v, was_local, slot)
                })
                .collect();
            let e = self.expr_ast(&saturated);
            for (v, was_local, slot) in saved {
                if !was_local {
                    self.local_vars.remove(&v);
                }
                match slot {
                    Some(prev) => { self.var_slots.insert(v, prev); }
                    None => { self.var_slots.remove(&v); }
                }
            }
            return e;
        }
        let arity = self.known_callee_arity(body);
        let body_e = self.callee_ast(body);
        let callee = match body_e {
            Expr::Func(ps, b) => Expr::paren(Expr::Func(ps, b)),
            Expr::Paren(inner) if matches!(inner.as_ref(), Expr::Func(..)) => {
                Expr::Paren(inner)
            }
            e => Expr::force(e),
        };
        // The padding lands in the body's own parameters: a runtime
        // definition taking one as a callback gets it adapted, exactly as at
        // any other call site (adapt_runtime_args).
        let eta_args: Vec<Expr> = eta_params.iter().map(|p| Expr::name(p.clone())).collect();
        let eta_args = self.adapt_runtime_args(body, eta_args, &Self::arrow_params(&body.ty));
        Self::split_call_ast(callee, eta_args, arity)
    }

    /// The typed-IR variable a padding parameter is read as in a
    /// saturated body (`_eta0` → `__eta0`; see `eta_call_ast`).
    fn eta_var_name(eta_param: &str) -> String {
        format!("_{eta_param}")
    }

    /// The saturated application `body eta_params…` when `body` is a
    /// partial application whose outstanding arrows are exactly the
    /// padding (see `eta_call_ast`); `None` for any other body shape, which
    /// is applied as a function value. Each padding parameter is typed by
    /// the arrow it saturates, so the application arm's rows, arity split
    /// and callback adaptation see the call as written.
    fn saturate_partial_body(body: &TExpr, eta_params: &[String]) -> Option<TExpr> {
        let mut head = body;
        loop {
            match &head.kind {
                TExprKind::App(f, _) => head = f.as_ref(),
                TExprKind::Paren(inner) => head = inner.as_ref(),
                _ => break,
            }
        }
        if !matches!(&head.kind, TExprKind::Var(_) | TExprKind::Con(_) | TExprKind::OpFunc(_))
            || !matches!(&body.kind, TExprKind::App(..))
            || count_arrows(&body.ty) != eta_params.len()
        {
            return None;
        }
        let mut saturated = body.clone();
        for name in eta_params {
            let Ty::Arrow(param_ty, result_ty, _) = &saturated.ty else { return None };
            let arg = TExpr::new(TExprKind::Var(Self::eta_var_name(name)), (**param_ty).clone());
            let result_ty = (**result_ty).clone();
            saturated = TExpr::new(
                TExprKind::App(Box::new(saturated), Box::new(arg)),
                result_ty,
            );
        }
        Some(saturated)
    }

    /// The two Lua functions of a performer / action-builder pair (see
    /// `splits_performer`): the performer — `body`, which runs the action
    /// when called — stored in the function's performer slot, and the
    /// action builder stored under `target`, the function's own slot. A
    /// DEFERRING builder takes the same parameters and returns a zero-argument
    /// closure that calls the performer: applying the function builds the
    /// action, running the action performs it, and every run performs
    /// again. The arguments are captured as given — the call sites of a
    /// builder pass every value argument lazily (`call_reaches_builder`),
    /// so building the action forces nothing — and the builder discharges
    /// the performer's site-forced positions itself, when the action runs:
    /// the performer binds those bare (see `ParamConv::SiteForced`), and
    /// the builder is a delivery like any other call site. The performer
    /// slot was allocated by `module_stmts` from the same predicate; a
    /// missing slot means the prediction and this emission disagree.
    ///
    /// `evaluating` is the body of a builder that evaluates (see
    /// `evaluating_builder_block`); `None` for a deferring one, whose
    /// builder is the closure described above.
    fn performer_pair_stmts(
        &mut self,
        func: &TFunction,
        target: FnTarget,
        params: Vec<String>,
        body: Block,
        evaluating: Option<Block>,
    ) -> Vec<Stmt> {
        let Some(&slot) = self.performer_slots.get(&func.name) else {
            if self.internal_error.is_none() {
                self.internal_error = Some(format!(
                    "internal: splits_performer out of sync with function_stmts \
                     for '{}' (no performer slot was allocated); please report this",
                    func.name
                ));
            }
            return Vec::new();
        };
        let conv_row = self.param_conv.get(&func.name).cloned();
        let n_dicts = func.dict_params.len();
        let call_args: Vec<Expr> = params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let site_forced = i >= n_dicts
                    && conv_row.as_ref().is_some_and(|r| matches!(
                        r.get(i - n_dicts), Some(super::analysis::ParamConv::SiteForced)));
                if site_forced { Expr::force(Expr::name(p.clone())) } else { Expr::name(p.clone()) }
            })
            .collect();
        let performer = Self::performer_ref_of_slot(slot);
        let action = Expr::Func(
            vec![],
            FuncBody::Inline(vec![Stmt::Return(Expr::call(Expr::name(performer), call_args))]),
        );
        vec![
            Stmt::Function {
                target: FnTarget::Slot(u32::try_from(slot).expect("fn_table slot fits u32")),
                params: params.clone(),
                body,
            },
            Stmt::Raw(String::new()),
            Stmt::Function {
                target,
                params,
                body: evaluating.unwrap_or_else(|| Block(vec![Stmt::Return(action)])),
            },
            Stmt::Raw(String::new()),
        ]
    }

    /// The body of an EVALUATING action builder: the builder of a
    /// performer / action-builder pair whose clause has something to
    /// evaluate before its first effect (the function is not in
    /// `deferring_actions`).
    ///
    /// Applying a Haskell function that returns `IO a` evaluates its body
    /// to the action it denotes: `act n = case n of 0 -> p; _ -> q` applied
    /// to an argument scrutinizes it and yields `p` or `q`, and `seq (act
    /// undefined) ()` raises. The performer cannot serve as that value —
    /// calling it performs — and a closure around the performer defers
    /// the scrutiny into the performance (Q125: `seq` evaluated nothing).
    /// So the builder is the clause emitted a second time as a function
    /// that RETURNS its action: the selection runs here (`bind_chain_block`
    /// in value mode — an `if`/`case`/`let` is evaluated, a call is made in
    /// value position), and each bind chain it reaches is the action
    /// closure handed back, performed as often as the caller runs it while
    /// the selection ran once.
    ///
    /// Its parameters follow what EVALUATING forces: a position the
    /// evaluation row proves forced is forced at entry, an always-cheap
    /// one is read bare (the claim covers every delivery, the builder's
    /// own included — a deferring builder hands the same arguments to the
    /// performer raw), and every other is a lazy thunk-or-value, forced
    /// where the selection or a chain reads it. Callers pass a builder's
    /// arguments lazily (`call_reaches_builder`).
    fn evaluating_builder_block(
        &mut self,
        func: &TFunction,
        clause: &TClause,
        all_params: &[String],
        dict_param_names: &[String],
    ) -> Block {
        let scope = ScopeSnapshot::capture(self);
        self.local_count = 0;
        self.var_slots.clear();
        self.var_slots_next = 0;
        self.var_table_emitted = false;
        self.spill_table = "_v".to_string();
        self.spill_depth = 0;
        self.cur_result_demand = self.demand_info.rows.result_demand(&func.name);
        self.concrete_vars.insert(sanitize_name(&func.name));
        self.bind_params(all_params);
        for dp in dict_param_names {
            self.concrete_vars.insert(dp.clone());
        }
        let cheap_row = self.params_always_cheap.get(&func.name).cloned();
        let eval_row = self.demand_info.eval_params.get(&func.name).cloned();
        let mut body = Vec::new();
        for (i, pat) in clause.patterns.iter().enumerate() {
            let TPattern::Var(v, _) = pat else { continue };
            let sname = sanitize_name(v);
            let (pre, decl) = self.declare_local_parts(&sname);
            if let Some(s) = pre {
                body.push(s);
            }
            let arg = Expr::name(format!("_arg{}", i));
            if cheap_row.as_ref().is_some_and(|r| r.get(i).copied().unwrap_or(false)) {
                body.push(decl.stmt(arg));
                self.concrete_vars.insert(sname);
            } else if eval_row.as_ref().is_some_and(|r| r.get(i).copied().unwrap_or(false)) {
                body.push(decl.stmt(Expr::force(arg)));
                self.concrete_vars.insert(sname);
            } else {
                body.push(decl.stmt(arg));
            }
        }
        let demanded = self.clause_demanded(clause, false);
        body.extend(self.where_binds_stmts(clause, demanded));
        let vars = self.clause_run_force_vars(func, clause);
        self.register_run_entry_forces(clause.plain_body(), &vars);
        body.extend(self.bind_chain_block(clause.plain_body(), false).0);
        self.run_entry_forces.clear();
        scope.restore(self);
        Block(body)
    }

    /// The parameter variables of `clause` that `func`'s run row proves
    /// forced on every run and its evaluation row does not (see
    /// `register_run_entry_forces`); empty for a function without an
    /// evaluation row — one that does not return an action.
    fn clause_run_force_vars(&self, func: &TFunction, clause: &TClause) -> Vec<String> {
        let (Some(run), Some(eval)) = (
            self.demand_info.strict_params.get(&func.name),
            self.demand_info.eval_params.get(&func.name),
        ) else {
            return Vec::new();
        };
        clause
            .patterns
            .iter()
            .enumerate()
            .filter_map(|(i, pat)| match pat {
                // (A where binding of the same name shadows the
                // parameter in the clause result: not the parameter's.)
                TPattern::Var(v, _)
                    if run.get(i).copied().unwrap_or(false)
                        && !eval.get(i).copied().unwrap_or(false)
                        && !clause.where_binds.iter().any(|b| b.name == *v) =>
                {
                    Some(sanitize_name(v))
                }
                _ => None,
            })
            .collect()
    }

    /// `register_run_entry_forces` for every clause result of a function
    /// emitted through the match emitter (several clauses, guards, a
    /// destructuring clause).
    fn register_clauses_run_entry_forces(&mut self, func: &TFunction) {
        for clause in &func.clauses {
            let vars = self.clause_run_force_vars(func, clause);
            if let Some(body) = &clause.body {
                self.register_run_entry_forces(body, &vars);
            }
            for g in &clause.guards {
                self.register_run_entry_forces(&g.body, &vars);
            }
        }
    }

    /// The Lua reference of a performer slot.
    pub(super) fn performer_ref_of_slot(slot: usize) -> String {
        format!("{}[{}]", super::lua::FN_TABLE, slot)
    }

    /// The direct-perform twin of the `slot_always_whnf` agreement check:
    /// the module-level prediction (`direct_perform_fns`, seeded from
    /// `direct_perform_arity` before any body was emitted) must equal what
    /// `function_stmts` just did. A mismatch means an already-emitted tail
    /// site chose bare-vs-runner from a wrong belief about this function —
    /// on the predicted-but-not-emitted side that is a dropped runner around
    /// an unperformed action, so it fails loudly here. A name whose
    /// duplicate definitions classify differently is exempt (and never
    /// predicted direct-perform; see `direct_perform_conflicts`).
    fn check_direct_perform_prediction(&mut self, func: &TFunction, emitted: Option<usize>) {
        if self.direct_perform_conflicts.contains(&func.name) {
            return;
        }
        let predicted = self.direct_perform_fns.get(&func.name).copied();
        // A mismatch on the predicted-but-not-emitted side is a dropped
        // runner around an unperformed action in already-emitted call
        // sites: fail the compile in release builds too (F11).
        if predicted != emitted && self.internal_error.is_none() {
            self.internal_error = Some(format!(
                "internal: direct_perform_arity out of sync with \
                 function_stmts for '{}' (predicted {:?}, emitted {:?}) — \
                 already-emitted tail sites chose bare-vs-runner from the \
                 wrong belief; please report this",
                func.name, predicted, emitted
            ));
        }
    }

    /// `demanded` seeds which where-bound names are provably forced by the
    /// clause body/guards (see clause_demanded); such bindings may be
    /// assigned strictly even when they read suspended values.
    ///
    /// Takes the whole clause (not just its where_binds) because the local
    /// strictness rows installed here are scoped by scanning the clause for
    /// rebindings of the local function names (see local_fn_strict_params).
    ///
    /// Ownership: a clause's where group is emitted exactly once, by the
    /// emitter that has just bound the clause's pattern variables — the
    /// group's values and functions read them, and the forward
    /// declarations below skip a name that is already a local precisely so
    /// a where value may shadow a pattern variable or parameter in place
    /// (see where_value_stmt). The callers are the module-level value arms
    /// of function_stmts (no patterns), its all-simple single-clause arm
    /// (the parameters ARE the pattern variables, bound by that arm) and
    /// clause_intro_stmts (pattern.rs) for every destructuring or
    /// multi-clause clause, after the clause's pattern bindings. No arm
    /// that goes on to pattern_match_block emits the group itself.
    pub(super) fn where_binds_stmts(&mut self, clause: &TClause, demanded: crate::demand::DemandMap) -> Vec<Stmt> {
        let binds: &[TLocalDef] = &clause.where_binds;
        let mut stmts = Vec::new();
        // Forward-declare ALL where-bound names — values as well as functions —
        // before emitting any definition. A where/let group is mutually
        // recursive in Haskell, and a value may reference itself (e.g. a
        // self-referential lazy list `fib = ... fib ...`). Lua locals are not
        // in scope within their own initializer, so `local x = ...x...` binds
        // the inner `x` to an outer/global, not the new local. Declaring every
        // name first, then assigning, makes self- and mutual references resolve
        // to the locals.
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for b in binds {
            let sname = sanitize_name(&b.name);
            if !self.local_vars.contains(&sname) && seen.insert(sname.clone()) {
                stmts.extend(self.declare_local_fwd_stmts(&sname));
            }
        }
        let strict_rows = crate::demand::local_fn_strict_params(
            clause, &self.demand_info.strict_params, &|n| self.is_local_shadowed(n));
        let demand_rows = self.clause_local_rows(clause);
        self.register_local_fn_groups(binds, strict_rows, demand_rows);

        // Close the demand seed over sibling RHSes: if the body demands z and
        // z's RHS demands y, y is demanded too (see demanded_bindings).
        let demanded = self.demanded_bindings(binds, demanded);
        // Beyond demanded+cheap: bindings on the clause body's first-force
        // chain may be eagerized even with an EXPENSIVE RHS (see
        // exact_demanded_bindings). Guarded clauses do not anchor — the
        // first guard's condition, not the body, is what runs next, and
        // the chain walker does not model guard chains.
        let exact = if clause.guards.is_empty() {
            self.exact_demanded_bindings(binds, clause.plain_body())
        } else {
            std::collections::HashSet::new()
        };

        // Now build all bindings in source order — functions and values
        // interleaved as written. The forward declarations above ensure
        // references resolve regardless of order.
        let mut i = 0;
        while i < binds.len() {
            if binds[i].patterns.is_empty() {
                stmts.push(self.where_value_stmt(binds, i, &demanded, &exact));
                i += 1;
            } else {
                stmts.extend(self.where_func_group_assign_stmts(binds, i));
                let name = &binds[i].name;
                while i < binds.len() && binds[i].name == *name && !binds[i].patterns.is_empty() {
                    i += 1;
                }
            }
        }
        stmts
    }

    /// Open a binding group's local-FUNCTION scope: the registrations every
    /// call site emitted within the scope relies on, shared by the where
    /// emitter and the two let emitters (a let group's function bindings
    /// are the same adjacent-equation groups a where block has — one
    /// representation, one emitter). Runs after the group's names are
    /// forward-declared and before any body is emitted, so the group's own
    /// (mutually) recursive bodies, sibling value bindings and the scope's
    /// body all see the same facts:
    ///
    /// * a function-group name holds a Lua function from its group
    ///   assignment on — never a thunk — so it is marked concrete and
    ///   every call skips the __force (a same-named VALUE binding in an
    ///   inner scope re-decides its own concreteness at assignment);
    /// * every bound NAME first shadows an enclosing scope's rows of the
    ///   same name (a sibling value binding must not inherit them);
    /// * each group's emitted arity — patterns plus eta padding, the
    ///   formula where_func_group_body_stmts emits — is registered so
    ///   calls split correctly (see `local_fn_arity`), including the
    ///   calls inside the group's own recursive bodies;
    /// * `strict_rows` / `demand_rows` (demand::local_fn_strict_params and
    ///   its structured twin, computed by the caller over its own scope
    ///   shape) are installed, so every call emitted in the scope passes
    ///   strict arguments eagerly instead of allocating a thunk per call;
    /// * single-definition, simple-parameter, cheap, non-recursive groups
    ///   whose body references only their parameters and module-level
    ///   names become fused-pipeline inline candidates (the shape
    ///   find_inline_candidates admits at module level, plus the
    ///   no-environment gate: a body that reads a sibling binding or an
    ///   enclosing local would need scope tracking its consumer does not
    ///   have; the forward declarations have registered every group name
    ///   and the enclosing locals are registered too, so one membership
    ///   test in `local_vars` declines them).
    ///
    /// The caller restores the four maps at its scope exit (ScopeSnapshot
    /// or LocalRowsSnapshot), so nothing registered here outlives the
    /// group's lexical scope.
    pub(super) fn register_local_fn_groups(
        &mut self,
        binds: &[TLocalDef],
        strict_rows: crate::demand::LocalStrictRows,
        demand_rows: std::collections::HashMap<String, crate::demand::LocalRows>,
    ) {
        for b in binds {
            self.local_strict_params.remove(&b.name);
            self.local_eval_params.remove(&b.name);
            self.local_fn_arity.remove(&b.name);
            self.local_inline_fns.remove(&b.name);
        }
        let mut i = 0;
        while i < binds.len() {
            if binds[i].patterns.is_empty() {
                i += 1;
                continue;
            }
            let name = binds[i].name.clone();
            let gstart = i;
            while i < binds.len() && binds[i].name == name && !binds[i].patterns.is_empty() {
                i += 1;
            }
            self.concrete_vars.insert(sanitize_name(&name));
            self.local_fn_arity.insert(
                name.clone(),
                binds[gstart].patterns.len() + count_arrows(&binds[gstart].body.ty),
            );
            if i - gstart != 1 {
                continue;
            }
            let b = &binds[gstart];
            if !b.patterns.iter().all(|p| matches!(p, TPattern::Var(_, _)))
                || count_arrows(&b.body.ty) != 0
                || !Self::is_cheap(&b.body)
                || expr_references_name(&b.body, &name)
            {
                continue;
            }
            let params: Vec<String> = b
                .patterns
                .iter()
                .map(|p| {
                    if let TPattern::Var(n, _) = p { n.clone() } else { unreachable!() }
                })
                .collect();
            let mut fv = std::collections::HashSet::new();
            Self::collect_var_refs(&b.body, &mut fv);
            if fv.iter().any(|v| {
                !params.contains(v) && self.local_vars.contains(&sanitize_name(v))
            }) {
                continue;
            }
            self.local_inline_fns.insert(name, (params, b.body.clone()));
        }
        self.local_strict_params.extend(strict_rows.run);
        self.local_eval_params.extend(strict_rows.eval);
        self.local_demand_rows = demand_rows;
    }

    pub(super) fn where_value_stmt(
        &mut self,
        binds: &[TLocalDef],
        i: usize,
        demanded: &std::collections::HashSet<String>,
        exact: &std::collections::HashSet<String>,
    ) -> Stmt {
        let bind = &binds[i];
        let sname = sanitize_name(&bind.name);
        // The name was forward-declared in where_binds_stmts; assign to it
        // (rather than re-declaring) so the binding's own body can refer to
        // itself and to its mutually-recursive siblings. A cheap value may only
        // be assigned strictly when it does not read a still-nil sibling (a
        // forward or self reference); otherwise it must be thunked so the read
        // happens after every assignment in the group has run.
        let lref = self.lua_ref(&sname);
        // A where-binding's RHS is not the function's result — a first-class
        // action closure inside it must not inherit the deep result demand.
        let saved_rd =
            std::mem::replace(&mut self.cur_result_demand, crate::demand::Demand::Head);
        let stmt = if Self::is_nullary_action_type(&bind.body.ty) {
            // First-class action binding — the action VALUE its
            // right-hand side evaluates to (see action_binding_ast, shared
            // with the do-block and let emitters). The value is what a
            // suspension memoizes, never a performed result: `t = putStrLn
            // "hi"` holds the action, and `t >> t` prints twice.
            let (action, whnf) = self.action_binding_ast(&bind.body, strict_binding_safe(binds, i));
            if whnf {
                self.concrete_vars.insert(sname);
            } else {
                // Suspended: see the thunk arm below for why the claim a
                // same-named outer binding left is withdrawn here.
                self.concrete_vars.remove(&sname);
            }
            Stmt::Assign(lref, action)
        } else if self.strict_binding_ok(bind, demanded) && strict_binding_safe(binds, i) {
            let rhs = self.expr_ast(&bind.body);
            self.concrete_vars.insert(sname);
            Stmt::Assign(lref, rhs)
        } else if exact.contains(&bind.name) && strict_binding_safe(binds, i) {
            // Exact-first-force eagerization: forced, so the binding holds
            // a WHNF value from here on (the force is the one the clause
            // body was proven to perform first anyway).
            let rhs = self.forced_ast(&bind.body);
            self.concrete_vars.insert(sname);
            Stmt::Assign(lref, rhs)
        } else {
            // Thunked: the name must not be considered concrete, even if a
            // same-named outer binding was (this assignment shadows it).
            // Withdrawn HERE, not by a declaration reset: where_binds_stmts
            // does not re-declare a name that is already a local (a
            // parameter or pattern variable the where-binding shadows is
            // assigned in place), so this is the binding's only chance to
            // state its claim — the one remove the bind_local_name rule
            // leaves standing.
            self.concrete_vars.remove(&sname);
            if let Some(v) = bare_var_alias(binds, i) {
                // Bare-variable RHS: share the existing thunk-or-value
                // (see bare_var_alias).
                let rhs = self.lazy_ref_ast(v);
                Stmt::Assign(lref, rhs)
            } else {
                let rhs = self.expr_ast(&bind.body);
                Stmt::Assign(lref, Expr::thunk(rhs))
            }
        };
        self.cur_result_demand = saved_rd;
        stmt
    }

    pub(super) fn where_func_group_assign_stmts(&mut self, binds: &[TLocalDef], start: usize) -> Vec<Stmt> {
        // Build as assignment (every group name was forward-declared by
        // where_binds_stmts — the streaming emitter's not-pre-declared
        // emission path is gone).
        // A local function's result is not the enclosing function's result:
        // its body must not inherit the outer deep result demand.
        let saved_result_demand =
            std::mem::replace(&mut self.cur_result_demand, crate::demand::Demand::Head);
        let stmts = self.where_func_group_body_stmts(binds, start);
        self.cur_result_demand = saved_result_demand;
        stmts
    }

    pub(super) fn where_func_group_body_stmts(&mut self, binds: &[TLocalDef], start: usize) -> Vec<Stmt> {
        let name = &binds[start].name;
        let mut clauses = Vec::new();
        let num_params = binds[start].patterns.len();
        let mut i = start;
        while i < binds.len() && binds[i].name == *name && !binds[i].patterns.is_empty() {
            clauses.push(TClause {
                span: None,
                patterns: binds[i].patterns.clone(),
                guards: vec![],
                body: Some(binds[i].body.clone()),
                where_binds: vec![],
            });
            i += 1;
        }

        // Local functions obey the same N-ary convention as top-level ones
        // (`count_arrows`): every call site — the partial-application
        // closure and the saturated flat call alike — passes outstanding
        // arguments IN THE SAME call, so a local whose body returns a
        // function must be padded to its full arrow count and its results
        // applied to the padding. Unpadded, Lua discarded the extra
        // arguments (G9: a where-local `go True h = h` called `go b h 1 2`
        // returned `h` unapplied).
        let eta_count = clauses.first()
            .and_then(|c| c.body.as_ref())
            .map(|b| count_arrows(&b.ty))
            .unwrap_or(0);
        let mut params: Vec<String> = (0..num_params)
            .map(|j| format!("_warg{}", j))
            .collect();
        let eta_params: Vec<String> = (0..eta_count)
            .map(|j| format!("_eta{}", j))
            .collect();
        params.extend(eta_params.iter().cloned());
        let sname = sanitize_name(name);
        let mut stmts = Vec::new();
        // Name was forward-declared; use assignment form. The lvalue is the
        // bare local or its `_v[N]` spill slot, whichever `lua_ref` resolves.
        let target = FnTarget::Assigned(self.lua_ref(&sname));
        let mut body = Vec::new();
        // The `_wargN = __force(_wargN)` entry rebinds below leave the param
        // provably WHNF: mark it concrete so the clause conditions built by
        // match_scrutinee do not re-force it. `_warg` names are shared by
        // every where-group, so the marks — and the parameter locals the
        // body registers — must not outlive this one, and a group nested in
        // an enclosing group's clause body must not inherit the enclosing
        // group's marks either: its parameters are bound afresh below.
        let scope = VarsSnapshot::capture(self);
        // This group's match fall-off names the function (see
        // `local_fn_fall_off`); saved and restored because the group's
        // matrix may itself sit inside an enclosing clause matrix.
        let saved_fall_off =
            std::mem::replace(&mut self.local_fn_fall_off, Some(name.clone()));
        // The where-group function is its own Lua function scope: its
        // locals must spill into its OWN per-invocation table, never the
        // enclosing function's (a recursive call would clobber its
        // caller's slots — see FnSpillScope).
        let spill = FnSpillScope::enter(self);
        self.bind_params(&params);

        if clauses.len() == 1 {
            let clause = &clauses[0];
            let all_simple = clause.patterns.iter().all(|p|
                matches!(p, TPattern::Var(_, _) | TPattern::Wildcard));

            if all_simple {
                // Registered like every other binder (declare_local_parts),
                // so a parameter that shadows a top-level function resolves
                // to the parameter in the body — an unregistered `local v`
                // left `Var v` on the global path, which for a name the
                // module also defines at top level emitted that function's
                // slot instead of the parameter.
                for (j, pat) in clause.patterns.iter().enumerate() {
                    if let TPattern::Var(v, _) = pat {
                        let sname = sanitize_name(v);
                        let (pre, decl) = self.declare_local_parts(&sname);
                        if let Some(s) = pre { body.push(s); }
                        body.push(decl.stmt(Expr::name(format!("_warg{}", j))));
                    }
                }
                if eta_params.is_empty() {
                    body.push(Stmt::Return(self.expr_ast(clause.plain_body())));
                } else {
                    // Consume the padding (see eta_call_ast / G9).
                    let call = self.eta_call_ast(clause.plain_body(), &eta_params);
                    body.push(Stmt::Return(call));
                }
            } else {
                for (j, pat) in clause.patterns.iter().enumerate() {
                    if pat.forces_scrutinee() {
                        body.push(Stmt::Assign(
                            format!("_warg{}", j),
                            Expr::force(Expr::name(format!("_warg{}", j))),
                        ));
                        self.concrete_vars.insert(format!("_warg{}", j));
                    }
                }
                // This group's own padding; the enclosing clause's (this
                // emitter runs from its clause_intro_stmts) is an input of
                // that clause's result emission alone and cannot reach here.
                body.extend(self.pattern_match_block(&params, &clauses, &eta_params).0);
            }
        } else {
            // Same entry-force rule as the top-level multi-clause emitter
            // (the one predicate, first_clause_forces_on_every_path): force
            // a parameter at entry only when the FIRST clause forces it on
            // every call — its pattern scrutinizes it and no column to its
            // left can fail — or the local's demand row proves every path
            // strict; a parameter scrutinized only by LATER clauses, or by
            // the first clause right of a column that can fail, stays lazy
            // and is forced inside the clause conditions — a single
            // chain-split rebind when sound (later_clause_force_col), else
            // per use via match_scrutinee. That is GHC's top-to-bottom,
            // left-to-right laziness — a where-local `go [] _ = []` must
            // return [] without forcing its second argument, and `go (x : _)
            // (y : _) = …; go _ _ = 0` must return 0 for `go [] ⊥`. (Forcing
            // on ANY clause's scrutiny, as this once did, raised on `go []
            // (error …)`; forcing on the first clause's scrutiny alone
            // raised on `go [] (error …)` with a cons pattern in column 0.)
            // The EVALUATION row for a local that returns an action: this
            // Lua function builds the action (the match runs here, the
            // chain it selects runs when the action is performed), so an
            // entry force may only be one evaluating the call performs.
            let strict_row = self.local_eval_params.get(name)
                .or_else(|| self.local_strict_params.get(name))
                .cloned();
            for j in 0..num_params {
                let first_forces = self.first_clause_forces_on_every_path(&clauses, j);
                let is_strict = strict_row.as_ref()
                    .is_some_and(|v| v.get(j).copied().unwrap_or(false));
                if first_forces || is_strict {
                    body.push(Stmt::Assign(
                        format!("_warg{}", j),
                        Expr::force(Expr::name(format!("_warg{}", j))),
                    ));
                    self.concrete_vars.insert(format!("_warg{}", j));
                }
            }
            // This group's own padding (see the single-clause arm above).
            body.extend(self.pattern_match_block(&params, &clauses, &eta_params).0);
        }
        self.local_fn_fall_off = saved_fall_off;
        spill.exit(self);
        scope.restore(self);

        stmts.push(Stmt::Function { target, params, body: Block(body) });
        stmts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F11: an emitter-agreement violation must fail the compile in every
    /// build profile — it records `internal_error` (surfaced as an error by
    /// `generate`), not just a debug assertion.
    #[test]
    fn direct_perform_disagreement_records_internal_error() {
        let mut cg = CodeGen::new();
        let func = TFunction {
            name: "act".into(),
            ty: crate::types::Ty::Unit,
            clauses: vec![],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        };
        // Predicted direct-perform at arity 1, but emission decided otherwise.
        cg.direct_perform_fns.insert("act".into(), 1);
        cg.check_direct_perform_prediction(&func, None);
        let msg = cg.internal_error.expect("disagreement must be recorded");
        assert!(msg.contains("direct_perform_arity"), "{msg}");
        assert!(msg.contains("'act'"), "{msg}");

        // A name whose duplicate definitions classify differently is exempt.
        let mut cg = CodeGen::new();
        cg.direct_perform_fns.insert("act".into(), 1);
        cg.direct_perform_conflicts.insert("act".into());
        cg.check_direct_perform_prediction(&func, None);
        assert!(cg.internal_error.is_none(), "conflicted names are exempt");
    }
}

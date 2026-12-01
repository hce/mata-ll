//! Pattern-match compilation: clause conditions, field bindings, guards.
//!
//! `pattern_match_block` compiles guard-free clauses into one `Stmt::If`
//! chain (with the non-exhaustive error as its `else` arm, keeping every
//! clause return in statement-tree tail position); any guard-bearing match
//! is dispatched to `pattern_match_guarded_block_tails`, which emits each clause
//! as an independent block (`Stmt::If` for a refutable pattern, `Stmt::Do`
//! for an irrefutable one) so a clause whose pattern matches but whose
//! guards all fail simply falls through to the next clause — Haskell
//! semantics an if/elseif chain cannot express. Because the dispatch is
//! total, the chain builder handles ONLY guard-free clauses (the old string
//! emitter carried unreachable guard branches here).
//!
//! Conditions, scrutinee paths and binding values are built as `lua::Expr`
//! trees (`collect_pattern_conditions`, `field_path*`, `match_scrutinee`);
//! the clause condition is their `and_chain`. Forcing discipline: a
//! sub-pattern is forced only when it inspects its value (tag match,
//! literal, deeper destructuring); Var/Wildcard bindings stay lazy, and a
//! pattern that forces its scrutinee forces it INSIDE the clause condition,
//! at the pattern's left-to-right position (`Cond`), so a matching earlier
//! clause never forces it and a failing column to the left short-circuits
//! it — whether or not the pattern tests or binds anything: a tuple, a
//! single-constructor record or a LuaDict record that tests nothing
//! beneath it contributes the force itself as an always-true conjunct
//! (`Cond::Force`, see `push_force_cond`); one with a test beneath it is
//! forced by that test, which reads a path rooted at it, and one whose
//! force would be the clause's last conjunct is forced by its own
//! binding statement, which runs next (`clause_condition`). The condition
//! chain alone therefore reproduces GHC's match order, and the bindings
//! stay lazy field paths.

use crate::tir::*;
use super::CodeGen;
use super::function::ScopeSnapshot;
use super::lua::{Block, Expr, Stmt};
use super::names::{lua_field_index, lua_int_literal, lua_number_literal, lua_quoted_string, sanitize_name, wrap_decimal_to_i64};

/// One conjunct of a clause condition, in the pattern's left-to-right
/// walk order. A `Test` is a comparison the pattern contributes (a tag,
/// a literal, `~= nil` for a `Just`/cons cell); it reads a path rooted at
/// the forced scrutinee, so evaluating it forces. A `Force` is the forced
/// scrutinee expression itself (`__force(path)`), contributed by a pattern
/// that forces its scrutinee but tests nothing at all — a tuple, a
/// single-constructor record or a LuaDict record whose sub-patterns
/// cannot fail (`push_force_cond`). Its value is the table the pattern
/// destructures (a tuple, a positional record and a LuaDict record are
/// all Lua tables — never nil or false), so as a conjunct it is always
/// true: the cheapest shape that forces, since the chain's own `and` is
/// the only test it adds (a `~= nil` would compare a value that is never
/// nil, and a `(… or true)` would group for nothing). Keeping the two
/// apart lets a clause whose conjuncts are forces alone stay structurally
/// irrefutable, and lets a trailing force be left to the binding that
/// performs it anyway (`clause_condition`).
pub(super) enum Cond {
    Test(Expr),
    Force {
        expr: Expr,
        /// The pattern binds a variable: a binding statement whose path
        /// is rooted at this scrutinee (`local a = __force(p)[1]`) runs
        /// right after the condition and forces it first thing.
        binds: bool,
        /// The forced value is a table whatever it is (a tuple, a record):
        /// as a conjunct the expression itself is true. A bang pattern
        /// forces a value of ANY type — `False`, `Nothing` and `[]` are
        /// Lua's two false values — so its conjunct is `(expr or true)`.
        truthy: bool,
    },
}

impl Cond {
    /// The conjunct of an `and` chain: true exactly when the pattern's
    /// test holds; a force is always true (see `Cond::Force::truthy`).
    fn into_conjunct(self) -> Expr {
        match self {
            Cond::Test(e) | Cond::Force { expr: e, truthy: true, .. } => e,
            Cond::Force { expr, truthy: false, .. } => {
                Expr::paren(Expr::binop("or", expr, Expr::lit("true")))
            }
        }
    }

    /// A force as a statement of its own (`__force(path)`), for a clause
    /// that tests nothing.
    fn into_force_stmt(self) -> Stmt {
        match self {
            Cond::Test(e) | Cond::Force { expr: e, .. } => Stmt::Expr(e),
        }
    }
}

/// A clause's condition, folded from its `Cond` list (`clause_condition`).
pub(super) enum ClauseCond {
    /// The clause cannot fail: it tests nothing, so it is the chain's
    /// irrefutable arm (its `else`, or the whole match), and its forces —
    /// if any — run as statements, in pattern order, before the bindings.
    Always(Vec<Stmt>),
    /// The clause tests something: the `and` chain of its conjuncts, tests
    /// and forces interleaved in pattern order, so a failing test to the
    /// left short-circuits every force to its right.
    Chain(Expr),
}

impl CodeGen {
    /// Fold a clause's conjuncts: forces alone make an irrefutable clause
    /// whose forces run as statements (`__force(path)` is statement
    /// syntax, the shape `seq` emits); any test makes an `and` chain.
    ///
    /// A TRAILING force whose pattern binds a variable is dropped first:
    /// nothing is tested or forced after it, the clause's binding
    /// statements run next, and the first binding rooted at that
    /// scrutinee (`local a = __force(p)[1]`) forces it before anything
    /// else is observable — the walk collects bindings in the same
    /// left-to-right order as conjuncts, so several trailing forces are
    /// performed by their bindings in the order they stood. Keeping the
    /// conjunct would force the same path twice; dropping a NON-trailing
    /// one would let the test or force after it run first. A pattern that
    /// binds nothing (`(_, _)`, `(_, (_, _))`, `P _ _`) keeps its force:
    /// the conjunct is the only thing that performs it.
    pub(super) fn clause_condition(mut conds: Vec<Cond>) -> ClauseCond {
        while matches!(conds.last(), Some(Cond::Force { binds: true, .. })) {
            conds.pop();
        }
        if conds.iter().all(|c| matches!(c, Cond::Force { .. })) {
            ClauseCond::Always(conds.into_iter().map(Cond::into_force_stmt).collect())
        } else {
            ClauseCond::Chain(Expr::and_chain(conds.into_iter().map(Cond::into_conjunct).collect()))
        }
    }

    /// The forcing conjunct of a no-test forcing pattern — a tuple, a
    /// single-constructor record or a LuaDict record — pushed at the
    /// pattern's position, before its sub-patterns are walked. Contributed
    /// exactly when both hold:
    ///
    ///   - the pattern tests nothing anywhere beneath it
    ///     (`pattern_cannot_fail`). A pattern that CAN fail has a test
    ///     beneath it, and every conjunct a sub-pattern contributes reads
    ///     a path rooted at this scrutinee (`field_path*`), so the first
    ///     of them — the next conjunct in the chain, nothing stands between
    ///     — forces this scrutinee at this very position: a second force
    ///     here would change nothing GHC can observe and cost a call.
    ///     `(x : _, _)`, `(0, _)` and `(Just a, b)` therefore stay exactly
    ///     as they were; `(_, _)`, `(a, b)`, `(_, (_, _))` and `P _ _`
    ///     gain the conjunct (a trailing one of a binding pattern such as
    ///     `(a, b)` is then left to its binding — `clause_condition`).
    ///   - the scrutinee expression IS the force (`__force(path)`, built
    ///     by `match_scrutinee` or `field_path*` because the pattern
    ///     forces). A bare name here is a scrutinee already in WHNF — an
    ///     entry-forced or site-forced parameter, a where-local `_wargN`,
    ///     a chain-split rebind, a forced `case` scrutinee `_s`/`_cg` —
    ///     and must not be forced a second time.
    fn push_force_cond(&self, scrutinee: &Expr, pattern: &TPattern, conditions: &mut Vec<Cond>) {
        if !self.pattern_cannot_fail(pattern) {
            return;
        }
        if let Expr::Call(f, args) = scrutinee
            && matches!(f.as_ref(), Expr::Name(n) if n == "__force")
            && args.len() == 1
        {
            let mut binds = false;
            pattern.for_each_var(&mut |_| binds = true);
            conditions.push(Cond::Force { expr: scrutinee.clone(), binds, truthy: true });
        }
    }

    /// The forcing conjunct of a bang pattern `!p` whose inner pattern
    /// does not force of its own accord (`!x`, `!_`, `!y@z`): the bang is
    /// then the only thing that evaluates the value, at the pattern's
    /// position in the chain like every other force. `scrutinee` carries
    /// the evaluation — the caller built it for a pattern that forces
    /// (`match_scrutinee`, `field_path*`, the cons tail's forcing reader)
    /// — unless it is a bare name, which is a value already in WHNF (an
    /// entry-forced or site-forced parameter, a forced `case` scrutinee)
    /// and needs nothing. `!x` binds `x` to the same forcing expression,
    /// so a trailing conjunct is left to that binding (`clause_condition`);
    /// `!_` binds nothing and keeps it. When the inner pattern forces
    /// (`!(a, b)`, `!(Just y)`), the bang adds nothing and the inner
    /// pattern's own conjuncts stand.
    fn push_bang_cond(scrutinee: &Expr, inner: &TPattern, conditions: &mut Vec<Cond>) {
        if inner.forces_scrutinee() || matches!(scrutinee, Expr::Name(_)) {
            return;
        }
        let mut binds = false;
        inner.for_each_var(&mut |_| binds = true);
        conditions.push(Cond::Force { expr: scrutinee.clone(), binds, truthy: false });
    }

    /// The match fall-off statement of the function being emitted: GHC's
    /// failure of a function no equation of which accepts its arguments
    /// (`ast::function_failure`), raised without a position so that
    /// `try`/`catch` receive exactly that text. Inside a local function
    /// group it is the Haskell `error` (`error_`, as it always was there);
    /// for a top-level function it is Lua's own `error` at level 0 — the
    /// same raise for a text that needs no forcing, and one that keeps the
    /// runtime's `error_` (and what that pulls in) out of a program that
    /// does not use it.
    fn non_exhaustive_stmt(&self) -> Stmt {
        let text = |name: &str| Expr::lit(lua_quoted_string(crate::ast::function_failure(name).as_bytes()));
        match (&self.local_fn_fall_off, &self.fn_fall_off) {
            (Some(name), _) => Stmt::Expr(Expr::call_named("error_", vec![text(name)])),
            (None, Some(name)) => Stmt::Expr(Expr::call_named("error", vec![text(name), Expr::lit("0")])),
            // Outside every function (no emitter puts a match there).
            (None, None) => Stmt::Expr(Expr::call_named(
                "error",
                vec![Expr::lit(lua_quoted_string(b"Non-exhaustive patterns"))],
            )),
        }
    }

    /// A clause's bindings (`local x = <path>`) plus its where bindings.
    /// The enclosing function's eta padding is not an input here: it
    /// belongs to the clause RESULT alone (`match_tail_stmts`), so a where
    /// value whose RHS is a `case` emits an ordinary match.
    fn clause_intro_stmts(&mut self, clause: &TClause, bindings: &[(String, Expr)]) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        for (var, val) in bindings {
            let (pre, decl) = self.declare_local_parts(var);
            if let Some(s) = pre {
                stmts.push(s);
            }
            stmts.push(decl.stmt(val.clone()));
            // Propagate concreteness: if binding source is a concrete
            // variable, so is the target.
            if let Expr::Name(n) = val
                && self.concrete_vars.contains(n) {
                    self.concrete_vars.insert(var.clone());
                }
        }
        // A clause reached through the match emitter yields its result
        // as a VALUE — the action a multi-clause or destructuring
        // function builds, never one performed here.
        let demanded = self.clause_demanded(clause, false);
        stmts.extend(self.where_binds_stmts(clause, demanded));
        stmts
    }

    /// A guard condition, built through a fresh sub-generator so the
    /// emission's scope bookkeeping (locals, concreteness) stays out of the
    /// enclosing generator's state.
    fn guard_cond_ast(&mut self, cond: &TExpr) -> Expr {
        let mut sub = self.new_sub();
        let e = sub.expr_ast(cond);
        self.absorb_sub_error(&mut sub);
        e
    }

    /// The statements that produce a clause/guard RESULT.
    ///
    /// `tails: None` is the classic emission — one `return` through
    /// `tail_ast` in value position (no action performing; a do-block body
    /// becomes a first-class action closure the caller's runner performs —
    /// the two-level shape multi-clause IO functions keep). With a
    /// non-empty `eta` — the enclosing function's padding parameters — the
    /// result is applied to the padding instead (`eta_call_ast`, the
    /// consuming half of the N-ary convention, G9). The padding is an
    /// input of THIS emission and of nothing else emitted inside the
    /// clause: the where group never sees it, and a nested match in the
    /// body (a `case` expression) is emitted with no padding of its own,
    /// so the body walk cannot re-apply it.
    ///
    /// `Some(inside_action)` builds the result through `bind_chain_block`
    /// instead: used by the flattened `case` terminal (the Case arm in
    /// bind_chain_block), where each branch takes its own tail decision — a
    /// terminal `pure e` goes through `pure_action_ast` (the box
    /// convention), a nested do/if/case flattens further, and a saturated
    /// self call may return bare (see action_run_ast). That terminal is a
    /// nested match, never a padded clause result, so it carries no
    /// padding.
    fn match_tail_stmts(&mut self, body: &TExpr, tails: Option<bool>, eta: &[String]) -> Vec<Stmt> {
        match tails {
            Some(inside_action) => self.bind_chain_block(body, inside_action).0,
            None if !eta.is_empty() => {
                vec![Stmt::Return(self.eta_call_ast(body, eta))]
            }
            None => vec![Stmt::Return(self.tail_ast(body, false))],
        }
    }

    /// The clause matrix of a function (or a `case` expression, which
    /// passes an empty `eta`): `eta` is the enclosing function's padding
    /// parameters, applied to every clause/guard RESULT and to nothing
    /// else — see `match_tail_stmts`.
    pub(super) fn pattern_match_block(
        &mut self,
        params: &[String],
        clauses: &[TClause],
        eta: &[String],
    ) -> Block {
        self.pattern_match_block_tails(params, clauses, None, eta)
    }

    /// `tails` selects how clause/guard results are built and `eta` is the
    /// padding they are applied to — see `match_tail_stmts`.
    pub(super) fn pattern_match_block_tails(
        &mut self,
        params: &[String],
        clauses: &[TClause],
        tails: Option<bool>,
        eta: &[String],
    ) -> Block {
        // Clauses with guards need fallthrough semantics (a clause whose pattern
        // matches but whose guards all fail must drop to the next clause). The
        // if/elseif chain below cannot express that across a pattern boundary, so
        // route any guard-bearing match through the independent-block builder.
        // The dispatch is total, so the chain below handles only guard-free
        // clauses.
        if clauses.iter().any(|c| !c.guards.is_empty()) {
            return self.pattern_match_guarded_block_tails(params, clauses, tails, eta);
        }
        self.match_chain_block(params, clauses, 0, tails, eta)
    }

    /// The if/elseif chain over `clauses[start..]` (`start` is nonzero only
    /// in the force-once recursion below). When a split point proves a
    /// so-far-untouched parameter is forced on every continuation
    /// (`later_clause_force_col`), the remaining clauses move into the
    /// chain's `else` behind a single `p = __force(p)` rebind and the param
    /// is marked concrete, so their conditions read the bare name instead
    /// of re-forcing per use (a deep cons pattern paid one `__force` per
    /// spine step per attempt).
    fn match_chain_block(
        &mut self,
        params: &[String],
        clauses: &[TClause],
        start: usize,
        tails: Option<bool>,
        eta: &[String],
    ) -> Block {
        // When the clauses cover every constructor of the scrutinized type,
        // the last clause's condition is implied by every earlier one failing:
        // emit it as `else` and skip the non-exhaustive error. Only this
        // TIR-facing layer can prove coverage — it has the constructor totals.
        let exhaustive = self.clauses_cover_all_constructors(&clauses[start..]);
        let mut chain: Option<(Expr, Block)> = None;
        let mut elseifs: Vec<(Expr, Block)> = Vec::new();
        let mut else_b: Option<Block> = None;
        let mut direct: Option<Vec<Stmt>> = None;
        let mut fell_through = true;
        for (i, clause) in clauses.iter().enumerate().skip(start) {
            if chain.is_some()
                && let Some(k) = self.later_clause_force_col(params, clauses, i)
            {
                let pname = params[k].clone();
                let mut bs = vec![Stmt::Assign(
                    pname.clone(),
                    Expr::force(Expr::name(pname.clone())),
                )];
                self.concrete_vars.insert(pname);
                bs.extend(self.match_chain_block(params, clauses, i, tails, eta).0);
                else_b = Some(Block(bs));
                // The nested chain carries its own non-exhaustive fall-off.
                fell_through = false;
                break;
            }
            // Each clause is an independent Lua branch (if/elseif … then … end),
            // so its locals must not leak into sibling clauses. Without this,
            // a name bound in one clause stays in `local_vars` and a later
            // clause's `let`/where binding of the same name is emitted without
            // `local` — assigning to a shared global instead, which corrupts
            // when captured by a thunk across calls (e.g. nested FOR loops).
            let scope = ScopeSnapshot::capture(self);

            let mut conditions = Vec::new();
            let mut bindings = Vec::new();
            for (pi, pat) in clause.patterns.iter().enumerate() {
                let scrut = self.match_scrutinee(&params[pi], pat);
                self.collect_pattern_conditions(&scrut, pat, &mut conditions, &mut bindings);
            }

            let cond = match Self::clause_condition(conditions) {
                ClauseCond::Always(forces) => {
                    // Irrefutable clause (its forces, if any, run first):
                    // for the first clause its body IS the whole match;
                    // after refutable clauses it becomes the chain's `else`
                    // and later clauses are unreachable. Mirroring the
                    // string emitter, the clause scope is NOT restored on
                    // this early exit (the enclosing function restores its
                    // own scope).
                    let mut bs = forces;
                    bs.extend(self.clause_intro_stmts(clause, &bindings));
                    bs.extend(self.match_tail_stmts(clause.plain_body(), tails, eta));
                    if i > start {
                        else_b = Some(Block(bs));
                    } else {
                        direct = Some(bs);
                    }
                    fell_through = false;
                    break;
                }
                ClauseCond::Chain(cond) => cond,
            };
            let mut bs = self.clause_intro_stmts(clause, &bindings);
            bs.extend(self.match_tail_stmts(clause.plain_body(), tails, eta));
            if chain.is_none() {
                chain = Some((cond, Block(bs)));
            } else if exhaustive && i == clauses.len() - 1 {
                // Last clause of a constructor-exhaustive match: its
                // condition always holds when reached (the bindings embed
                // their own scrutinee forces, and every earlier clause
                // already forced the same scrutinee).
                else_b = Some(Block(bs));
                fell_through = false;
            } else {
                elseifs.push((cond, Block(bs)));
            }

            // Restore the scope captured at the start of this clause so its
            // locals do not leak into the next clause.
            scope.restore(self);
        }
        let mut stmts = Vec::new();
        match chain {
            Some((cond, then_b)) => {
                // The non-exhaustive fall-off is the chain's `else` arm, not
                // a statement after the `if`: with it inside, every clause
                // `return` sits in statement-tree tail position, so the loop
                // passes (tailloop, ioloop) can rewrite chains that keep
                // their fall-off — a trailing statement kept huffman's go
                // and basic's fn200 on bare TCO instead of a loop.
                let else_b = if fell_through {
                    debug_assert!(else_b.is_none(), "fall-off with an else arm");
                    Some(Block(vec![self.non_exhaustive_stmt()]))
                } else {
                    else_b
                };
                stmts.push(Stmt::If { cond, then_b, elseifs, else_b });
            }
            None => {
                // First clause irrefutable: its body is the whole match.
                stmts.extend(direct.unwrap_or_default());
            }
        }
        Block(stmts)
    }

    /// After every clause before `p` has failed, may the chain force
    /// parameter column k ONCE (`params[k] = __force(params[k])`) without
    /// changing which thunks GHC's match order evaluates? Sound exactly
    /// when, for some k:
    ///
    ///   - no clause before `p` inspects column k (a matching earlier
    ///     clause must never force it — GHC clause-order laziness), and
    ///     the param is not already WHNF (entry-forced / call-site-cheap);
    ///   - in clause `p`, every column left of k is irrefutable, and
    ///     column k's pattern forces its scrutinee.
    ///
    /// Then clause p forces k before anything else is observable: its
    /// condition is the first thing evaluated on every path out of the
    /// split, and column k's conjuncts lead it because the columns left
    /// of k contribute nothing. The first of them forces the param: a
    /// column that can fail has a test, and every test reads a path
    /// rooted at the forced scrutinee; a column that cannot fail (a
    /// tuple, a single-constructor record) contributes the forced
    /// scrutinee itself (`Cond::Force`, the conjunct `push_force_cond`
    /// emits in place of a test) — or, when that conjunct would be the
    /// clause's last and the column binds a variable, leaves the force
    /// to its binding statement, the first statement after the condition
    /// (`clause_condition`). Forcing is the question here, not testing:
    /// before a no-test column contributed its force to the condition,
    /// its force happened in the clause BODY's bindings — behind any
    /// later failing column, and not at all without a binding — so the
    /// split had to exclude it. Hoisting the force to the split point
    /// therefore reorders no evaluation. At most one column qualifies per
    /// split: a second one would sit right of the first, whose conjuncts
    /// refute "every column left of k is irrefutable".
    fn later_clause_force_col(
        &self,
        params: &[String],
        clauses: &[TClause],
        p: usize,
    ) -> Option<usize> {
        let clause = &clauses[p];
        'col: for (k, pat) in clause.patterns.iter().enumerate() {
            if !Self::pattern_inspects_value(pat) {
                continue;
            }
            let Some(pname) = params.get(k) else { continue };
            if self.concrete_vars.contains(pname) {
                continue;
            }
            if clause.patterns[..k].iter().any(Self::pattern_inspects_value) {
                continue;
            }
            for c in &clauses[..p] {
                if c.patterns.get(k).is_some_and(Self::pattern_inspects_value) {
                    continue 'col;
                }
            }
            return Some(k);
        }
        None
    }

    /// Pattern match where at least one clause carries guards. Each clause is
    /// emitted as an independent block — `if <pat-conds> then …` for a refutable
    /// pattern, `do …` for an irrefutable one — rather than a single if/elseif
    /// chain. A clause whose pattern matches but whose guards all fail simply
    /// reaches the end of its block and falls through to the next clause, which
    /// is exactly Haskell's semantics. (The flat if/elseif chain cannot do this:
    /// once a pattern's `then` arm is entered there is no way back to the next
    /// `elseif`.)
    /// `tails` selects how clause/guard results are built and `eta` is the
    /// padding they are applied to — see `match_tail_stmts`.
    pub(super) fn pattern_match_guarded_block_tails(
        &mut self,
        params: &[String],
        clauses: &[TClause],
        tails: Option<bool>,
        eta: &[String],
    ) -> Block {
        let mut stmts = Vec::new();
        for clause in clauses {
            // Each clause is an independent Lua block, so nothing a clause
            // binds may leak into its siblings — the full scope (local_vars,
            // concrete_vars, spill state), not just the where-scope rows.
            // With only the rows restored, clause 1's pattern locals stayed
            // in `local_vars`: a later clause's reference to a same-named
            // TOP-LEVEL function then resolved to the bare (nil) name
            // instead of its `__mll_fn` slot, and a same-named where-binding
            // skipped its forward declaration and assigned a global. Mirrors
            // match_chain_block's per-clause ScopeSnapshot.
            let scope = ScopeSnapshot::capture(self);
            let mut conditions = Vec::new();
            let mut bindings = Vec::new();
            for (pi, pat) in clause.patterns.iter().enumerate() {
                let scrut = self.match_scrutinee(&params[pi], pat);
                self.collect_pattern_conditions(&scrut, pat, &mut conditions, &mut bindings);
            }
            // An irrefutable clause's forces run first, before its bindings.
            let (mut bs, cond) = match Self::clause_condition(conditions) {
                ClauseCond::Always(forces) => (forces, None),
                ClauseCond::Chain(cond) => (Vec::new(), Some(cond)),
            };
            bs.extend(self.clause_intro_stmts(clause, &bindings));
            if clause.guards.is_empty() {
                bs.extend(self.match_tail_stmts(clause.plain_body(), tails, eta));
            } else {
                let mut gchain: Option<(Expr, Block)> = None;
                let mut gelseifs: Vec<(Expr, Block)> = Vec::new();
                for guard in &clause.guards {
                    let cond = self.guard_cond_ast(&guard.condition);
                    let body = Block(self.match_tail_stmts(&guard.body, tails, eta));
                    if gchain.is_none() {
                        gchain = Some((cond, body));
                    } else {
                        gelseifs.push((cond, body));
                    }
                }
                let (gcond, gthen) = gchain.expect("non-empty guard list");
                bs.push(Stmt::If {
                    cond: gcond,
                    then_b: gthen,
                    elseifs: gelseifs,
                    else_b: None,
                });
            }
            match cond {
                None => stmts.push(Stmt::Do(Block(bs))),
                Some(cond) => stmts.push(Stmt::If {
                    cond,
                    then_b: Block(bs),
                    elseifs: vec![],
                    else_b: None,
                }),
            }
            scope.restore(self);
        }
        stmts.push(self.non_exhaustive_stmt());
        Block(stmts)
    }

    /// True when every clause is a bare constructor match in ONE shared
    /// column — every other column irrefutable, every constructor argument
    /// irrefutable — and the constructors seen cover the scrutinized type
    /// completely. The builtin two-variant types (Bool, Maybe, list) are
    /// covered by name; registered ADTs and enums by their variant totals.
    /// Any shape this cannot prove (literals, nested refutable patterns,
    /// newtypes, unregistered constructors) reports false and keeps the
    /// non-exhaustive fall-off.
    fn clauses_cover_all_constructors(&self, clauses: &[TClause]) -> bool {
        fn strip(p: &TPattern) -> &TPattern {
            let mut p = p;
            loop {
                match p {
                    TPattern::Paren(inner) => p = inner,
                    // `xs@p` covers exactly what `p` covers.
                    TPattern::As(_, inner) => p = inner,
                    _ => return p,
                }
            }
        }
        fn irrefutable(p: &TPattern) -> bool {
            matches!(strip(p), TPattern::Var(..) | TPattern::Wildcard)
        }
        if clauses.len() < 2 {
            return false;
        }
        // Exactly one refutable column, shared by every clause.
        let ncols = clauses[0].patterns.len();
        let mut col: Option<usize> = None;
        for c in clauses {
            if c.patterns.len() != ncols {
                return false;
            }
            let mut this = None;
            for (i, p) in c.patterns.iter().enumerate() {
                if !irrefutable(p) {
                    if this.is_some() {
                        return false;
                    }
                    this = Some(i);
                }
            }
            let Some(i) = this else { return false };
            match col {
                None => col = Some(i),
                Some(j) if j == i => {}
                _ => return false,
            }
        }
        let col = col.expect("at least one clause");
        let mut names: Vec<&str> = Vec::new();
        for c in clauses {
            let TPattern::Constructor { name, args, .. } = strip(&c.patterns[col]) else {
                return false;
            };
            if self.is_newtype(name) || !args.iter().all(irrefutable) {
                return false;
            }
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        let covers_pair = |a: &str, b: &str| {
            names.iter().all(|n| *n == a || *n == b)
                && names.contains(&a)
                && names.contains(&b)
        };
        if covers_pair("True", "False") || covers_pair("Just", "Nothing") || covers_pair(":", "[]")
        {
            return true;
        }
        // Registered constructors: the typechecker guarantees one type per
        // match, so coverage is "every variant tag seen".
        let mut tags = std::collections::HashSet::new();
        let mut total = None;
        for n in &names {
            let Some((tag, t, _)) = self.constructor_info(n) else {
                return false;
            };
            tags.insert(tag);
            match total {
                None => total = Some(t),
                Some(prev) if prev == t => {}
                _ => return false,
            }
        }
        total.is_some_and(|t| tags.len() == t)
    }

    /// A sub-pattern that inspects its value (matches a tag, compares a
    /// literal, or destructures further) needs that value forced first;
    /// a Var/Wildcard just binds/ignores it — and an as-pattern forces
    /// exactly when its inner pattern does — so those can stay lazy.
    /// Delegates to the TIR-level predicate (`TPattern::forces_scrutinee`),
    /// the one definition of the question.
    pub(super) fn pattern_inspects_value(pattern: &TPattern) -> bool {
        pattern.forces_scrutinee()
    }

    /// Does matching this pattern contribute NO test to a clause condition
    /// — once its scrutinee is forced, the match cannot fail? True for a
    /// binder (`Var`, `Wildcard`), a tuple, a single-constructor ADT or
    /// LuaDict record and a newtype wrapper whose sub-patterns all cannot
    /// fail; false for a literal, an enum tag, a multi-constructor ADT, a
    /// LuaDict enum and the builtin `True`/`False`/`Nothing`/`Just`/`[]`/
    /// `(:)` tags. The structural mirror of `collect_pattern_conditions`'
    /// test-pushing arms, so the two cannot be asked separately (the
    /// entry-force rule reads this; it does not run the emitter to find
    /// out, which would also register big-literal pool entries out of
    /// emission order). "Cannot fail" is not "does not force": a tuple or
    /// record column forces its scrutinee (`forces_scrutinee`), and when
    /// it cannot fail it contributes that force to the condition itself,
    /// as `Cond::Force` (`push_force_cond`) — the emitter's own use of
    /// this predicate.
    ///
    /// A column of a clause whose pattern cannot fail is tried on every
    /// call that reaches the clause and either diverges there or matches:
    /// the columns to its right are then tried on every non-⊥ path
    /// through the clause. That is what lets an entry force stand on a
    /// column right of a tuple or record column, and what blocks one
    /// right of a cons, literal or `Just` column (GHC abandons the clause
    /// at the first failing column and never forces the rest).
    pub(super) fn pattern_cannot_fail(&self, pattern: &TPattern) -> bool {
        match pattern {
            TPattern::Var(..) | TPattern::Wildcard => true,
            TPattern::Paren(inner) | TPattern::As(_, inner) | TPattern::Bang(inner) => {
                self.pattern_cannot_fail(inner)
            }
            TPattern::LitPat(..) | TPattern::LitEq { .. } => false,
            TPattern::Tuple(pats) => pats.iter().all(|p| self.pattern_cannot_fail(p)),
            TPattern::Constructor { name, args, .. } => {
                if self.is_newtype(name) {
                    args.iter().all(|a| self.pattern_cannot_fail(a))
                } else if self.luadict_enum_tag.contains_key(name) {
                    false
                } else if let Some((_, total, is_enum)) = self.constructor_info(name) {
                    !is_enum && total == 1 && args.iter().all(|a| self.pattern_cannot_fail(a))
                } else {
                    false
                }
            }
        }
    }

    /// Build an indexing path into a field, forcing it when the sub-pattern
    /// will inspect it. The field may hold a thunk (lazy construction), so
    /// indexing into it (`field[1]`, `field == tag`, ...) requires forcing.
    pub(super) fn field_path(scrutinee: &Expr, idx: usize, child: &TPattern) -> Expr {
        let path = Expr::index(scrutinee.clone(), format!("[{}]", idx));
        if Self::pattern_inspects_value(child) {
            Expr::force(path)
        } else {
            path
        }
    }

    /// Like `field_path`, but for a LuaDict field addressed by name (`.width`).
    pub(super) fn field_path_key(scrutinee: &Expr, key: &str, child: &TPattern) -> Expr {
        let path = Expr::index(scrutinee.clone(), lua_field_index(key));
        if Self::pattern_inspects_value(child) {
            Expr::force(path)
        } else {
            path
        }
    }

    /// The scrutinee expression to match `pat` against for top-level parameter
    /// `param`. A refutable pattern (constructor/literal) needs the value
    /// forced to WHNF to inspect its tag; if the param was not already forced
    /// at entry (it is scrutinized only by a later clause, or by the first
    /// clause to the right of a column that can fail — see
    /// `first_clause_forces_on_every_path`), force it HERE, inside the
    /// clause's condition, so a matching earlier clause — or an earlier
    /// column of this clause that fails — never forces it: the condition is
    /// an `and` chain in column order, and a pattern that tests nothing
    /// contributes the force itself (`push_force_cond`). An irrefutable
    /// pattern (Var/Wildcard) binds lazily and must stay the raw (unforced)
    /// param.
    pub(super) fn match_scrutinee(&self, param: &str, pat: &TPattern) -> Expr {
        if !pat.forces_scrutinee() || self.concrete_vars.contains(param) {
            Expr::name(param)
        } else {
            Expr::force(Expr::name(param))
        }
    }

    /// The call `eq(scrutinee, value)` of a `LitEq` pattern — GHC's
    /// `scrutinee == fromInteger k` with the type's own `==`. The
    /// scrutinee is already a forced Lua expression (the match emitter
    /// carries the force, see `match_scrutinee` and `field_path`), which
    /// every parameter convention of `eq` accepts: a lazy position takes
    /// a value as it takes a suspension, a site-forced one wants exactly
    /// WHNF. The converted literal takes `eq`'s convention for its second
    /// parameter, as the general call emitter would give it: `value` is a
    /// module-level constant at a known type (a memoized suspension the
    /// callee forces, delivered WHNF at a site-forced position) or the
    /// dictionary's `fromInteger` over the literal in a dictionary-passing
    /// body. The callee's emitted arity splits the call as any saturated
    /// call's (`split_call_ast`).
    fn lit_eq_call_ast(&mut self, eq: &TExpr, scrutinee: &Expr, value: &TExpr) -> Expr {
        let (strict, site_forced) = match &eq.kind {
            TExprKind::Var(name) => (
                self.callee_strict_row(name).is_some_and(|row| row.get(1).copied().unwrap_or(false)),
                self.callee_conv_row(name).is_some_and(|row| matches!(
                    row.get(1), Some(super::analysis::ParamConv::SiteForced))),
            ),
            _ => (false, false),
        };
        let callee = self.callee_ast(eq);
        let arity = self.known_callee_arity(eq);
        let converted = if site_forced {
            self.site_forced_arg_ast(value)
        } else {
            self.arg_ast(value, strict)
        };
        Self::split_call_ast(callee, vec![scrutinee.clone(), converted], arity)
    }

    /// The fields of a data constructor pattern, matched in order from
    /// index `first` (after the tag, when the type has one). While they are
    /// walked, every variable the pattern binds is readable by its field
    /// path (`pattern_dict_paths`): a field's condition that needs a
    /// dictionary this same pattern captures — a literal pattern at an
    /// existential's hidden type — reads it off the value under test, since
    /// the clause binds nothing until every condition has held. The paths
    /// are registered for exactly this walk.
    fn walk_ctor_fields(&mut self, scrutinee: &Expr, args: &[TPattern], first: usize, conditions: &mut Vec<Cond>, bindings: &mut Vec<(String, Expr)>) {
        let mut registered: Vec<String> = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            if let TPattern::Var(binder, _) = arg {
                let path = Expr::index(scrutinee.clone(), format!("[{}]", i + first));
                if self.pattern_dict_paths.insert(binder.clone(), path).is_none() {
                    registered.push(binder.clone());
                }
            }
        }
        for (i, arg) in args.iter().enumerate() {
            let path = Self::field_path(scrutinee, i + first, arg);
            self.collect_pattern_conditions(&path, arg, conditions, bindings);
        }
        for binder in registered {
            self.pattern_dict_paths.remove(&binder);
        }
    }

    /// The conjuncts (`Cond`, in left-to-right walk order) and lazy
    /// bindings of matching `pattern` against `scrutinee` — the one
    /// definition every match emitter (the clause chain, the guarded
    /// block, the value-position `case`) consumes. `scrutinee` carries the
    /// force when the pattern forces (see `match_scrutinee`, `field_path`);
    /// a test reads it, a tuple/record contributes it (`push_force_cond`),
    /// and a nested forcing sub-pattern does the same for its own field at
    /// its own position.
    pub(super) fn collect_pattern_conditions(&mut self, scrutinee: &Expr, pattern: &TPattern, conditions: &mut Vec<Cond>, bindings: &mut Vec<(String, Expr)>) {
        match pattern {
            TPattern::Var(name, _) => { bindings.push((sanitize_name(name), scrutinee.clone())); }
            // As-pattern: bind the WHOLE scrutinee to the name, then match
            // the inner pattern against the same scrutinee. The scrutinee
            // expression already carries the right forcing — the caller
            // built it from `pattern_inspects_value(As …)`, which is the
            // inner pattern's answer — so `xs@(x:rest)` binds the forced
            // cell and `xs@ys` stays lazy.
            TPattern::As(name, inner) => {
                bindings.push((sanitize_name(name), scrutinee.clone()));
                self.collect_pattern_conditions(scrutinee, inner, conditions, bindings);
            }
            TPattern::Wildcard => {}
            // Bang pattern: the value is evaluated at this position, then
            // the inner pattern is matched against the SAME scrutinee
            // expression (which carries the evaluation), so `!x` binds the
            // evaluated value.
            TPattern::Bang(inner) => {
                Self::push_bang_cond(scrutinee, inner, conditions);
                self.collect_pattern_conditions(scrutinee, inner, conditions, bindings);
            }
            TPattern::LitPat(lit, pat_ty) => {
                // An integer literal pattern is Haskell 2010 §3.17.2's
                // `scrutinee == fromInteger k`, decided by the pattern's
                // carried type (the checker wants `Eq` and `Num` of it; the
                // monomorphizer rewrites a pattern at a type whose `==` is a
                // function to `LitEq`, the arm below). Here the comparison
                // is a host operator and the literal is spelled as
                // `fromInteger k` AT the carried type:
                //   * `Int`: native `==` against the literal's 64-bit value,
                //     wrapped like GHC's `fromInteger` (a literal outside
                //     the i64 range arrives as a BigInteger — the only
                //     literal spelling of `minBound`, `-9223372036854775808`,
                //     is one) and spelled so every host reads it exactly
                //     (`lua_int_literal`). Native, not a call per match: the
                //     call was a fifth of the hm_churn loop.
                //   * `Number`: native `==` against the literal rounded to
                //     the nearest double, GHC's `fromInteger` at Double, in
                //     the float spelling (`literal_ast`).
                //   * `Integer`: the bignum compare against the literal's
                //     interned Integer (`big_lit_ref`: parsed once at load,
                //     never lifted per match).
                //   * a type codegen cannot name — a local binding left
                //     polymorphic, whose one closure serves every type it is
                //     used at: the runtime's type-directed `__mll_lit_eq`,
                //     exact for the host representations it can tell apart.
                // Every scrutinee expression reaching a literal condition is
                // forced — the invariant the Str/Bool `==` arm below always
                // relied on — so the comparison never sees a thunk table.
                let host_ty = match pat_ty {
                    crate::types::Ty::Con(c) => c.as_str(),
                    _ => "",
                };
                let native_eq = |rhs: String| Cond::Test(Expr::binop("==", scrutinee.clone(), Expr::lit(rhs)));
                let test = match (lit, host_ty) {
                    (TLiteral::Integer(n), "Int") => native_eq(lua_int_literal(*n)),
                    (TLiteral::BigInteger(s), "Int") => native_eq(lua_int_literal(wrap_decimal_to_i64(s))),
                    (TLiteral::Integer(n), "Number") => native_eq(lua_number_literal(*n as f64)),
                    (TLiteral::BigInteger(s), "Number") => native_eq(lua_number_literal(
                        s.parse::<f64>().expect("an integer literal is a decimal numeral"),
                    )),
                    (TLiteral::Integer(_) | TLiteral::BigInteger(_), "Integer") => {
                        let digits = match lit {
                            TLiteral::Integer(n) => n.to_string(),
                            TLiteral::BigInteger(s) => s.clone(),
                            _ => unreachable!(),
                        };
                        Cond::Test(Expr::binop(
                            "==",
                            Expr::call_named("__int_cmp", vec![scrutinee.clone(), self.big_lit_ref(&digits)]),
                            Expr::lit("0"),
                        ))
                    }
                    (TLiteral::Integer(n), _) => Cond::Test(Expr::call_named(
                        "__mll_lit_eq",
                        vec![scrutinee.clone(), Expr::lit(lua_int_literal(*n))],
                    )),
                    (TLiteral::BigInteger(s), _) => Cond::Test(Expr::call_named(
                        "__mll_lit_eq",
                        vec![scrutinee.clone(), self.big_lit_ref(s)],
                    )),
                    _ => {
                        let s = match lit {
                            // Float spelling, matching literal_ast (Lua compares
                            // 10 == 10.0 numerically, but the emitted literal must
                            // still denote the Double the pattern was written at).
                            TLiteral::Number(n) => lua_number_literal(*n),
                            // The canonical escaper: an unescaped quote or control
                            // character in a string PATTERN would otherwise emit
                            // unloadable Lua (`if _arg0 == "a"b" then`).
                            TLiteral::Str(s) => lua_quoted_string(s),
                            TLiteral::Bool(b) => if *b { "true".into() } else { "false".into() },
                            TLiteral::Unit => "nil".into(),
                            TLiteral::Integer(_) | TLiteral::BigInteger(_) => unreachable!(),
                        };
                        native_eq(s)
                    }
                };
                conditions.push(test);
            }
            // The resolved form of an integer literal pattern (see
            // `TPattern::LitEq`): the type's `==` applied to the forced
            // scrutinee and the converted literal. The condition is the
            // call itself — a compiled function returns WHNF (the runtime's
            // WHNF-return invariant), so a guard `v == fromInteger k` would
            // emit exactly this test.
            TPattern::LitEq { eq, value } => {
                conditions.push(Cond::Test(self.lit_eq_call_ast(eq, scrutinee, value)));
            }
            TPattern::Constructor { name, args, .. } => {
                if self.is_newtype(name) {
                    // Newtype: zero-cost wrapper, value is the inner type directly
                    for arg in args {
                        self.collect_pattern_conditions(scrutinee, arg, conditions, bindings);
                    }
                } else if let Some(str_tag) = self.luadict_enum_tag.get(name) {
                    // LuaDict enum: the value is the constructor's Lua string,
                    // so match by string equality (declaration-order semantics
                    // live in the derived Ord/Enum, not the wire value).
                    conditions.push(Cond::Test(Expr::binop(
                        "==",
                        scrutinee.clone(),
                        Expr::lit(lua_quoted_string(str_tag.as_bytes())),
                    )));
                } else if let Some((tag, total, is_enum)) = self.constructor_info(name) {
                    if is_enum {
                        conditions.push(Cond::Test(Expr::binop("==", scrutinee.clone(), Expr::lit(format!("{}", tag)))));
                    } else if total > 1 {
                        conditions.push(Cond::Test(Expr::binop(
                            "==",
                            Expr::index(scrutinee.clone(), "[1]"),
                            Expr::lit(format!("{}", tag)),
                        )));
                        self.walk_ctor_fields(scrutinee, args, 2, conditions, bindings);
                    } else if let Some(fields) = self.luadict_con_fields.get(name).cloned() {
                        // Single LuaDict constructor: no tag to test, so the
                        // pattern contributes its force when nothing beneath
                        // it tests; then bind each positional sub-pattern
                        // from its named table key.
                        self.push_force_cond(scrutinee, pattern, conditions);
                        for (i, arg) in args.iter().enumerate() {
                            let path = Self::field_path_key(scrutinee, &fields[i], arg);
                            self.collect_pattern_conditions(&path, arg, conditions, bindings);
                        }
                    } else {
                        // Single constructor: no tag to test, so the pattern
                        // contributes its force when nothing beneath it
                        // tests — GHC forces the scrutinee of a constructor
                        // pattern whether or not a field is bound
                        // (`h (P _ _ : _)` on `[⊥]` diverges).
                        self.push_force_cond(scrutinee, pattern, conditions);
                        self.walk_ctor_fields(scrutinee, args, 1, conditions, bindings);
                    }
                } else {
                    match name.as_str() {
                        "True" => conditions.push(Cond::Test(Expr::binop("==", scrutinee.clone(), Expr::lit("true")))),
                        "False" => conditions.push(Cond::Test(Expr::binop("==", scrutinee.clone(), Expr::lit("false")))),
                        "Nothing" | "[]" => conditions.push(Cond::Test(Expr::binop("==", scrutinee.clone(), Expr::lit("nil")))),
                        "Just" => {
                            // A Maybe value is either nil (Nothing) or the Just
                            // wrapper, so `~= nil` identifies Just; the payload is
                            // unwrapped from field [1] (which is itself nil for
                            // `Just Nothing` / `Just []`).
                            conditions.push(Cond::Test(Expr::binop("~=", scrutinee.clone(), Expr::lit("nil"))));
                            if let Some(arg) = args.first() {
                                // The payload may be a thunk (lazy construction),
                                // so a nested pattern that indexes it (`Just (a,b)`,
                                // `Just (Con ..)`) must force it first — matching a
                                // nested constructor forces each level to WHNF. A
                                // Var/Wildcard sub-pattern binds it lazily and needs
                                // no force. (The general ADT/tuple paths already do
                                // this via field_path; the Just special case did not.)
                                let path = Expr::index(Expr::paren(scrutinee.clone()), "[1]");
                                let payload = if Self::pattern_inspects_value(arg) {
                                    Expr::force(path)
                                } else {
                                    path
                                };
                                self.collect_pattern_conditions(&payload, arg, conditions, bindings);
                            }
                        }
                        ":" => {
                            // Cons pattern: x:xs
                            conditions.push(Cond::Test(Expr::binop("~=", scrutinee.clone(), Expr::lit("nil"))));
                            if let Some(head_pat) = args.first() {
                                // The head is stored lazily (a cons head is a
                                // lazy position — see the head-consumption
                                // contract on __mll_head), so a nested pattern
                                // that indexes it (`(a,b):_`, `(Con ..):_`, a
                                // literal) must force it to WHNF first. A
                                // Var/Wildcard sub-pattern binds it lazily and
                                // needs no force. Same rule as the `Just` payload.
                                let head_call = Expr::call_named("__mll_head", vec![scrutinee.clone()]);
                                let head = if Self::pattern_inspects_value(head_pat) {
                                    Expr::force(head_call)
                                } else {
                                    head_call
                                };
                                self.collect_pattern_conditions(&head, head_pat, conditions, bindings);
                            }
                            if args.len() >= 2 {
                                // The tail is a lazy position too: GHC's
                                // `(x:xs)` match forces only this cell, and
                                // `xs` is the tail field UNFORCED. A nested
                                // pattern that inspects the tail (`x:y:ys`,
                                // `[x]`) needs the next cell in WHNF, so it
                                // uses the forcing reader; a Var/Wildcard
                                // sub-pattern binds the raw tail and pulls no
                                // further spine cell (expr_ast forces the
                                // bound variable at each value-use). Same rule
                                // as the head above.
                                let tail_pat = &args[1];
                                let tail = if Self::pattern_inspects_value(tail_pat) {
                                    Expr::call_named("__mll_tail", vec![scrutinee.clone()])
                                } else {
                                    Expr::call_named("__mll_tail_lazy", vec![scrutinee.clone()])
                                };
                                self.collect_pattern_conditions(&tail, tail_pat, conditions, bindings);
                            }
                        }
                        _ => conditions.push(Cond::Test(Expr::binop("==", scrutinee.clone(), Expr::name(name.clone())))),
                    }
                }
            }
            TPattern::Paren(inner) => self.collect_pattern_conditions(scrutinee, inner, conditions, bindings),
            TPattern::Tuple(pats) => {
                // Tuple fields are at [1], [2], etc. (no tag): the pattern
                // contributes its force when nothing beneath it tests, then
                // descends — a wildcard-only tuple (`(_, _)`, `Just (_, _)`,
                // `(_, (_, _))`) forces its scrutinee exactly as GHC does,
                // at its position in the chain, so a column failing to the
                // right still sees it forced and one failing to the left
                // still skips it.
                self.push_force_cond(scrutinee, pattern, conditions);
                for (i, p) in pats.iter().enumerate() {
                    let path = Self::field_path(scrutinee, i + 1, p);
                    self.collect_pattern_conditions(&path, p, conditions, bindings);
                }
            }
        }
    }

    /// Collect elements of a literal list (cons chain ending in nil).
    /// Returns Some(vec![elem1, elem2, ...]) if the list has >= 8 literal elements,
    /// None otherwise (let normal cons generation handle short lists).
    pub(super) fn collect_list_literal(expr: &TExpr) -> Option<Vec<&TExpr>> {
        let mut elems = Vec::new();
        let mut cur = expr;
        loop {
            match &cur.kind {
                TExprKind::App(func, tail) => {
                    if let TExprKind::App(inner_f, elem) = &func.kind
                        && let TExprKind::Con(name) = &inner_f.kind
                            && name == ":" {
                                elems.push(elem.as_ref());
                                cur = tail.as_ref();
                                continue;
                            }
                    return None;
                }
                TExprKind::Con(name) if name == "[]" => {
                    if elems.len() >= 8 {
                        return Some(elems);
                    }
                    return None;
                }
                _ => return None,
            }
        }
    }
}

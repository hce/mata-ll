//! Type inference: function/clause checking, pattern checking, expression
//! inference, exhaustiveness, and FFI signature validation. Moved verbatim
//! out of the monolithic typechecker.rs; `use super::*` keeps every name
//! resolution identical.

use super::*;
use super::coverage::{type_head, written_rows};

/// What is pending of the constraints inference collects, at one point of
/// a definition's check (`Checker::pending_mark`): how many class
/// constraints, literal-pattern comparisons and empty cases there are, and
/// the equalities that wait as they stand (a shared snapshot — they are
/// rewritten in place as variables are solved, so a count would not bring
/// them back).
struct PendingMark {
    wanted: usize,
    lit_pat_eq_wanted: usize,
    empty_cases: usize,
    wanted_eqs: std::rc::Rc<Vec<WantedEq>>,
}

/// A `where`/`let` binding's declared type (C6), converted and freshened
/// by `Checker::local_sig`.
pub(super) struct LocalSig {
    /// The signature with each of its variables renamed to a fresh flexible
    /// variable — the binding's OWN variables (see `local_sig`).
    ty: Ty,
    /// The signature as written (source variable names), for diagnostics.
    declared: Ty,
    /// Fresh name → source name, so a diagnostic prints what was written.
    source_names: HashMap<String, String>,
    /// The signature's class context, over the variables of `ty`: what a
    /// use of the binding owes at its instantiation and what the binding's
    /// body may assume.
    context: Vec<(String, Ty)>,
    /// The variables of `ty` the signature quantifies — all of them
    /// except those an enclosing signature's written `forall` brings into
    /// scope (`Checker::scoped_tyvars`), which are the enclosing
    /// definition's.
    own_vars: Vec<TyVar>,
    /// The variables the signature binds with a written `forall`, by
    /// source name: they scope over the binding's body, for the local
    /// signatures and ascriptions inside it (`Checker::scoped_tyvars`).
    scoped: Vec<(String, Ty)>,
}

/// The types of the first `width` arguments of the function type `ty`,
/// `None` where it has no arrow left (an arity a type family hides).
fn argument_types(ty: &Ty, width: usize) -> Vec<Option<Ty>> {
    let mut col_tys = Vec::with_capacity(width);
    let mut t = ty;
    for _ in 0..width {
        if let Ty::Arrow(a, to, _) = t {
            col_tys.push(Some(a.as_ref().clone()));
            t = to.as_ref();
        } else {
            col_tys.push(None);
        }
    }
    col_tys
}

/// The context line of a diagnostic inside a `where` binding. The
/// binding the parser writes for a lazy pattern that binds no variable
/// (`~(_, _)`: `Parser::take_lazy`) has a name of the compiler's own,
/// which is no name of the program's: the context then names what the
/// binding is.
fn where_binding_context(ld: &LocalDef, ctx: &str) -> String {
    match local_binding_frame(ld, LocalGroup::Where, &[]) {
        Some(frame) => format!("{frame} ({ctx})"),
        None => ctx.to_string(),
    }
}

/// A guard that holds whatever its alternative binds: `otherwise`, or the
/// literal `True`. `otherwise` is read by its spelling, as demand analysis
/// and the emitter read it; an alternative that binds a variable of that
/// name itself is taken for covering here although its guard may fail, and
/// then fails through the fall-off statement the match emitter puts
/// behind every guarded match (`pattern_match_guarded_block_tails`).
fn guard_always_holds(cond: &TExpr) -> bool {
    match &cond.kind {
        TExprKind::Paren(inner) => guard_always_holds(inner),
        TExprKind::Var(n) => n == "otherwise",
        TExprKind::Lit(TLiteral::Bool(b)) => *b,
        _ => false,
    }
}

/// Write out, in every case of `e`, the alternative that fails — the
/// lowering that establishes the invariant every stage after the checker
/// relies on: A CASE IN THE TYPED TREE IS TOTAL. Its alternatives are
/// proven to match every value of the scrutinee's type and to yield a
/// result for it (`Checker::case_is_proven_total`), or its last
/// alternative is the one written here, which matches whatever is left
/// and raises GHC's error for the construct, "Non-exhaustive patterns in
/// case". The failure is therefore ordinary tree: a call of `error`, which
/// the WHNF and cheapness mirrors already read as a call that can raise
/// (so a suspended case stays suspended), the folder already refuses to
/// hoist or delete, `try`/`catch` already catch, and every match emitter —
/// value position, statement position, an action's terminal, an inlined
/// or specialized copy — already emits as the branch it is. No emitter has
/// to know that a case can fail, and none may assume it cannot: before
/// this lowering existed the value-position emitter closed its `if` chain
/// without an `else`, and a case over literals yielded Lua's nil for a
/// value it did not list. One reader tells the failing alternative from
/// the others, a join over the alternatives such as demand analysis's
/// (`TCaseBranch::is_match_failure`).
///
/// Two shapes are lowered:
///
///   * the fall-off marker of a case the checker could not prove total
///     (`TCaseBranch::fall_off`) becomes `_ -> error "…"`. Being last, it
///     is reached exactly by the values no alternative above it took — a
///     pattern mismatch, or a guard chain none of whose guards held.
///   * a case without alternatives (`case v of {}`, GHC's EmptyCase) gets
///     `!_ -> error "…"`: it evaluates its scrutinee and has nothing to
///     continue with. GHC compiles it to a case that forces the scrutinee
///     and then fails, so `case undefined :: Void of {}` raises the
///     scrutinee's error, not a match failure.
///
/// It runs only after the usage check has read the case as written: a `%1`
/// scrutinee is consumed by the case, and the `_` of the failing
/// alternative would read as discarding it.
fn lower_match_failures(e: &mut TExpr) {
    e.visit_children_mut(&mut lower_match_failures);
    let ty = e.ty.clone();
    if let TExprKind::Case { branches, .. } = &mut e.kind {
        if branches.is_empty() {
            branches.push(TCaseBranch {
                pattern: TPattern::Bang(Box::new(TPattern::Wildcard)),
                guards: Vec::new(),
                body: Some(match_failure_expr(ty)),
            });
        } else if branches.last().is_some_and(TCaseBranch::is_fall_off) {
            *branches.last_mut().expect("checked non-empty") = TCaseBranch::match_failure(ty);
        }
    }
}

/// How a `where`/`let` binding is named in a context line, by the kind
/// of group the program wrote it in. `None` for a binding the compiler
/// wrote — a join point of the guard lowering, a lazy pattern's selector,
/// a section's shared operand (`LocalDef::span` is `None` for those):
/// what is inside one is in whatever binding the PROGRAM put it in, and a
/// context line never names a kind of binding the program does not have
/// (a lazy pattern in a program without `where` was "the where-binding",
/// Q113).
fn local_binding_frame(ld: &LocalDef, group: LocalGroup, patterns: &[Span]) -> Option<String> {
    // The variable the parser put where a lazy pattern stood, and the
    // selectors of the pattern's variables over it (the one binding the
    // compiler writes under a name of the program's): what is checked in
    // them is the lazy pattern's match.
    if ld.name.starts_with(crate::ast::LAZY_PATTERN_PREFIX)
        || (ld.span.is_none() && !ld.name.starts_with("__"))
    {
        return Some("the match of a lazy pattern".to_string());
    }
    ld.span?;
    let kind = match group {
        LocalGroup::Where => "where-binding",
        LocalGroup::Let if ld.in_do => "do-block let-binding",
        LocalGroup::Let => "let-binding",
    };
    Some(if is_pattern_binding(ld) || ld.span.is_some_and(|at| patterns.contains(&at)) {
        // A local pattern binding (`(a, b) = e`): the parser binds the
        // matched value under a name of its own.
        format!("a pattern binding of a {}", match group {
            LocalGroup::Where => "where group",
            LocalGroup::Let if ld.in_do => "do-block let",
            LocalGroup::Let => "let",
        })
    } else {
        format!("the {kind} '{}'", ld.name)
    })
}

/// Is `ld` the binding the parser writes for the value a local pattern
/// binding matches (`(a, b) = e`: `__tup_N`, of which `a` and `b` are
/// selections)?
fn is_pattern_binding(ld: &LocalDef) -> bool {
    ld.name.starts_with("__") && !crate::ast::is_local_binder(&ld.name)
}

/// Where the pattern bindings of a local group stand: every binding a
/// pattern binding lowers to stands at the pattern's position, the
/// selections of its variables too, and what is checked in any of them
/// is the pattern binding's match (`local_binding_frame`).
fn pattern_binding_spans(binds: &[LocalDef]) -> Vec<Span> {
    binds.iter().filter(|ld| is_pattern_binding(ld)).filter_map(|ld| ld.span).collect()
}

/// The bindings of a local group as NAMES, in source order of their first
/// equation (a function of several equations is one binding): the index
/// of each name's first `LocalDef`, and each name's position in that
/// list — its slot.
fn local_slots(binds: &[LocalDef]) -> (Vec<usize>, HashMap<&str, usize>) {
    let mut first_of: Vec<usize> = Vec::new();
    let mut slot_of: HashMap<&str, usize> = HashMap::new();
    for (idx, ld) in binds.iter().enumerate() {
        if !slot_of.contains_key(ld.name.as_str()) {
            slot_of.insert(ld.name.as_str(), first_of.len());
            first_of.push(idx);
        }
    }
    (first_of, slot_of)
}

/// A local declaration group while it is checked (`open_local_group`):
/// everything per binding is indexed by the binding's slot
/// (`local_slots`).
struct GroupState {
    /// The units the group is checked in, and what each binding mentions.
    groups: groups::Groups,
    /// The signature of each binding that has one.
    sigs: Vec<Option<LocalSig>>,
    /// The type each binding is registered at.
    reg_tys: Vec<Ty>,
    /// The outer scheme each binding shadows, if any.
    shadowed: Vec<Option<Scheme>>,
    /// The bindings whose signature or definition failed.
    failed: Vec<bool>,
    /// The bindings with an equation that takes no arguments (a simple
    /// binding or a pattern binding): the monomorphism restriction.
    value: Vec<bool>,
    /// For each component of the full dependency relation, once its first
    /// unit is entered: may it be generalized (`enter_local_unit`)?
    outer_closed: Vec<Option<bool>>,
    /// What the pattern matches around the group give (`Checker::region`
    /// where the group stands).
    region: Option<std::rc::Rc<Givens>>,
    /// The group's number, on its bindings' schemes (`Binder::Let`) and in
    /// `Checker::open_groups` while its bindings are checked.
    uid: u32,
}

/// The two kinds of local binding group (`local_binding_frame`).
#[derive(Clone, Copy)]
enum LocalGroup {
    Where,
    Let,
}

impl Checker {

    // --- Where a diagnostic is: the binding it is in ---

    /// The context line of a diagnostic arising now: the innermost binding
    /// being checked, as the program wrote it, and the definition it
    /// belongs to (`ctx_stack`).
    pub(super) fn context_now(&self) -> Option<String> {
        match self.ctx_stack.as_slice() {
            [] => None,
            [def] => Some(def.clone()),
            [def, .., inner] => Some(format!("{inner} ({def})")),
        }
    }

    /// Run `check` inside the binding `frame` names (none for a binding
    /// the compiler wrote). An error that leaves the binding keeps the
    /// binding's context (`error_ctx`), as it keeps its position.
    fn in_binding<T>(
        &mut self,
        frame: Option<String>,
        check: impl FnOnce(&mut Self) -> Result<T, DiagnosticKind>,
    ) -> Result<T, DiagnosticKind> {
        let Some(frame) = frame else { return check(self) };
        self.ctx_stack.push(frame);
        let r = check(self);
        if r.is_err() && self.error_ctx.is_none() {
            self.error_ctx = self.context_now();
        }
        self.ctx_stack.pop();
        r
    }

    /// Report the error `e` that has propagated to here: at the position
    /// inference recorded for it (or `fallback`), in the binding it arose
    /// in (or the one being checked now, or `ctx`).
    fn report(&mut self, e: DiagnosticKind, ctx: Option<String>, fallback: Span) {
        let ctx = self.error_ctx.take()
            .or_else(|| self.context_now())
            .or(ctx)
            .unwrap_or_else(|| "this definition".to_string());
        let span = self.error_at(fallback);
        self.push_error_span(e, ctx, span);
    }

    /// What is pending of the constraints inference collects, to roll back
    /// to when an expression fails (`recover`).
    fn pending_mark(&self) -> PendingMark {
        PendingMark {
            wanted: self.wanted.len(),
            lit_pat_eq_wanted: self.lit_pat_eq_wanted.len(),
            empty_cases: self.empty_cases.len(),
            wanted_eqs: self.wanted_eqs.clone(),
        }
    }

    /// Roll the pending constraints back to `mark`: what was raised since
    /// is dropped, and the equalities that were waiting then wait again as
    /// they stood — an equality the abandoned part had solved or rewritten
    /// was solved with bindings that are abandoned with it.
    fn rollback_pending(&mut self, mark: PendingMark) {
        self.wanted.truncate(mark.wanted);
        self.lit_pat_eq_wanted.truncate(mark.lit_pat_eq_wanted);
        self.empty_cases.truncate(mark.empty_cases);
        self.wanted_eqs = mark.wanted_eqs;
    }

    /// ONE MISTAKE, ONE REPORT. An expression whose check failed is
    /// reported here — once, at the innermost expression responsible
    /// (`error_span`), in the binding it stands in — and then stands for a
    /// value of the MARKER type: a fresh variable, which unifies with
    /// whatever the surrounding expression wants of it and so makes
    /// nothing around it fail in turn. Inference goes on, and a second,
    /// independent mistake elsewhere in the definition is found and
    /// reported as well (GHC reports every insoluble equality of a module;
    /// this stopped at the first of each equation). What the failed
    /// expression would have determined is lost with it, so everything
    /// that could only be judged with that knowledge is left unjudged:
    /// the class constraints and the equalities the expression raised are
    /// dropped here, and the definition's remaining ones are not reported
    /// (`discharge_wanted_constraints`, GHC's rule: an insoluble equality
    /// suppresses the unsolved-class reports).
    fn recover(&mut self, e: DiagnosticKind, mark: PendingMark, at: Option<Span>) -> Ty {
        self.rollback_pending(mark);
        let ctx = self.error_ctx.take()
            .or_else(|| self.context_now())
            .unwrap_or_else(|| "this definition".to_string());
        let span = self.error_span.take().or(at).or(self.clause_span);
        match span {
            Some(span) => self.push_error_span(e, ctx, span),
            None => self.push_error_ctx(e, ctx),
        }
        // One mistake can be met twice on the way — the selectors of a
        // lazy pattern's variables each match the pattern again: said
        // once (the same words at the same place).
        if let Some((last, earlier)) = self.errors.split_last()
            && last.span.is_some()
        {
            let said = last.to_string();
            if earlier.iter().rev().take(8).any(|d| d.span == last.span && d.to_string() == said) {
                self.errors.pop();
            }
        }
        self.fresh_var("_err")
    }

    /// Has this unsolved constraint been reported for the definition
    /// already (`reported`, by kind of report, class and type)? If so the
    /// report stays the one there is, moved to `span` when that is
    /// earlier in the source; if not, the error about to be pushed is
    /// recorded as the report.
    fn already_reported(
        &mut self,
        reported: &mut HashMap<(String, String), usize>,
        what: &str,
        class: &str,
        ty: &Ty,
        span: Span,
    ) -> bool {
        let key = (format!("{what} {class}"), ty.to_string());
        if let Some(&at) = reported.get(&key) {
            if let Some(e) = self.errors.get_mut(at)
                && e.span.is_some_and(|s| (span.line, span.col) < (s.line, s.col))
            {
                e.span = Some(span);
            }
            return true;
        }
        reported.insert(key, self.errors.len());
        false
    }

    /// The scheme of a binding whose definition failed: the marker type at
    /// every use (`recover`) — `forall a. a`, so two uses at two types do
    /// not contradict each other either.
    fn marker_scheme(&mut self) -> Scheme {
        let a = self.fresh_tyvar("_err");
        Scheme::poly(vec![a.clone()], vec![], Ty::Var(a))
    }

    // --- Function checking ---

    pub(super) fn check_function(&mut self, name: &str, clauses: &[Clause], declared_ty: &Ty) -> Option<TFunction> {
        self.current_fn = Some(name.to_string());
        // (Taken here, so that no return below leaves it for the next
        // definition.)
        let class_scoped = self.class_scoped.take();
        self.local_schemes = false;
        self.local_insts.clear();
        self.local_quantified.clear();
        self.local_unconstrained.clear();
        self.open_groups.clear();
        self.group_parents.clear();
        self.wanted.clear();
        self.wanted_eqs = std::rc::Rc::new(Vec::new());
        self.eq_givens.clear();
        self.class_givens.clear();
        self.pat_givens.clear();
        self.region = None;
        self.refined_in_fn = false;
        self.eq_site = None;
        self.expr_at = None;
        self.empty_cases.clear();
        self.lit_pat_eq_wanted.clear();
        self.binder_types.clear();
        self.pattern_skolems.clear();
        // Every clause of one function binds the same number of arguments
        // (GHC: "Equations for 'f' have different numbers of arguments").
        // Checked once, up front: the per-clause checker, the exhaustiveness
        // walk (`clauses[i].patterns[0]`) and the demand analysis (a
        // strictness row sized from the first clause) all rely on it.
        if let Some(first) = clauses.first() {
            let n = first.patterns.len();
            if let Some(odd) = clauses.iter().find(|c| c.patterns.len() != n) {
                let plural = |k: usize| if k == 1 { "argument" } else { "arguments" };
                self.push_error_span(
                    DiagnosticKind::Other(format!(
                        "Equations for '{}' have different numbers of arguments: \
                         the first equation binds {} {}, this one binds {} {}",
                        name, n, plural(n), odd.patterns.len(), plural(odd.patterns.len()),
                    )),
                    self.def_context(name),
                    odd.span,
                );
                if let Some(diag) = self.errors.last_mut() {
                    diag.notes.push(
                        "the equations of a function are the rows of ONE pattern match, \
                         so each must take every argument; move the extra arguments into \
                         a lambda or a where-bound helper in every equation, or add the \
                         missing patterns"
                            .to_string(),
                    );
                }
                return None;
            }
            // And that number may not exceed what the signature offers
            // (GHC: "The equation(s) for 'f' have two arguments, but its
            // type 'Int -> Int' has only one"). Checked here against the
            // declared type, so the message can show the signature as
            // written; check_clause's per-argument walk stays as the
            // fallback for an arity hidden behind an unreduced type family.
            let mut body = declared_ty;
            while let Ty::Forall(_, inner) = body { body = inner; }
            let arity = body.arrow_arity();
            if n > arity {
                let count = |k: usize| match k {
                    0 => "none".to_string(),
                    1 => "one argument".to_string(),
                    k => format!("{k} arguments"),
                };
                self.push_error_span(
                    DiagnosticKind::Other(format!(
                        "The equation{} for '{}' {} {}, but its type '{}' has {}",
                        if clauses.len() == 1 { "" } else { "s" },
                        name,
                        if clauses.len() == 1 { "has" } else { "have" },
                        count(n),
                        declared_ty,
                        if arity == 0 { "none".to_string() } else { format!("only {}", count(arity)) },
                    )),
                    self.def_context(name),
                    first.span,
                );
                if let Some(diag) = self.errors.last_mut() {
                    diag.notes.push(
                        "each argument pattern on the left of '=' consumes one arrow of the \
                         declared type; either add the missing arrows to the signature or \
                         drop the extra patterns"
                            .to_string(),
                    );
                }
                return None;
            }
        }
        // The caller-visible signature, with each universally-quantified
        // variable renamed to a fresh FLEXIBLE unification variable: the
        // type every downstream pass (generalization, the dictionary
        // convention, monomorphization) works on.
        let (fresh_ty, renames) = self.freshen_sig_type_mapped(declared_ty);
        // For SOUNDNESS: while a clause is checked — its patterns and its
        // body — every signature variable is skolemized (made rigid) so
        // nothing in the clause can narrow it: that is what rejects a body
        // more general than the signature (`f :: a -> Int` / `f x = x`) and
        // a pattern narrower than it (`f :: a -> Int` / `f (Just _) = 1`).
        // `sig_skolems` maps each fresh signature variable to its own rigid
        // skolem, `demote` maps that skolem back once the clauses are
        // checked, and each skolem is registered with the classes the
        // declared context provides so a `Monad m =>`-constrained variable
        // is still discharged by the context while a bare one has no
        // evidence. A GADT constructor pattern refines such a skolem for its
        // clause alone, as a given the clause applies and forgets (see
        // `check_clause`); the skolem — and so the function's type and the
        // other clauses — never learns of it. See `skolemize_sig_body_vars`.
        // The declared context: a top-level function's signature context,
        // or — for an instance method — the instance's context followed by
        // the class method's own constraints (check_instance declares both;
        // `traverse·[]` gets `Applicative f`, `describeWith·Bool` its
        // `Show b`), so the body may assume them and a dictionary-passing
        // copy takes their dictionaries, exactly as for a constrained
        // top-level function.
        let declared_context = self.fn_contexts.get(name).cloned().unwrap_or_default();
        let (sig_skolems, demote) =
            self.skolemize_sig_body_vars(&fresh_ty, &declared_context, &renames);

        // Re-express this function's declared constraints over the freshened
        // signature variables (the `at_use` epoch), so a caller can match each
        // constraint to the type it instantiates the function at (and reject
        // e.g. `print` of a function). Each variable becomes the ACTUAL
        // freshened TyVar of the scheme, not just a renamed string. A
        // constraint var not in `renames` was already fresh in the signature
        // (id != MAX) — freshen_sig_type_mapped left it alone.
        // Instance-method signatures are like this: check_instance
        // alpha-renames the instance's variables before specializing the
        // method type, and declares the instance context over those same
        // pre-freshened names.
        let name_to_var: HashMap<String, TyVar> = fresh_ty.free_vars()
            .into_iter().map(|v| (v.name.clone(), v)).collect();
        // The variables that scope over the body (GHC's
        // ScopedTypeVariables): those the signature binds with a written
        // `forall`; for an instance method, the variables of the instance
        // head; for a class's default method, the class variable — which
        // is the instance's type where the default is checked. A local
        // signature that names one means this definition's variable,
        // rigid as it is here (`read_local_sig`).
        self.scoped_tyvars.clear();
        if let Some((class_var, at)) = class_scoped {
            let at = at.apply_subst(&Subst::from_map(sig_skolems.clone()));
            self.scoped_tyvars.push((class_var, at));
        }
        {
            let mut t = declared_ty;
            while let Ty::Forall(v, inner) = t {
                if let Some(sk) = renames.get(&v.name)
                    .and_then(|fresh| name_to_var.get(fresh))
                    .and_then(|tv| sig_skolems.get(tv))
                {
                    self.scoped_tyvars.push((v.name.clone(), sk.clone()));
                }
                t = inner;
            }
            for (fresh, tv) in &name_to_var {
                if let Some(src) = self.instance_var_spelling.get(fresh)
                    && let Some(sk) = sig_skolems.get(tv)
                    && !self.scoped_tyvars.iter().any(|(n, _)| n == src)
                {
                    self.scoped_tyvars.push((src.clone(), sk.clone()));
                }
            }
        }
        // Alongside `at_use`, collect the declared context as (class,
        // freshened variable) pairs: the actual freshened signature TyVar
        // (with its id), so it can be resolved through the clause substitution
        // at discharge time — a signature variable often unifies with a fresh
        // parameter variable, and a plain name match would then miss it. Used
        // to decide whether a wanted constraint over a signature variable is
        // provided by the context. Only a bare-variable constraint whose
        // variable actually occurs in the scheme provides such evidence — a
        // compound argument constrains no single variable, and a variable
        // absent from the type cannot be instantiated by a caller.
        let at_use = Self::context_at_use(&declared_context.declared, &fresh_ty, &renames);
        let declared_cvars: Vec<(String, TyVar)> = declared_context.declared.iter()
            .zip(at_use.iter())
            .filter_map(|((cls, arg), (_, at))| match (arg, at) {
                (Ty::Var(_), Ty::Var(tv)) if name_to_var.get(&tv.name) == Some(tv) =>
                    Some((cls.clone(), tv.clone())),
                _ => None,
            })
            .collect();
        // The givens at compound types, for the clauses: over the signature
        // skolems, as the wanteds a body raises are (`ctx_givens`).
        self.ctx_givens = self.normal_givens(
            at_use.iter()
                .filter(|(_, at)| !matches!(at, Ty::Var(_)))
                .map(|(cls, at)| (cls.clone(), at.apply_subst(&Subst::from_map(sig_skolems.clone())))),
        );
        // And as the program wrote them, for a diagnostic: the declared
        // spelling, an instance's variables under the names its head
        // gives them.
        self.ctx_givens_shown = declared_context.declared.iter()
            .filter(|(_, arg)| !matches!(arg, Ty::Var(_)))
            .map(|(cls, arg)| {
                let named: HashMap<String, Ty> = arg.free_vars().into_iter()
                    .filter_map(|v| self.instance_var_spelling.get(&v.name)
                        .map(|src| (v.name.clone(), Ty::Var(TyVar { name: src.clone(), id: v.id }))))
                    .collect();
                (cls.clone(), format!("{} {}", cls, paren_ty(&arg.subst_names(&named))))
            })
            .collect();
        if !at_use.is_empty() && let Some(cx) = self.fn_contexts.get_mut(name) {
            cx.at_use = at_use;
        }

        // Add self for recursion
        let self_scheme = self.generalize(&self.env, &fresh_ty);
        self.env.insert(name.to_string(), self_scheme);

        let mut tclauses = Vec::new();
        let mut overall_subst = Subst::empty();

        for (clause_idx, clause) in clauses.iter().enumerate() {
            let clause_ctx = if clauses.len() > 1 {
                match self.def_origins.get(name) {
                    Some(_) => format!("clause {} of {}", clause_idx + 1, self.def_context(name)),
                    None => format!("clause {} of '{}'", clause_idx + 1, name),
                }
            } else {
                self.def_context(name)
            };

            // Snapshot the wanted-constraint list: if the clause fails, its
            // substitution is discarded (only the error survives), so any
            // class constraints emitted while checking it reference type
            // variables whose determinations were lost with that substitution.
            // Discharging those orphaned constraints below would report them
            // as spuriously "ambiguous" (e.g. a scrutinee annotation that
            // fully pins a `decodeJSON` result no longer counts, because the
            // unification recording it died with the clause). Dropping them is
            // safe: the clause's own error is reported and fails compilation,
            // and once it is fixed the constraints are checked for real.
            // The equalities that wait are snapshot with them, for the same
            // reason: one the failed clause raised is dropped, and one an
            // earlier clause left is as that clause left it.
            let mark = self.pending_mark();
            let errors_before = self.errors.len();
            match self.check_clause(clause, &fresh_ty, &sig_skolems, &clause_ctx) {
                Ok((tc, clause_subst)) => {
                    // An equation with a mistake in it (reported where it
                    // is; the failed expression is the marker, `recover`):
                    // what the failed expression would have determined is
                    // unknown, so a class constraint the equation leaves
                    // over may be one it would have solved, and an empty
                    // case's scrutinee one it would have typed. They are
                    // not judged on top of the mistake — GHC reports no
                    // unsolved class constraint next to an insoluble
                    // equality either. The other equations' constraints
                    // are theirs and are judged.
                    //
                    // An equality is dropped on the same ground while it
                    // merely waits. One that has turned out FALSE is a
                    // mistake of its own — the types that made it false
                    // were determined, by unifications that stand — and
                    // is reported beside the other, as GHC reports every
                    // insoluble equality.
                    if self.errors.len() > errors_before {
                        let before = mark.wanted_eqs.len();
                        let kept: Vec<WantedEq> = self.wanted_eqs.iter().enumerate()
                            .filter(|(i, eq)| *i < before || eq.failed.is_some())
                            .map(|(_, eq)| eq.clone())
                            .collect();
                        self.rollback_pending(mark);
                        self.wanted_eqs = std::rc::Rc::new(kept);
                    }
                    tclauses.push(tc);
                    // Merge, don't just compose: each clause is checked against
                    // the same signature, so two clauses routinely bind the
                    // same clause-local variable through a signature variable
                    // (every clause binds `a1` to the one skolem `sk_a`, and
                    // its own fresh variables to that). Composition would keep
                    // the first clause's binding and silently drop the
                    // second's, severing the second clause's body types from
                    // the signature — its class constraints would escape the
                    // declared-context check, and the monomorphizer could
                    // never relate its types to a concrete instantiation. A
                    // clause's GADT refinement is not in its substitution at
                    // all (it is a given of that clause), so nothing here can
                    // narrow the function's type — see Subst::merge.
                    overall_subst = overall_subst.merge(&clause_subst);
                }
                Err(e) => {
                    self.rollback_pending(mark);
                    // The error is where inference found it (`error_span`);
                    // the clause head is the fallback for one that is about
                    // the equation itself (its arity against a type that is
                    // no function).
                    self.report(e, Some(clause_ctx), clause.span);
                }
            }
        }

        // (The function type and clauses are finalised below, after numeric
        // defaulting has had a chance to extend `overall_subst`.)

        // The signature skolems are demoted back to their flexible variables at
        // each consumption point below (`Ty::demote_skolems`), once the body has
        // been checked rigidly against them: `final_ty` and the TIR clauses
        // (after `overall_subst` is applied), and each wanted constraint (after
        // resolving it through `overall_subst`, since a clause may have bound a
        // fresh unification variable TO a skolem). Everything downstream then
        // works on ordinary `Ty::Var`s, exactly as before the skolem check: a
        // wanted left on a bare, unconstrained signature variable flows into the
        // `MissingContextConstraint` path (asking for the missing `=>` context),
        // while a body that FORCED a signature variable to a concrete type
        // already failed at unification. Numeric defaulting reads `self.wanted`
        // with skolems still present, which is correct — a skolem has no free
        // variables and is never a defaulting candidate (a signature variable
        // must not be defaulted).

        // Record this function's declared constraints over the FINAL type's
        // variable names (the `at_dict` epoch). Clause checking may unify a
        // freshened signature variable with a fresh unification variable, and
        // it is THAT variable's name the generalized function type carries —
        // so neither the source-name nor the freshened-sig-name spelling of
        // the constraints reliably matches the type. The dictionary-passing
        // rewrite needs the spelling that does. The renaming is applied to
        // the FULL argument type of each constraint, so a compound
        // `GEncode (Rep a)` reaches dictionary passing with `a` spelled the
        // way the generalized function type spells it — otherwise a call
        // site's substitution (keyed by the final names) never lands on it.
        // A variable absent from the final type keeps its declared spelling.
        // The declared constraints at COMPOUND types, in that same spelling:
        // the givens a stuck wanted is discharged by (`Show (F a)`, `Show (f
        // a)` — see `Entailment::Stuck`).
        let mut compound_givens: Vec<(String, Ty)> = Vec::new();
        if !declared_context.declared.is_empty() {
            let at_dict: Vec<(String, Ty)> = declared_context.declared.iter()
                .map(|(cls, arg)| {
                    let mut t = arg.clone();
                    for sv in t.free_vars() {
                        let fresh_name = renames.get(&sv.name).unwrap_or(&sv.name);
                        if let Some(tv) = name_to_var.get(fresh_name) {
                            // Resolve through the clause substitution, then
                            // demote any body skolem back to its flexible
                            // variable (a declared sig variable resolves to its
                            // skolem, which is not a `Ty::Var`).
                            let resolved = Ty::Var(tv.clone())
                                .apply_subst(&overall_subst).demote_skolems(&demote);
                            t = t.apply_subst(&Subst::singleton(sv, resolved));
                        }
                    }
                    (cls.clone(), t)
                })
                .collect();
            compound_givens = at_dict.iter()
                .filter(|(_, t)| !matches!(t, Ty::Var(_)))
                .cloned()
                .collect();
            if let Some(cx) = self.fn_contexts.get_mut(name) {
                cx.at_dict = at_dict;
            }
        }
        // ---- The equalities that wait, against the function's whole
        // substitution: each clause's unifications have already been seen
        // by them one by one (`settle_equalities`); this is the same step
        // for the substitution as merged, and what an equality binds now
        // is the function's like any other binding. Before the defaults,
        // because a variable an equality still mentions is not one a
        // default may pick (`equality_bound_vars`). ----
        if !self.wanted_eqs.is_empty() {
            let outer = std::mem::take(&mut self.eq_givens);
            // (Only equalities that have been waiting are settled here: none
            // is this call's own, so it cannot fail.)
            if let Ok(s) = self.settle_equalities(overall_subst.clone(), Vec::new(), None) {
                overall_subst = s;
            }
            self.eq_givens = outer;
        }
        // ---- Numeric defaulting (`default (Integer, Number)` — GHC's
        // Haskell-2010 `default (Integer, Double)`, with Number standing in for
        // Double). An unconstrained literal defaults to arbitrary-precision
        // Integer, exactly as in GHC; `Int` is reached only by an explicit
        // annotation or by unification, never by defaulting. ----
        // Resolve type variables that appear ONLY in the wanted constraints of
        // this binding (never in its signature type) and are constrained solely
        // by standard classes including at least one numeric class. Without this,
        // an in-expression literal like `show 5` would be reported ambiguous.
        // The chosen default (Integer first, then Number for Double) is
        // folded into `overall_subst` BEFORE it is applied to the TIR
        // clauses, so the literal nodes carry the concrete type codegen
        // ultimately emits.
        {
            let default_subst = self.compute_numeric_defaults(&fresh_ty, &overall_subst);
            if !default_subst.is_type_empty() {
                overall_subst = overall_subst.merge(&default_subst);
            }
        }
        // ---- A type variable nothing determines and no constraint asks
        // anything of (`print Proxy` at `data Proxy a = Proxy deriving
        // Show`: the wanted `Show (Proxy a)` reduces to nothing): every
        // choice for it gives the same program, and GHC picks one (`Any`).
        // The unit type is picked here, folded into the substitution like
        // a numeric default, so the method use reaches the monomorphizer
        // at a closed type and resolves to the instance. ----
        {
            let default_subst = self.compute_unconstrained_defaults(&fresh_ty, &overall_subst);
            if !default_subst.is_type_empty() {
                overall_subst = overall_subst.merge(&default_subst);
            }
        }
        // ---- What a local binding was generalized over and every use
        // gives the same type, the group's own code included, is that
        // type (`settle_local_generality`). After the defaults, which
        // decide what the uses' types finally are. ----
        {
            let settled = self.settle_local_generality(&overall_subst, &demote);
            if !settled.is_type_empty() {
                overall_subst = overall_subst.merge(&settled);
            }
        }
        let final_ty = fresh_ty.apply_subst(&overall_subst).demote_skolems(&demote);
        let tclauses: Vec<TClause> = tclauses.into_iter()
            .map(|c| {
                let mut c = c.apply_subst(&overall_subst);
                // Every type a GADT match guards reads through the
                // match's equalities, whenever it was determined
                // (`TClause::read_through_match_eqs`) — while the refined
                // variables are still the skolems the equalities name.
                if self.refined_in_fn {
                    c.read_through_match_eqs();
                }
                if !demote.is_empty() { c.demote_skolems(&demote); }
                // The typed tree leaves the checker in type-family normal
                // form: see `TClause::normalize_types`.
                c.normalize_types(&self.ty_families);
                c
            })
            .collect();

        let span = clauses.first().map(|c| c.span).unwrap_or_default();
        // The equalities first: a class constraint is judged only when
        // every type it could depend on is decided.
        if self.discharge_wanted_equalities(name, span, &overall_subst) {
            self.wanted.clear();
            self.empty_cases.clear();
        }
        // The same givens over the demoted variables, as the wanteds are
        // judged in (`ctx_givens`).
        //
        // A given no instance can ever provide (`Num Bool`, `Num [a]`: the
        // class has no instance at the type's constructor) is still a
        // given — GHC checks the body under it and accepts the definition
        // — but it makes the definition one no program can use: every use
        // owes the constraint and is refused where it stands. That is what
        // a class method's constraint on the class variable is at an
        // instance whose type lacks the class (`zero :: Num a => a` at
        // `instance Key Bool`). Its body, checked, is then replaced by a
        // failure (below, where the function is finished): the
        // monomorphizer compiles a class use at a ground type from the
        // type's instance, and there is none to compile this body's uses
        // from. Judged without the givens in force — with them every
        // given is provided, by itself.
        self.ctx_givens.clear();
        let unusable = compound_givens.iter()
            .find(|(cls, t)| !self.has_instance(cls, t))
            .map(|(cls, t)| format!("{} {}", cls, crate::types::paren_ty(t)));
        self.ctx_givens = self.normal_givens(compound_givens);
        self.discharge_wanted_constraints(
            name, span, &final_ty, &declared_cvars, &overall_subst, &demote, &renames);
        self.ctx_givens.clear();
        self.ctx_givens_shown.clear();
        // Coverage of the equations' patterns — every argument column, and
        // the equations as the program wrote them (`written_rows`). Only
        // rows of the common arity participate (an arity mismatch is its
        // own error).
        if !clauses.is_empty() && !clauses[0].patterns.is_empty() {
            let width = clauses[0].patterns.len();
            let rows = written_rows(
                clauses.iter().filter(|c| c.patterns.len() == width).map(|c| c.patterns.as_slice()),
            );
            // Argument types for GADT-aware coverage — from the DECLARED
            // signature (fresh_ty): the caller chooses `b` in `f :: G b ->
            // Int`, so the declared type is the set of values that can
            // arrive and every index's constructors are required.
            // (final_ty is that same type today — a clause's GADT
            // refinement is a given of the clause, not a binding — but the
            // declared type is what the rule is ABOUT, so it is named.)
            let col_tys = argument_types(&fresh_ty, width);
            self.report_coverage(
                &self.def_named(name),
                self.def_context(name),
                &rows, &col_tys, Some(clauses[0].span),
            );
        }

        self.current_fn = None;
        self.scoped_tyvars.clear();

        if tclauses.is_empty() && !clauses.is_empty() {
            return None;
        }

        let tfun = TFunction {
            name: name.to_string(),
            ty: final_ty,
            clauses: tclauses,
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        };

        // Affine-usage check (linear types): with every multiplicity now
        // resolved on the final types, enforce that anything bound at a `%1`
        // arrow is used at most once (typechecker/usage.rs). A function that
        // never touches a `%1` type has nothing tracked, so this is a cheap
        // no-op walk for ordinary code.
        self.check_function_usage(&tfun);

        // The usage check is the last reader of the cases as written; every
        // later stage gets an alternative to evaluate.
        let mut tfun = tfun;
        // And of the local bindings as written: a class-polymorphic one
        // becomes one copy per type it is used at (`localspec.rs`), so
        // that nothing after the checker meets a local scheme.
        if self.local_schemes {
            self.specialize_locals(name, &mut tfun.clauses);
            self.local_schemes = false;
        }
        if let Some(given) = unusable {
            let arity = tfun.clauses.first().map_or(0, |c| c.patterns.len());
            let mut result = &tfun.ty;
            for _ in 0..arity {
                if let Ty::Arrow(_, to, _) = result { result = to; }
            }
            tfun.clauses = vec![TClause {
                span: None,
                patterns: vec![TPattern::Wildcard; arity],
                guards: vec![],
                body: Some(TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(TExprKind::Var("error".into()), Ty::Unit)),
                        Box::new(TExpr::new(
                            TExprKind::Lit(TLiteral::Str(
                                format!("unusable definition: its context requires '{}', which has no instance", given)
                                    .into_bytes())),
                            Ty::Con("String".into()),
                        )),
                    ),
                    result.clone(),
                )),
                where_binds: vec![],
            }];
        }
        for clause in &mut tfun.clauses {
            clause.map_exprs(&mut |mut e| {
                lower_match_failures(&mut e);
                e
            });
        }

        Some(tfun)
    }

    /// Discharge the wanted class constraints collected while checking one
    /// function against the available instances, the binding's polymorphism,
    /// and its declared context, pushing a diagnostic for each constraint
    /// that fails.
    ///
    /// has_instance defers on bare type variables (returns true), so a still-
    /// polymorphic constraint is left for the caller; only a structurally
    /// impossible one (a function, an action, an instance-less type) is
    /// rejected — even when its components are not yet resolved, since e.g.
    /// no function type has a Show instance regardless of its arg/result.
    ///
    /// A leftover constraint mentioning a variable that this binding is
    /// genuinely polymorphic over (i.e. in its caller-visible type) is left
    /// for the caller to discharge. A variable that is fixed by how some
    /// value-level binder (parameter, let/where/lambda binding) is used is
    /// likewise determined, even when it does not appear in the function's own
    /// type. Only a variable that is neither — nothing in the definition or
    /// its callers can ever fix it — makes the constraint ambiguous, so it is
    /// rejected rather than silently dropped (matching Haskell 2010 / GHC).
    /// This function's own signature-quantified variables (a leftover
    /// constraint over one of these must be discharged by the declared
    /// context) versus variables determined by a local binder.
    ///
    /// `determined` is decided HERE and only here: it is the free variables
    /// of the binding's final type, after every clause's unification. By
    /// then a variable a use fixes has been substituted away (it is not
    /// free in the wanted), a variable the caller fixes is free in the
    /// type, and anything else is free in a wanted alone — nothing later
    /// (no caller, no monomorphization) will ever bind it. That holds for
    /// every class, the monad hierarchy included: IO is not a default for
    /// an undetermined monad variable, it is what do-notation's `>>=`
    /// unifies the variable with when the statements are IO actions.
    fn discharge_wanted_constraints(
        &mut self,
        name: &str,
        span: Span,
        final_ty: &Ty,
        declared_cvars: &[(String, TyVar)],
        overall_subst: &Subst,
        demote: &HashMap<u32, Ty>,
        renames: &HashMap<String, String>,
    ) {
        let type_vars = final_ty.free_vars();
        // A set, not a Vec: with one binder per statement (a long do-block of
        // `let`s), the membership probes below are per-wanted-constraint ×
        // per-binder, and Vec::contains made that quadratic.
        // Only the binding's own type determines a variable. A variable that
        // is free merely in some local binder's type (`let d = hmFromList
        // [(1, "x")]` — the key type of `d`) is NOT determined by that: at
        // the end of this binding nothing will ever fix it, so a class
        // constraint on it is ambiguous exactly as GHC says. (Binder types
        // used to count, which let such programs through with an unresolved
        // type: the literal compiled to a raw Lua number and `show d`
        // reached the type-erased runtime show, printing `()`.) A variable
        // a use DOES fix has been substituted away and is not free here.
        let determined: HashSet<TyVar> = type_vars.iter().cloned().collect();
        // One unsolved constraint is reported once per definition, at its
        // first use in the source, however many uses raise it (`3 + 4` at
        // `IO ()` wants `Num (IO ())` of both literals and of the `+`;
        // GHC solves the later wanteds from the first and reports that
        // one). The errors pushed below are found again by class and type.
        let mut reported: HashMap<(String, String), usize> = HashMap::new();
        // The empty cases whose scrutinee type was still open where they
        // stood (`check_case`): the binding is solved now, so the type is
        // either known or one nothing will ever fix — and a value of an
        // unknown type may be any value.
        for (sty, use_span) in std::mem::take(&mut self.empty_cases) {
            let rty = sty.apply_subst(&overall_subst).demote_skolems(&demote);
            let missing = self.empty_case_witnesses(&rty);
            if !missing.is_empty() {
                self.report_missing_patterns(
                    &format!("case expression in {}", self.def_named(name)),
                    self.def_context(name),
                    &missing,
                    Some(use_span.unwrap_or(span)),
                );
            }
        }
        for Wanted { class, ty: cty, span: use_span, givens } in std::mem::take(&mut self.wanted) {
            // The constraint at its final type, as the matches it stands
            // in read it, with what they give it in force for the
            // judgement below (`judge_under`).
            let rty = self.judge_under(&cty, givens.as_deref(), overall_subst, demote, renames);
            // The statement the constraint arose in, when one is known; the
            // binding's own span otherwise (a clause head, a signature).
            let span = use_span.unwrap_or(span);
            if !self.has_instance(&class, &rty) {
                if self.already_reported(&mut reported, "no instance", &class, &rty, span) {
                    continue;
                }
                // When the failure is an instance whose declared context is
                // unsatisfied, say WHICH context constraint failed and at
                // what type — "No instance for 'Show (Tree Blob)'" alone
                // hides that the real gap is 'Show Blob'.
                let ctx_note = self.context_failure_note(&class, &rty);
                let fail_note = monad_fail_note(&class);
                let from_match = self.match_given_note(
                    &class, &format!("{} {}", class, paren_ty(&rty)));
                self.push_error_span(
                    DiagnosticKind::NoInstance { class, ty: rty },
                    self.def_context(name),
                    span,
                );
                if let Some(diag) = self.errors.last_mut() {
                    diag.notes.extend(ctx_note);
                    diag.notes.extend(fail_note);
                    diag.notes.extend(from_match);
                }
            } else if {
                // The variables the constraint still asks something of once
                // reduced through the instances — GHC's residual: `Show
                // [a]` asks `Show a`, `Show (Proxy a)` over a `Proxy`
                // whose instance has no context asks nothing, and is
                // decided whatever `a` turns out to be (`print Proxy`).
                let mut needed: HashSet<TyVar> = HashSet::new();
                self.collect_constraint_bound_vars(&class, &rty, &mut needed);
                needed.iter().any(|v| !determined.contains(v))
            } {
                // A variable nothing determines: no instance can ever be chosen.
                // The monad-hierarchy classes take this path like every
                // other class. They used to be skipped here on the ground
                // that an unresolved monad variable "is IO by construction":
                // that was true of nothing — a do-block's `>>=` binds its
                // monad to the statements' types, `when`/`mapM_` bind
                // theirs through their arguments, and a let-bound `return
                // 3` nobody uses is exactly the ambiguity GHC reports —
                // while the skip also silenced the missing-context branch
                // below, so `bump :: m Int -> m Int; bump x = x >>= …`
                // typechecked with no `Monad m` in its signature (T10).
                if self.already_reported(&mut reported, "ambiguous", &class, &rty, span) {
                    continue;
                }
                self.push_error_span(
                    DiagnosticKind::AmbiguousType { class, ty: rty },
                    self.def_context(name),
                    span,
                );
            } else {
                // Every variable is determined. A constraint that bottoms out at
                // one of this function's signature-quantified variables needs
                // evidence: a bare rigid variable has no instance, so the
                // declared context (or a superclass of it) must provide the
                // class. If it does not, reject and point at the missing
                // constraint — the reachable-but-unconstrained case GHC rejects.
                //
                // A constraint that bottoms out at a STUCK leaf — an
                // unreduced type-family application, a type variable
                // applied to arguments — has no instance to be solved by
                // either, and the same remedy: the declared context must
                // hold it at that very type (`Show (F a) =>`), which hands
                // it to the caller, at whose type the application reduces.
                // Otherwise it is GHC's unsolved wanted, "No instance for
                // (Show (F a))". Accepting it here (as this did while the
                // leaf was merely "deferred") sent a method use at a type
                // nothing can ever resolve to the monomorphizer.
                let mut leaves: Vec<(String, Ty)> = Vec::new();
                self.stuck_leaves(&class, &rty, &mut leaves);
                for (lc, lty) in leaves {
                    let leaf_vars = lty.free_vars();
                    // The leaf under the SOURCE spelling of the signature's
                    // variables (they carry freshened names here, as in the
                    // missing-context report below).
                    let mut shown = lty.clone();
                    for v in &leaf_vars {
                        let source = renames.iter()
                            .find(|(_, fresh)| fresh.as_str() == v.name)
                            .map(|(src, _)| src)
                            .or_else(|| self.instance_var_spelling.get(&v.name));
                        if let Some(src) = source {
                            shown = shown.apply_subst(&Subst::singleton(
                                v.clone(),
                                Ty::Var(TyVar { name: src.clone(), id: v.id }),
                            ));
                        }
                    }
                    let why = self.stuck_leaf_note(&shown);
                    // The constraint can be handed to the caller when it
                    // is about the signature's own variables — of a
                    // function: an instance method has no signature of its
                    // own to add to (its context is the instance's, which
                    // holds constraints on the head's type variables only).
                    let is_instance_method = crate::ast::minted_parts(name).1.is_some();
                    let remedy = (!is_instance_method
                        && !leaf_vars.is_empty()
                        && leaf_vars.iter().all(|v| type_vars.contains(v)))
                        .then(|| {
                            format!(
                                "if '{name}' is meant to work at every type its signature allows, \
                                 add '{lc} {}' to the context of its signature: the constraint is \
                                 then the caller's to provide, at the type the caller picks. GHC \
                                 reports this too (\"No instance for ({lc} {}) arising from …\")",
                                crate::types::paren_ty(&shown), crate::types::paren_ty(&shown),
                            )
                        });
                    if self.already_reported(&mut reported, "stuck", &lc, &shown, span) {
                        continue;
                    }
                    let lc_shown = (lc.clone(), shown.clone());
                    self.push_error_span(
                        DiagnosticKind::NoInstance { class: lc, ty: shown },
                        self.def_context(name),
                        span,
                    );
                    let wanted_shown = format!("{} {}", lc_shown.0, paren_ty(&lc_shown.1));
                    let from_context = self.given_context_note(&lc_shown.0, &wanted_shown);
                    let from_match = self.match_given_note(&lc_shown.0, &wanted_shown);
                    if let Some(diag) = self.errors.last_mut() {
                        diag.notes.push(why);
                        diag.notes.extend(from_context);
                        diag.notes.extend(from_match);
                        diag.notes.extend(remedy);
                    }
                }
                let mut required: Vec<(String, TyVar)> = Vec::new();
                self.collect_required_var_constraints(&class, &rty, &mut required);
                for (rc, v) in required {
                    if !type_vars.contains(&v) { continue; }
                    // Provided if some declared constraint, resolved through the
                    // clause substitution, lands on the same variable with a class
                    // that satisfies `rc` (directly or via a superclass).
                    let provided = declared_cvars.iter().any(|(dc, dv)| {
                        self.class_satisfies(dc, &rc)
                            && Ty::Var(dv.clone()).apply_subst(&overall_subst)
                                // The clause substitution may have bound this
                                // declared variable to its body skolem; demote it
                                // back so it matches the (already demoted) `v`.
                                .demote_skolems(&demote)
                                .free_vars().contains(&v)
                    });
                    if !provided {
                        // Report the variable under the SOURCE spelling the
                        // signature wrote: `v` carries the freshened name
                        // (`<source><id>`), and the display fallback's
                        // digit-trim mangles user names that themselves end
                        // in digits (`t1` freshens to `t1519`, trims to
                        // `t`). The freshening map inverts exactly.
                        let shown = renames.iter()
                            .find(|(_, fresh)| fresh.as_str() == v.name)
                            .map(|(src, _)| TyVar { name: src.clone(), id: v.id })
                            // An instance's variable (alpha-renamed by
                            // `check_instance`, so not in the freshening
                            // map) under the name the instance head
                            // gives it.
                            .or_else(|| self.instance_var_spelling.get(&v.name)
                                .map(|src| TyVar { name: src.clone(), id: v.id }))
                            .unwrap_or_else(|| {
                                // Not in the freshening map (already fresh
                                // in the signature): strip the appended id
                                // digits here, where the name is KNOWN to
                                // be freshened. The display prints verbatim.
                                let stem = v.stem();
                                let name = if stem.is_empty() { "a" } else { stem };
                                TyVar { name: name.to_string(), id: v.id }
                            });
                        let fail_note = monad_fail_note(&rc);
                        // The missing `Eq` is an integer literal pattern's
                        // comparison when such a pattern was checked at
                        // this variable.
                        let lit_pat_note = (rc == "Eq" && self.lit_pat_eq_wanted.iter().any(|t| {
                            t.apply_subst(&overall_subst).demote_skolems(&demote).free_vars().contains(&v)
                        })).then(|| literal_pattern_eq_note(&shown.name));
                        if self.already_reported(
                            &mut reported, "missing context", &rc, &Ty::Var(shown.clone()), span,
                        ) {
                            continue;
                        }
                        let from_context = self.given_context_note(
                            &rc, &format!("{} {}", rc, shown.name));
                        let from_match = self.match_given_note(
                            &rc, &format!("{} {}", rc, shown.name));
                        self.push_error_span(
                            DiagnosticKind::MissingContextConstraint { class: rc, ty: Ty::Var(shown) },
                            self.def_context(name),
                            span,
                        );
                        if let Some(diag) = self.errors.last_mut() {
                            diag.notes.extend(fail_note);
                            diag.notes.extend(lit_pat_note);
                            diag.notes.extend(from_context);
                            diag.notes.extend(from_match);
                        }
                    }
                }
            }
        }
        self.local_givens.clear();
        self.local_givens_shown.clear();
    }

    /// Haskell 2010 / GHC numeric defaulting for this binding.
    ///
    /// Considers each type variable that occurs in a leftover wanted constraint
    /// (after `subst`). A variable is a defaulting candidate when, GHC-style,
    /// every constraint on it has the bare variable as its head (`C v`, not
    /// `C (f v)`), every such class is a *standard* class, at least one is a
    /// numeric class, and the variable does NOT appear in this binding's own
    /// (signature) type — i.e. it is ambiguous, resolvable only by defaulting.
    /// For each candidate the default types are tried in order — `Integer`,
    /// then `Number` (GHC's `Double`) — and the first that satisfies every
    /// constraint on the variable is chosen. Returns the substitution to fold
    /// into `overall_subst`.
    /// The type variables of the pending wanted constraints that nothing
    /// determines AND that no constraint needs anything of, each mapped to
    /// the unit type. "Needs" is the residual rule the ambiguity check
    /// uses (`collect_constraint_bound_vars`): a variable a constraint
    /// reduces to (`Show [a]` needs `Show a`) or is stuck on is left
    /// alone and reported ambiguous; one that only occurs under instances
    /// whose contexts do not mention it has no bearing on which instance
    /// is used. A constraint that has no instance at all is left as
    /// written, for its report to name the type the program has. A
    /// variable applied to arguments is left too: it stands for a type
    /// constructor, which the unit type is not.
    fn compute_unconstrained_defaults(&self, fresh_ty: &Ty, subst: &Subst) -> Subst {
        fn applied_vars(ty: &Ty, out: &mut HashSet<TyVar>) {
            match ty {
                Ty::App(f, a) => {
                    if let Ty::Var(v) = f.as_ref() {
                        out.insert(v.clone());
                    }
                    applied_vars(f, out);
                    applied_vars(a, out);
                }
                Ty::Arrow(a, b, _) => { applied_vars(a, out); applied_vars(b, out); }
                Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) => applied_vars(a, out),
                Ty::Tuple(es) => es.iter().for_each(|e| applied_vars(e, out)),
                Ty::Var(_) | Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => {}
            }
        }
        let mut mentioned: HashSet<TyVar> = HashSet::new();
        let mut kept: HashSet<TyVar> = HashSet::new();
        for Wanted { class, ty: cty, .. } in &self.wanted {
            let rty = cty.apply_subst(subst);
            let fvs = rty.free_vars();
            if fvs.is_empty() { continue; }
            if !self.has_instance(class, &rty) {
                kept.extend(fvs);
                continue;
            }
            self.collect_constraint_bound_vars(class, &rty, &mut kept);
            applied_vars(&rty, &mut kept);
            mentioned.extend(fvs);
        }
        kept.extend(fresh_ty.apply_subst(subst).free_vars());
        kept.extend(self.equality_bound_vars(subst));
        let out: HashMap<TyVar, Ty> = mentioned.into_iter()
            .filter(|v| !kept.contains(v))
            .map(|v| (v, Ty::Unit))
            .collect();
        Subst::from_map(out)
    }

    fn compute_numeric_defaults(&self, fresh_ty: &Ty, subst: &Subst) -> Subst {
        // GHC reduces each wanted constraint to head-normal form — per-variable
        // pieces `C v` — before defaulting: `Eq [(a, b)]` becomes `Eq a` and
        // `Eq b`, so `a` and `b` each default independently. `collect_required_
        // var_constraints` performs exactly that structural reduction (the same
        // one `has_instance` uses). A free variable a constraint cannot push all
        // the way down to (a non-structural head with no matching context) is
        // "blocked": it is entangled in a constraint we cannot simplify, so —
        // matching GHC — it is not defaulted.
        struct VarInfo {
            // Residual per-variable classes (GHC's HNF), for the standard/numeric
            // eligibility test.
            classes: Vec<String>,
            // Every original constraint in which the variable is free, used to
            // verify a candidate default actually satisfies the WHOLE constraint
            // (e.g. `Show (a -> a -> a)` — reducible to no residual, yet never
            // satisfiable — must veto defaulting `a`).
            full: Vec<(String, Ty)>,
        }
        let mut groups: HashMap<TyVar, VarInfo> = HashMap::new();
        for Wanted { class, ty: cty, .. } in &self.wanted {
            let rty = cty.apply_subst(subst);
            let fvs = rty.free_vars();
            if fvs.is_empty() { continue; }
            for v in &fvs {
                let e = groups.entry(v.clone()).or_insert(VarInfo { classes: Vec::new(), full: Vec::new() });
                e.full.push((class.clone(), rty.clone()));
            }
            // Reduce to the residual per-variable class constraints (GHC's HNF).
            // A structural constraint with no residual on a variable (e.g.
            // `Monoid [a]`, whose instance needs nothing of `a`) contributes no
            // class — it neither constrains nor blocks that variable's default.
            let mut reduced: Vec<(String, TyVar)> = Vec::new();
            self.collect_required_var_constraints(class, &rty, &mut reduced);
            for (rc, rv) in reduced {
                let e = groups.entry(rv).or_insert(VarInfo { classes: Vec::new(), full: Vec::new() });
                if !e.classes.contains(&rc) { e.classes.push(rc); }
            }
        }

        let sig_vars = fresh_ty.apply_subst(subst).free_vars();
        // A variable an unsolved equality mentions is not defaulted
        // (`equality_bound_vars`).
        let equality_bound = self.equality_bound_vars(subst);
        // Accumulate the chosen defaults as a plain map. Each candidate
        // variable is a distinct map key and every image is a ground default
        // type (`Int`/`Number`), so folding candidates in with `merge` (as
        // this used to) can never rewrite or conflict with an earlier
        // binding — but it re-walked the whole accumulated substitution per
        // candidate, which was quadratic in the number of defaulted
        // literals. Direct insertion builds the identical substitution.
        let mut out: HashMap<TyVar, Ty> = HashMap::new();
        for (v, info) in &groups {
            // A variable that survives in the binding's own type is genuinely
            // polymorphic — the caller (or its declared context) discharges it.
            if sig_vars.contains(v) || equality_bound.contains(v) { continue; }
            // All residual classes standard, at least one numeric (GHC's rule).
            // A user (non-standard) class on the variable blocks defaulting
            // exactly as in GHC — such a use is genuinely ambiguous.
            if !info.classes.iter().all(|c| Self::is_standard_class(c)) { continue; }
            if !info.classes.iter().any(|c| Self::is_numeric_class(c)) { continue; }
            // Try the default types in order; pick the first for which EVERY
            // original constraint on the variable has an instance. mata-ll
            // deviation: a HASHMAP KEY literal (`hmFromList [(1, "x")]`,
            // the variable carries `Hashable`) defaults to Int. GHC's
            // Data.Map twin needs `Ord`, a standard class, and defaults the
            // key to Integer; mata-ll's Hashable has no Integer instance
            // (Integer keys are rejected by design), and treating Hashable
            // as non-standard made every unannotated literal key an
            // ambiguity error. Int is the type such a key has always had at
            // runtime (see HASKDIFF, "HashMap").
            let hashable = info.classes.iter().any(|c| c == "Hashable");
            let candidates: &[&str] = if hashable { &["Int", "Integer", "Number"] } else { &["Integer", "Number"] };
            for cand in candidates {
                let ct = Ty::Con((*cand).to_string());
                let sub = Subst::singleton(v.clone(), ct.clone());
                if info.full.iter().all(|(class, fty)| self.has_instance(class, &fty.apply_subst(&sub))) {
                    out.insert(v.clone(), ct);
                    break;
                }
            }
        }
        Subst::from_map(out)
    }

    fn is_numeric_class(c: &str) -> bool {
        matches!(c, "Num" | "Real" | "Integral" | "Fractional" | "RealFrac" | "Floating" | "RealFloat")
    }

    fn is_standard_class(c: &str) -> bool {
        Self::is_numeric_class(c)
            || matches!(c, "Eq" | "Ord" | "Show" | "Read" | "Enum" | "Bounded")
            // mata-ll's marker class for map keys (see compute_numeric_defaults).
            || c == "Hashable"
    }

    /// One equation of a definition, as the binding `ctx` names
    /// (`ctx_stack`'s bottom while it is checked).
    pub(super) fn check_clause(&mut self, clause: &Clause, fun_ty: &Ty, sig_skolems: &HashMap<TyVar, Ty>, ctx: &str) -> Result<(TClause, Subst), DiagnosticKind> {
        // Start each clause with no recorded error position (`error_span`):
        // an error raised while checking this clause records where it is,
        // and the caller reports it there.
        self.error_span = None;
        self.error_ctx = None;
        self.error_notes.clear();
        let outer_stack = std::mem::take(&mut self.ctx_stack);
        let outer_span = self.clause_span.replace(clause.span);
        let r = self.in_binding(Some(ctx.to_string()), |ck| {
            ck.check_clause_in(clause, fun_ty, sig_skolems, ctx)
        });
        self.ctx_stack = outer_stack;
        self.clause_span = outer_span;
        r
    }

    fn check_clause_in(&mut self, clause: &Clause, fun_ty: &Ty, sig_skolems: &HashMap<TyVar, Ty>, ctx: &str) -> Result<(TClause, Subst), DiagnosticKind> {
        let mut local_env = self.env.clone();
        // Every signature variable is RIGID for the whole clause, patterns
        // included: the substitution starts as the skolemization itself, so
        // the patterns are checked against `G sk_a -> sk_a -> String`, not
        // against flexible variables a pattern could bind. That is what
        // makes a GADT constructor pattern on a signature type go through
        // `unify_refining` and come back as a GIVEN of this clause (`a ~
        // Int` for `describe GI x`), exactly as in a case alternative:
        // applied to the clause's view of the environment and its result
        // type below, then forgotten. GHC's rule — the equality scopes over
        // the clause's right-hand side and nothing else. With the variable
        // flexible at pattern time (the earlier design) the refinement was
        // an ordinary binding `a := Int` that outlived the clause: it
        // narrowed the function's type to `G Int -> Int -> String` when the
        // refining clause came first, and another clause's `Show a` was
        // then over a variable the function's type no longer mentioned
        // and was rejected as ambiguous (T17). It also let a non-GADT
        // pattern narrow a signature variable at all (`f :: a -> Int; f
        // (Just _) = 1` was accepted; GHC: "'a' is a rigid type variable").
        // `check_function` demotes the skolems back once every clause has
        // been checked.
        let mut subst = Subst::from_map(sig_skolems.clone());
        let mut remaining_ty = fun_ty.apply_subst(&subst);
        let mut tpatterns = Vec::new();
        // Existential skolems minted anywhere in this clause (argument
        // patterns or nested matches in the body) must not survive into the
        // function's own type; snapshot to know which ones are ours.
        let skolems_before = self.pattern_skolems.len();
        // The GADT givens the argument patterns introduce: a signature
        // index refined by a constructor pattern (`a ~ Int` above), or an
        // existential unpacked by an enclosing pattern and refined by a
        // nested one (`f (Some (I n))` for `Some :: E a -> Some` proves
        // that `a ~ Int` for this clause). A later pattern sees the earlier
        // ones' givens in its expected type (`f :: a -> G a -> String; f x
        // GI` binds `x` at `a`, which the body then reads as Int through
        // the refined environment).
        let mut givens = SkolemMap::new();
        let pat_mark = self.pat_givens.len();

        for pattern in &clause.patterns {
            match &remaining_ty {
                Ty::Arrow(arg_ty, ret_ty, _) => {
                    let arg_ty = arg_ty.apply_subst(&subst).demote_skolems(&givens);
                    let (tp, pat_subst, g) = self.check_pattern(pattern, &arg_ty, &mut local_env)?;
                    subst = subst.compose(&pat_subst);
                    Self::extend_givens(&mut givens, g);
                    remaining_ty = *ret_ty.clone();
                    tpatterns.push(tp);
                }
                // check_function has already matched the pattern count against
                // the declared type's arrows; this is reached only when an
                // arrow is hidden behind a type family application that did
                // not reduce to a function type.
                _ => return Err(DiagnosticKind::Other(format!(
                    "The equation for '{}' has {} argument{}, but after {} the remaining \
                     type '{}' is not a function type",
                    self.current_fn.as_deref().unwrap_or("?"),
                    clause.patterns.len(),
                    if clause.patterns.len() == 1 { "" } else { "s" },
                    match tpatterns.len() { 1 => "one".to_string(), k => k.to_string() },
                    remaining_ty.apply_subst(&subst),
                ))),
            }
        }

        // The body sees the clause's refinements: the environment (the
        // parameters bound at signature-variable types) and the expected
        // return type read each refined index as the concrete type the
        // pattern proved; every other signature variable stays its rigid
        // skolem, so the body cannot narrow it — the soundness check.
        if !givens.is_empty() {
            local_env = local_env.refined(&givens);
        }
        let expected_ret = remaining_ty.apply_subst(&subst).demote_skolems(&givens);
        // What the patterns give — the refinements, and the contexts of
        // the constructors they match — holds for everything the clause's
        // right-hand side contains, its where-bindings, guards and body:
        // every class constraint raised there and every equality deferred
        // there carries it (`Wanted::givens`, `WantedEq::givens`).
        self.in_region(&givens, pat_mark, |ck| ck.check_clause_rhs(
            clause, fun_ty, ctx, local_env, subst, expected_ret, tpatterns, skolems_before))
    }

    /// The right-hand side of one equation — where-bindings, guards, body
    /// — in the environment its patterns made (`check_clause_in`).
    #[allow(clippy::too_many_arguments)]
    fn check_clause_rhs(
        &mut self,
        clause: &Clause,
        fun_ty: &Ty,
        ctx: &str,
        mut local_env: TypeEnv,
        mut subst: Subst,
        expected_ret: Ty,
        tpatterns: Vec<TPattern>,
        skolems_before: usize,
    ) -> Result<(TClause, Subst), DiagnosticKind> {

        // The where group, checked as a declaration group is (Haskell 2010
        // §4.5): every name is registered first — a binding with a
        // signature (C6) at its DECLARED scheme, the others at a fresh
        // monomorphic type, so the group is mutually recursive — and the
        // bindings are then checked in dependency order, each unit
        // generalized before the units that use it are checked
        // (`open_local_group`, `close_local_unit`; the same procedure as a
        // `let` group's, `infer_let_group`). Shadowed outer schemes are
        // saved: generalization is over the OUTER environment.
        let where_patterns = pattern_binding_spans(&clause.where_binds);
        let (first_of, slot_of) = local_slots(&clause.where_binds);
        let mut where_sigs: Vec<Option<LocalSig>> = Vec::with_capacity(first_of.len());
        let mut where_reg_tys: Vec<Ty> = Vec::with_capacity(first_of.len());
        // The bindings whose definition failed: each is the marker at its
        // uses (`recover`), so nothing that uses one is reported for it. A
        // binding whose signature could not be read has no type to be
        // used at: it is the marker, like one whose body failed.
        let mut where_failed: Vec<bool> = Vec::with_capacity(first_of.len());
        for &first in &first_of {
            let ld = &clause.where_binds[first];
            let sig_errors = self.errors.len();
            let sig = match self.local_sig(ld) {
                Ok(sig) => sig,
                Err(e) => {
                    // At the signature line.
                    let at = self.error_at(ld.sig_span.or(ld.span).unwrap_or(clause.span));
                    self.push_error_span(e, where_binding_context(ld, ctx), at);
                    None
                }
            };
            where_failed.push(self.errors.len() > sig_errors);
            let reg_ty = if let Some(sig) = &sig {
                sig.ty.clone()
            } else if ld.patterns.is_empty() {
                self.fresh_var("_wh")
            } else {
                // Local function: assign a fresh type for each parameter + return
                let mut fn_ty = self.fresh_var("_wr");
                for _ in &ld.patterns {
                    let param_ty = self.fresh_var("_wp");
                    fn_ty = Ty::arrow(param_ty, fn_ty);
                }
                fn_ty
            };
            where_reg_tys.push(reg_ty);
            where_sigs.push(sig);
        }
        let mut group = self.open_local_group(
            &clause.where_binds, &mut local_env, where_sigs, where_reg_tys, where_failed);
        let where_group: Vec<String> = group.groups.names.clone();

        // A19: the where-bindings are checked BEFORE the clause body — they
        // used to be checked after it, so the body's uses drove their types
        // through the shared monomorphic variable and a polymorphic helper
        // used at two types could not exist. The typed bindings are kept
        // in the order the program wrote them: the dependency order is the
        // order of TYPING only, and what is emitted, and when a binding is
        // evaluated, does not depend on it.
        let mut twhere: Vec<Option<TLocalDef>> = clause.where_binds.iter().map(|_| None).collect();
        for unit in 0..group.groups.units.len() {
            self.enter_local_unit(&mut group, unit, &mut local_env, &subst);
            let slots = group.groups.units[unit].slots.clone();
            for (idx, ld) in clause.where_binds.iter().enumerate() {
                let slot = slot_of[ld.name.as_str()];
                if !slots.contains(&slot) {
                    continue;
                }
                let errors_before = self.errors.len();
                let sig = group.sigs[slot].as_ref();
                let tdef = self.in_binding(local_binding_frame(ld, LocalGroup::Where, &where_patterns), |ck| {
                    ck.check_where_binding(
                        ld, sig, fun_ty, &where_group, clause.span, ctx, &local_env, &mut subst,
                    )
                })?;
                if self.errors.len() > errors_before {
                    group.failed[slot] = true;
                }
                twhere[idx] = Some(tdef);
            }
            // Generalize the unit over the outer environment
            // (`close_local_unit`).
            for (slot, scheme) in self.close_local_unit(&mut group, unit, &mut local_env, &subst) {
                for (idx, ld) in clause.where_binds.iter().enumerate() {
                    if slot_of[ld.name.as_str()] == slot && let Some(tdef) = &mut twhere[idx] {
                        tdef.scheme = scheme.clone();
                    }
                }
            }
        }
        self.end_local_group(&group);
        let twhere: Vec<TLocalDef> = twhere.into_iter().flatten().collect();
        self.local_function_coverage(&clause.where_binds, LocalGroup::Where, &where_patterns, |last| {
            group.reg_tys[slot_of[clause.where_binds[last].name.as_str()]].apply_subst(&subst)
        });

        let mut tguards = Vec::new();
        let tbody;

        // The body/guards exclusion is a producer-side convention the type
        // does not enforce; a violating clause would silently DROP its
        // guards below (the dispatch keys on the body). Fail loudly at the
        // boundary instead.
        debug_assert!(
            clause.guards.is_empty() == clause.body.is_some(),
            "clause for '{}' violates the body/guards exclusion              (guards: {}, body: {})",
            ctx,
            clause.guards.len(),
            if clause.body.is_some() { "Some" } else { "None" },
        );
        if clause.body.is_none() {
            for guard in &clause.guards {
                // Check the condition and body against the environment with the
                // accumulated substitution applied, so a binding used in both the
                // condition and the body (e.g. a `where` value under `| p x = … x`)
                // keeps a single, consistent instantiation. Without this the two
                // uses instantiate independently and one side's resolution is lost
                // when the substitutions compose, leaving a type variable — and any
                // class constraint on it — spuriously unresolved.
                let cond_env = local_env.applied(&subst);
                let (tcond, cond_ty, s1) = self.infer_expr(&guard.condition, &cond_env)?;
                let s2 = self.unify_at(&cond_ty.apply_subst(&s1), &Ty::Con("Bool".into()), guard.condition.fault())?;
                let combined = s1.compose(&s2);
                subst = subst.compose(&combined);
                let body_env = local_env.applied(&subst);
                let ret = expected_ret.apply_subst(&subst);
                let (tbody_g, body_s) = self.check_expr_typed(&guard.body, &ret, &body_env)?;
                subst = subst.compose(&body_s);
                tguards.push(TGuard { condition: tcond, body: tbody_g });
            }
            tbody = None;
        } else {
            let body_env = local_env.applied(&subst);
            let ret = expected_ret.apply_subst(&subst);
            let body = clause.body.as_ref()
                .expect("checked is_none above");
            let (tb, body_s) = self.check_expr_typed(body, &ret, &body_env)?;
            subst = subst.compose(&body_s);
            tbody = Some(tb);
        }

        // An existential skolem unpacked by this clause (in an argument
        // pattern or a nested match) must not appear in the function's own
        // type: the function type is what callers see, and the hidden type
        // must stay hidden. This catches both the direct leak (`unFoo (Foo
        // x) = x` — the return type IS the skolem) and the indirect one
        // through a parameter (`f g s = case s of Foo x -> g x` — g's type
        // becomes `skolem -> r`).
        self.check_existential_escape(&fun_ty.apply_subst(&subst), skolems_before)?;

        // Apply the accumulated substitution to the entire clause,
        // keeping the source clause's location so downstream passes (the
        // monomorphizer) can locate their diagnostics.
        let raw_clause = TClause {
            patterns: tpatterns,
            guards: tguards,
            body: tbody,
            where_binds: twhere,
            span: Some(clause.span),
        };
        Ok((raw_clause.apply_subst(&subst), subst))
    }

    /// Check one `where` binding of a clause: a simple value binding
    /// (`where x = expr`, zero parameters) or a local function
    /// (`where go acc [] = …`). One flow serves both — the value case is the
    /// zero-parameter instance (its pattern loop is empty and `where_subst`
    /// ends up being exactly the body's substitution).
    ///
    /// Error recovery: on a failed body (or pattern) the error is recorded
    /// and checking continues with a placeholder — the error makes
    /// compilation fail before codegen, and carrying on lets one pass report
    /// errors in later patterns and bindings too. Only the function case's
    /// existential-escape check propagates an error (`Err`) out to the
    /// clause.
    ///
    /// Beyond arity, the two original code paths differed in two deliberate,
    /// PRESERVED ways (parameterized on `is_function` below; do not
    /// normalize them without re-verifying compiled output):
    /// 1. the pre-registered type is looked up in the substituted env
    ///    snapshot (`env`) for a value binding but in the raw `local_env`
    ///    for a function — both sides of the unification then apply the full
    ///    accumulated substitution;
    /// 2. a function binding resolves its inferred type and its emitted
    ///    patterns/body through its own `where_subst` eagerly, while a value
    ///    binding leaves its body raw for the clause-level
    ///    `raw_clause.apply_subst(&subst)` to resolve.
    #[allow(clippy::too_many_arguments)]
    fn check_where_binding(
        &mut self,
        ld: &LocalDef,
        sig: Option<&LocalSig>,
        fun_ty: &Ty,
        group: &[String],
        clause_span: Span,
        ctx: &str,
        local_env: &TypeEnv,
        subst: &mut Subst,
    ) -> Result<TLocalDef, DiagnosticKind> {
        let is_function = !ld.patterns.is_empty();
        // Where an error about the binding as a whole is reported, and one
        // inside it that no expression or pattern locates: the binding's
        // own equation (a compiler-written binding has none and falls back
        // to the clause).
        let binding_span = ld.span.unwrap_or(clause_span);
        // Infer against the env with the accumulated substitution applied,
        // so a sibling where-binding already checked in this group (e.g.
        // `f` in `add10 = f 10`) is seen at its RESOLVED type rather than
        // its still-fresh pre-registered variable. Without this the use's
        // unifications land on a stale variable and never propagate back to
        // this binding's literals, leaving them unresolved for the
        // monomorphizer to default (now to Integer) — the `let` group path
        // already applies the substitution between bindings.
        let mut env = local_env.applied(subst);

        let mut param_tys = Vec::new();
        let mut tpatterns = Vec::new();
        let mut where_subst = Subst::empty();
        // A where-function's patterns can unpack an existential too; its
        // skolems must not survive into the function's own type (checked
        // below, once that type is assembled).
        let where_skolems_before = self.pattern_skolems.len();
        let pat_mark = self.pat_givens.len();
        for pat in &ld.patterns {
            let param_ty = self.fresh_var("_w");
            // On failure, record the error and continue with a wildcard
            // placeholder (see the recovery note in the doc comment).
            // (No equalities: a fresh parameter variable has no skolem to
            // refine. The contexts of the constructors matched are given
            // to the body below.)
            let (tp, ps, _) = self.check_pattern(pat, &param_ty, env.to_mut()).unwrap_or_else(|e| {
                let at = self.error_at(binding_span);
                self.push_error_span(
                    e,
                    format!("a pattern of the where-binding '{}' ({})", ld.name, ctx),
                    at,
                );
                (TPattern::Wildcard, Subst::empty(), SkolemMap::new())
            });
            where_subst = where_subst.compose(&ps);
            param_tys.push(param_ty.apply_subst(&where_subst));
            tpatterns.push(tp);
        }

        // A mistake inside the body has been reported where it is and the
        // failed expression stands for the marker (`recover`); the binding
        // then has no type of its own to check against a signature or its
        // uses — it is the marker too (`check_clause` gives it the marker
        // scheme).
        let errors_before = self.errors.len();
        let mark = self.pending_mark();
        // Where the constraints the body raises begin (`check_local_sig`
        // solves those about the signature's variables).
        let wanted_mark = self.wanted.len();
        // (The variables the binding's signature binds with a written
        // `forall` scope over its body.)
        let scoped_mark = self.scoped_tyvars.len();
        self.scoped_tyvars.extend(sig.iter().flat_map(|s| s.scoped.iter().cloned()));
        let inferred = self.in_region(&SkolemMap::new(), pat_mark, |ck| ck.infer_expr(&ld.body, &env));
        self.scoped_tyvars.truncate(scoped_mark);
        let (texpr, body_ty, bs) = match inferred {
            Ok(inferred) => inferred,
            Err(e) => {
                let ty = self.recover(e, mark, Some(binding_span));
                (TExpr::new(TExprKind::Var("error".into()), ty.clone()), ty, Subst::empty())
            }
        };
        let mut binding_errored = self.errors.len() > errors_before;
        where_subst = where_subst.compose(&bs);
        // Propagate the binding's unifications to the outer substitution.
        // Without this, the resolutions that fix a where-function's
        // parameter types (and any class-method type variables in its body)
        // are visible only inside the emitted term, leaving those variables
        // spuriously unresolved at the function boundary.
        *subst = subst.compose(&where_subst);

        // Build the inferred type — difference (2): a function binding
        // resolves its pieces through its own `where_subst`; a value
        // binding's body type stays raw (the unification below applies the
        // full accumulated substitution either way).
        let inferred_ty = if is_function {
            let mut fn_ty = body_ty.apply_subst(&where_subst);
            for pty in param_tys.iter().rev() {
                fn_ty = Ty::arrow(pty.apply_subst(&where_subst), fn_ty);
            }
            fn_ty
        } else {
            body_ty
        };

        // A declared type (C6): the body's inferred type is checked
        // RIGIDLY against the signature first — every signature variable a
        // skolem, so `h :: a -> a` with `h y = True` and a body that ties
        // the signature's variable to the enclosing definition are both
        // rejected — and the unifier comes back with the skolems demoted,
        // so the pre-registered unification below is then the identity.
        if let Some(sig) = sig
            && !binding_errored
        {
            match self.check_local_sig(&ld.name, sig, &inferred_ty, subst, local_env, group, Some(fun_ty), wanted_mark) {
                Ok(us) => {
                    *subst = subst.compose(&us);
                    where_subst = where_subst.compose(&us);
                }
                Err(e) => {
                    // About the binding against its signature: at the
                    // binding.
                    let at = self.error_at(binding_span);
                    self.push_error_span(e, where_binding_context(ld, ctx), at);
                    binding_errored = true;
                }
            }
        }

        // Unify with the pre-registered fresh type. That fresh type has
        // absorbed how the clause body USES the binding, so a failure here
        // means the binding's definition doesn't match its use — a real
        // type error that must be reported, not dropped (unless the body
        // already failed above, where a second message about the
        // placeholder would only be noise).
        let pre_registered = if is_function {
            local_env.lookup(&ld.name)
        } else {
            // Difference (1): the value case reads the substituted snapshot.
            env.lookup(&ld.name)
        };
        if let Some(pre_ty) = pre_registered.map(|s| s.ty.apply_subst(subst)) {
            match self.unify(&pre_ty, &inferred_ty.apply_subst(subst)) {
                Ok(us) => *subst = subst.compose(&us),
                Err(e) => if !binding_errored {
                    // The definition against its uses: at the binding.
                    let at = self.error_at(binding_span);
                    self.push_error_span(e, where_binding_context(ld, ctx), at);
                }
            }
        }

        if is_function {
            // A skolem this where-function unpacked must not appear in its
            // own type: the skolem is bound inside the function's match,
            // so a where-fn returning its unpacked existential (`unpack
            // (Foo x) = x`) would let the hidden type escape to its callers
            // — two calls on two different boxes would claim the SAME
            // hidden type, which is false (and, with an Eq-style
            // constrained existential, exploitable). GHC rejects this the
            // same way.
            self.check_existential_escape(
                &inferred_ty.apply_subst(subst), where_skolems_before)?;
        }

        Ok(TLocalDef {
            name: ld.name.clone(),
            patterns: tpatterns.into_iter().map(|p| p.apply_subst(&where_subst)).collect(),
            body: if is_function { texpr.apply_subst(&where_subst) } else { texpr },
            scheme: None,
        })
    }

    /// Infer a `let` / do-`let` binding group: a declaration group
    /// (Haskell 2010 §4.5), mutually recursive, checked in dependency
    /// order and generalized one unit at a time.
    ///
    /// Every name is registered before any body is inferred, so a binding
    /// may reference itself and its siblings (e.g. `fib = [1,1] ++ zipWith
    /// (+) fib (drop 1 fib)`), and a binding is polymorphic for the
    /// bindings that depend on it wherever it stands in the group (`let {
    /// h = (g 1, g True); g = \x -> x }`). The procedure — registration,
    /// the units, their generalization — is the one a `where` group goes
    /// through (`check_clause_rhs`): `open_local_group`,
    /// `enter_local_unit`, `close_local_unit`.
    ///
    /// Returns the typed bindings, the environment extended with the
    /// generalized schemes (for the body / subsequent statements), and the
    /// accumulated substitution. A function binding is its equations as
    /// adjacent `LocalDef`s of one name, each with its parameter patterns
    /// (the binding-group representation shared with where blocks); the
    /// name is registered once and every equation is typed at that one
    /// type (`infer_local_equation`).
    ///
    /// The environment is taken BY VALUE and threaded in place: a long
    /// do-block calls this once per `let` statement, and rebuilding the whole
    /// environment (clone + substitute every scheme in scope) each time made
    /// typechecking quadratic in the number of statements. The caller's
    /// invariant — the incoming environment is already substituted up to the
    /// incoming `subst` (every path composes a substitution into `subst` and
    /// applies it to the live environment at the same time) — lets this
    /// function apply only the NEW substitutions it produces.
    pub(super) fn infer_let_group(
        &mut self,
        binds: &[LocalDef],
        mut env: TypeEnv,
        mut subst: AccSubst,
    ) -> Result<(Vec<TLocalDef>, TypeEnv, AccSubst), DiagnosticKind> {
        // Register every name of the group first, so bindings can see
        // themselves and each other during inference: a binding with a
        // signature (C6) at its declared scheme (a sibling uses it
        // polymorphically from the start; its body is checked rigidly
        // against the signature below), the others at a fresh monomorphic
        // variable. ONE registration per NAME: a multi-equation local
        // function is several adjacent LocalDefs of one name (the
        // binding-group representation shared with where blocks; the
        // parser has grouped and checked them), every equation is typed
        // at the name's one shared variable, and its signature, carried on
        // each equation, is read once. A shadowed outer scheme is saved so
        // it can come back for the generalization step — generalization is
        // over the OUTER environment, which still contains it.
        let let_patterns = pattern_binding_spans(binds);
        let (first_of, slot_of) = local_slots(binds);
        let mut sigs: Vec<Option<LocalSig>> = Vec::with_capacity(first_of.len());
        let mut fresh_tys: Vec<Ty> = Vec::with_capacity(first_of.len());
        // The bindings whose definition failed (by slot): each is the
        // marker at its uses, as a failed where-binding is (`recover`).
        // A mistake in one binding is reported in that binding and the
        // group goes on, so the next binding's mistake is found too.
        let mut unsigned: Vec<bool> = Vec::with_capacity(first_of.len());
        for &first in &first_of {
            let bind = &binds[first];
            // A signature that cannot be read is reported where it stands.
            let sig_errors = self.errors.len();
            let sig = self.in_binding(local_binding_frame(bind, LocalGroup::Let, &let_patterns), |ck| {
                ck.local_sig(bind).inspect_err(|_| ck.blame(bind.sig_span))
            })?;
            // (As for a where binding: no readable signature, no type.)
            unsigned.push(self.errors.len() > sig_errors);
            fresh_tys.push(match &sig {
                Some(sig) => sig.ty.clone(),
                None => self.fresh_var("_let"),
            });
            sigs.push(sig);
        }
        let mut group = self.open_local_group(binds, &mut env, sigs, fresh_tys, unsigned);
        let names: Vec<String> = group.groups.names.clone();

        // The bindings are checked in DEPENDENCY ORDER (Haskell 2010
        // §4.5.1; `groups.rs`): one unit at a time — each equation inferred
        // in the recursive environment and unified with its name's
        // registered type, the environment kept substituted as bindings
        // resolve (`apply_subst_mut` touches only affected schemes) — and
        // the unit is generalized before the units that use it are checked
        // (`close_local_unit`). A function equation's parameter patterns
        // bind over its body alone (`infer_local_equation`). The typed
        // bindings stay in the order the program wrote them.
        let mut tbinds: Vec<Option<TLocalDef>> = binds.iter().map(|_| None).collect();
        for unit in 0..group.groups.units.len() {
            self.enter_local_unit(&mut group, unit, &mut env, &subst);
            let slots = group.groups.units[unit].slots.clone();
            for (idx, bind) in binds.iter().enumerate() {
                let slot = slot_of[bind.name.as_str()];
                if !slots.contains(&slot) {
                    continue;
                }
                let errors_before = self.errors.len();
                let mark = self.pending_mark();
                let wanted_mark = self.wanted.len();
                let checked = self.in_binding(local_binding_frame(bind, LocalGroup::Let, &let_patterns), |ck| {
                    // (The variables the binding's signature binds with a
                    // written `forall` scope over its body.)
                    let scoped_mark = ck.scoped_tyvars.len();
                    ck.scoped_tyvars.extend(group.sigs[slot].iter().flat_map(|s| s.scoped.iter().cloned()));
                    let inferred = if bind.patterns.is_empty() {
                        ck.infer_expr(&bind.body, &env).map(|(te, ty, s)| (te, Vec::new(), ty, s))
                    } else {
                        ck.infer_local_equation(bind, &env)
                    };
                    ck.scoped_tyvars.truncate(scoped_mark);
                    // An error inside the binding that no expression or pattern of
                    // it locates is at the binding.
                    let (te, tpatterns, bind_ty, s) = inferred.inspect_err(|_| ck.blame(bind.span))?;
                    subst.compose_with(&s);
                    env.apply_subst_mut(&s);
                    // A binding with a mistake inside has no type of its own
                    // to hold against its signature or its uses.
                    if ck.errors.len() > errors_before {
                        return Ok(TLocalDef { name: bind.name.clone(), patterns: tpatterns, body: te, scheme: None });
                    }
                    if let Some(sig) = &group.sigs[slot] {
                        // Rigid check against the declared type (see
                        // check_local_sig); the unifier comes back demoted, so the
                        // registered unification below is then the identity.
                        let us = ck.check_local_sig(&bind.name, sig, &bind_ty, &subst, &env, &names, None, wanted_mark)
                            .inspect_err(|_| ck.blame(bind.span))?;
                        subst.compose_with(&us);
                        env.apply_subst_mut(&us);
                    }
                    // The definition against its uses in the group: at the binding.
                    let us = ck.unify_at(&group.reg_tys[slot].apply_subst(&subst), &bind_ty.apply_subst(&subst), bind.span)?;
                    subst.compose_with(&us);
                    env.apply_subst_mut(&us);
                    Ok(TLocalDef { name: bind.name.clone(), patterns: tpatterns, body: te, scheme: None })
                });
                let tdef = match checked {
                    Ok(tdef) => tdef,
                    // Outside the check of a definition there is nobody to go
                    // on for: the error is the caller's to report.
                    Err(e) if self.ctx_stack.is_empty() => return Err(e),
                    Err(e) => {
                        let ty = self.recover(e, mark, bind.span);
                        TLocalDef {
                            name: bind.name.clone(),
                            patterns: Vec::new(),
                            body: TExpr::new(TExprKind::Var("error".into()), ty),
                            scheme: None,
                        }
                    }
                };
                group.failed[slot] |= self.errors.len() > errors_before;
                tbinds[idx] = Some(tdef);
            }
            for (slot, scheme) in self.close_local_unit(&mut group, unit, &mut env, &subst) {
                for (idx, bind) in binds.iter().enumerate() {
                    if slot_of[bind.name.as_str()] == slot && let Some(tdef) = &mut tbinds[idx] {
                        tdef.scheme = scheme.clone();
                    }
                }
            }
        }
        self.end_local_group(&group);
        let tbinds: Vec<TLocalDef> = tbinds.into_iter().flatten().collect();
        self.local_function_coverage(binds, LocalGroup::Let, &let_patterns, |last| {
            group.reg_tys[slot_of[binds[last].name.as_str()]].apply_subst(&subst)
        });

        Ok((tbinds, env, subst))
    }

    /// Register the names of a local declaration group (`where`, `let`,
    /// do-`let`) in `env` and split the group into the units it is
    /// checked in (`groups::Groups`). Per binding — a NAME, in source
    /// order of its first equation (`local_slots`) — the caller hands in
    /// the signature it read, the type the binding is registered at (the
    /// signature's, or fresh variables) and whether reading the signature
    /// failed.
    ///
    /// A binding with a signature is registered at its declared scheme,
    /// context included, so every other binding uses it polymorphically
    /// from the start; one without at its monomorphic type, which is what
    /// the bindings of its own unit see of it until the unit is
    /// generalized (`close_local_unit`). A shadowed outer scheme of the
    /// same name is kept: generalization is over the OUTER environment.
    fn open_local_group(
        &mut self,
        binds: &[LocalDef],
        env: &mut TypeEnv,
        sigs: Vec<Option<LocalSig>>,
        reg_tys: Vec<Ty>,
        failed: Vec<bool>,
    ) -> GroupState {
        let (first_of, slot_of) = local_slots(binds);
        let group = self.next_group;
        self.next_group += 1;
        self.group_parents.insert(group, self.open_groups.clone());
        self.open_groups.push(group);
        let mut shadowed: Vec<Option<Scheme>> = Vec::with_capacity(first_of.len());
        let mut value: Vec<bool> = vec![false; first_of.len()];
        for ld in binds {
            if ld.patterns.is_empty() {
                value[slot_of[ld.name.as_str()]] = true;
            }
        }
        for (slot, &first) in first_of.iter().enumerate() {
            let name = &binds[first].name;
            // The binder's type is determined by its body/uses; record it so
            // constraints over its variables are not flagged as ambiguous.
            self.binder_types.push(reg_tys[slot].clone());
            shadowed.push(env.remove(name));
            let mut scheme = match &sigs[slot] {
                Some(sig) => self.local_sig_scheme(env, sig, group),
                None => Scheme::mono(reg_tys[slot].clone()),
            };
            // (What kind of `let` binder it is, is decided when its unit
            // is entered and closed; no binding outside the unit's own
            // component reads it before.)
            scheme.binder = Binder::Let { closed: false, type_closed: false, group };
            env.insert(name.clone(), scheme);
        }
        let groups = groups::Groups::of(binds, |name| {
            slot_of.get(name).is_some_and(|slot| sigs[*slot].is_some())
        });
        let outer_closed = vec![None; groups.outer.len()];
        GroupState {
            groups, sigs, reg_tys, shadowed, failed, value, outer_closed,
            region: self.region.clone(),
            uid: group,
        }
    }

    /// Before the bindings of a unit are checked: decide, once per
    /// component of the full dependency relation, whether the component
    /// may be generalized, and say what kind of binder each of its
    /// bindings with a signature is.
    ///
    /// The rule is GHC's under MonoLocalBinds — which GADTs and
    /// TypeFamilies, both part of this language, switch on
    /// (`isClosedBndrGroup`, `decideGeneralisationPlan`): a local binding
    /// group without signatures is generalized only if every variable its
    /// right-hand sides mention free, other than the group's own, is
    /// closed or has a closed type (`types::Binder`). A group that
    /// mentions a parameter of the enclosing function, or a local binding
    /// whose type is still open, stays monomorphic — `g y = (x, y)` under
    /// `f x` is one `g` for the whole body — and what it is used at is
    /// decided by its uses, with nothing left "untouchable" inside it. A
    /// binding with a signature is generalized as its signature says,
    /// whatever it mentions.
    fn enter_local_unit(&mut self, st: &mut GroupState, unit: usize, env: &mut TypeEnv, subst: &Subst) {
        let outer = st.groups.units[unit].outer;
        if st.outer_closed[outer].is_some() {
            return;
        }
        let members = st.groups.outer[outer].clone();
        let mut type_closed = true;
        for &slot in &members {
            for v in &st.groups.fvs[slot] {
                if members.iter().any(|m| st.groups.names[*m] == *v) {
                    continue;
                }
                match env.lookup(v).map(|s| s.binder) {
                    None | Some(Binder::Global) | Some(Binder::Let { closed: true, .. }) => {}
                    Some(Binder::Let { type_closed: true, .. }) => {}
                    Some(Binder::Lambda) | Some(Binder::Let { .. }) => type_closed = false,
                }
            }
        }
        st.outer_closed[outer] = Some(type_closed);
        for &slot in &members {
            if st.sigs[slot].is_none() {
                continue;
            }
            let name = st.groups.names[slot].clone();
            let Some(mut scheme) = env.remove(&name) else { continue };
            scheme.binder = self.let_binder(st, slot, &scheme, env, subst, true);
            env.insert(name, scheme);
        }
    }

    /// What kind of `let` binder the binding `slot` is, with `scheme`
    /// (`types::Binder`, GHC's `mk_tct_info`): its type is closed when no
    /// type variable is free in it — none the enclosing definition could
    /// still decide, and no rigid one of an enclosing signature or match
    /// — and its group was generalized or it has a signature; the binding
    /// is closed when, besides, its own right-hand side mentions nothing
    /// open outside its component.
    fn let_binder(
        &self,
        st: &GroupState,
        slot: usize,
        scheme: &Scheme,
        env: &TypeEnv,
        subst: &Subst,
        generalized: bool,
    ) -> Binder {
        let ty = scheme.ty.apply_subst(subst);
        let type_closed = generalized
            && !ty.mentions_skolem()
            && ty.free_vars().iter().all(|v| scheme.vars.contains(v));
        let outer = st.groups.units.iter()
            .find(|u| u.slots.contains(&slot))
            .map(|u| u.outer)
            .unwrap_or(0);
        let members = &st.groups.outer[outer];
        let closed = type_closed && st.groups.fvs[slot].iter().all(|v| {
            members.iter().any(|m| st.groups.names[*m] == *v)
                || matches!(
                    env.lookup(v).map(|s| s.binder),
                    None | Some(Binder::Global) | Some(Binder::Let { closed: true, .. })
                )
        });
        Binder::Let { closed, type_closed, group: st.uid }
    }

    /// The bindings of a unit have been checked: generalize them over the
    /// outer environment and put their schemes in `env`, for the units
    /// that depend on this one and for the group's scope. Returns, for
    /// each binding of the unit whose scheme has a class context, the
    /// scheme the typed binding carries (`tir::LocalScheme`).
    ///
    /// * A binding with a signature has its scheme already.
    /// * A unit of a component that is not closed (`enter_local_unit`) is
    ///   not generalized: each binding keeps the one type it was inferred
    ///   at, and the constraints its body raised stay the enclosing
    ///   definition's.
    /// * Otherwise each binding is generalized over the variables of its
    ///   type that are not free in the outer environment (the unit's own
    ///   registrations come out for this, and a shadowed outer scheme
    ///   comes back), subject to the monomorphism restriction (Haskell
    ///   2010 §4.5.5): a unit with a binding that takes no arguments — a
    ///   simple binding `x = e`, a pattern binding — keeps every variable
    ///   monomorphic that a class constraint still needs something of
    ///   (`constraint_bound_vars`: `Num a` from a literal pins `a`,
    ///   `Monad (ST s)` from a do-block's `>>=` pins nothing), so its
    ///   constraints stay connected to how the binding is used and meet at
    ///   the enclosing definition's defaulting step (`let t = Leaf 1`,
    ///   then `t == …`). A unit of function bindings is generalized with
    ///   its constraints (`local_constraints`): `g x = show x` is `Show a
    ///   => a -> String`, each use owes `Show` at its own type, and the
    ///   typed binding says so for `specialize_locals`, which makes the
    ///   copy each use needs.
    /// * A variable an equality still waiting mentions is not generalized
    ///   either (`equality_bound_vars`): GHC would quantify the binding
    ///   over the equality itself; here the variable stays the enclosing
    ///   definition's, and the equality is decided by how the binding is
    ///   used.
    ///
    /// A binding whose definition failed is the marker at its uses.
    fn close_local_unit(
        &mut self,
        st: &mut GroupState,
        unit: usize,
        env: &mut TypeEnv,
        subst: &Subst,
    ) -> Vec<(usize, Option<Box<LocalScheme>>)> {
        let slots = st.groups.units[unit].slots.clone();
        let outer = st.groups.units[unit].outer;
        let mut out: Vec<(usize, Option<Box<LocalScheme>>)> = Vec::with_capacity(slots.len());
        if let [slot] = slots.as_slice()
            && let Some(sig) = &st.sigs[*slot]
        {
            let name = &st.groups.names[*slot];
            if st.failed[*slot] {
                env.remove(name);
                let marker = self.marker_scheme();
                env.insert(name.clone(), marker);
                out.push((*slot, None));
            } else {
                let vars: Vec<TyVar> = sig.own_vars.iter()
                    .filter(|v| sig.context.iter().any(|(_, arg)| arg.free_vars().contains(v)))
                    .cloned()
                    .collect();
                self.local_schemes |= !vars.is_empty();
                out.push((*slot, (!vars.is_empty()).then(|| {
                    Box::new(LocalScheme { ty: sig.ty.clone(), vars })
                })));
            }
            return out;
        }
        // The unit's own registrations come out, and a shadowed outer
        // scheme comes back: generalization must see exactly the outer
        // environment. A restored scheme sat outside the environment
        // while the unit was inferred, so it catches up on the
        // accumulated substitution here (applying the already-seen prefix
        // again is a no-op: applications resolve variables fully, so they
        // are idempotent).
        for &slot in &slots {
            let name = &st.groups.names[slot];
            env.remove(name);
            if let Some(old) = &st.shadowed[slot] {
                env.insert(name.clone(), old.apply_subst(subst));
            }
        }
        let closed = st.outer_closed[outer].unwrap_or(false);
        let restricted = slots.iter().any(|s| st.value[*s]);
        let mut schemes: Vec<Scheme> = Vec::with_capacity(slots.len());
        {
            let genv = env.applied(subst);
            let tys: Vec<Ty> = slots.iter().map(|s| st.reg_tys[*s].apply_subst(subst)).collect();
            // Generalize ALL bindings of the unit against the outer
            // environment BEFORE inserting any of the new schemes: a
            // sibling's scheme is not part of the outer environment and
            // must not influence what a binding may quantify.
            let mut quantified: HashSet<TyVar> = HashSet::new();
            let mut simple: Vec<(String, TyVar)> = Vec::new();
            if closed {
                // The outer environment also holds the schemes the
                // group's OTHER names shadow (they are out of `env` while
                // the group is checked, and live on outside it): a
                // variable free in one is not the unit's to quantify.
                let shadowed_free: HashSet<TyVar> = st.shadowed.iter().flatten()
                    .flat_map(|old| old.apply_subst(subst).free_vars())
                    .collect();
                let candidates: HashSet<TyVar> = tys.iter()
                    .flat_map(|t| t.free_vars())
                    .filter(|v| !genv.is_free_var(v) && !shadowed_free.contains(v))
                    .collect();
                let mut pinned = self.equality_bound_vars(subst);
                // A variable an enclosing LOCAL signature's written
                // `forall` scopes over this group is that binding's (it is
                // flexible until the binding's body is held against its
                // signature): not this unit's to quantify.
                pinned.extend(self.scoped_flexible_vars());
                if restricted {
                    pinned.extend(self.constraint_bound_vars(subst));
                } else {
                    let (cs, more) = self.local_constraints(subst, &candidates, st.region.as_ref());
                    pinned.extend(more);
                    simple = cs;
                }
                quantified = candidates.into_iter().filter(|v| !pinned.contains(v)).collect();
                simple.retain(|(_, v)| quantified.contains(v));
            }
            for (&slot, ty) in slots.iter().zip(&tys) {
                if st.failed[slot] {
                    schemes.push(self.marker_scheme());
                    out.push((slot, None));
                    continue;
                }
                let mut scheme = if closed {
                    self.generalize(&genv, ty)
                } else {
                    Scheme::mono(ty.clone())
                };
                scheme.vars.retain(|v| quantified.contains(v));
                if !closed {
                    scheme.mult_vars.clear();
                }
                scheme.context = simple.iter()
                    .filter(|(_, v)| scheme.vars.contains(v))
                    .map(|(class, v)| (class.clone(), Ty::Var(v.clone())))
                    .collect();
                let constrained: Vec<TyVar> = scheme.vars.iter()
                    .filter(|v| simple.iter().any(|(_, sv)| sv == *v))
                    .cloned()
                    .collect();
                // What the unit quantified, for `settle_local_generality`:
                // every variable, and apart the ones without a constraint.
                for v in &scheme.vars {
                    self.local_quantified.insert(v.clone(), st.uid);
                    if !constrained.contains(v) {
                        self.local_unconstrained.insert(v.clone());
                    }
                }
                self.local_schemes |= !constrained.is_empty();
                out.push((slot, (!constrained.is_empty()).then(|| {
                    Box::new(LocalScheme { ty: ty.clone(), vars: constrained })
                })));
                scheme.binder = self.let_binder(st, slot, &scheme, &genv, subst, closed);
                schemes.push(scheme);
            }
            let absorbed: HashSet<TyVar> = simple.iter().map(|(_, v)| v.clone()).collect();
            self.reduce_wanted_over(&quantified, &absorbed, subst);
        }
        for (&slot, scheme) in slots.iter().zip(schemes) {
            let name = &st.groups.names[slot];
            env.remove(name);
            env.insert(name.clone(), scheme);
        }
        out
    }

    /// Coverage of the local functions of one binding group — `where`,
    /// `let`, do-`let`, whatever the group is nested in: the check a
    /// top-level function's equations get (`check_function`), by the same
    /// procedure (`report_coverage`) over the equations as the program
    /// wrote them (`written_rows`). A function is the run of adjacent
    /// bindings of one name that take arguments (`close_local_group`); a
    /// value binding matches nothing, and a pattern binding's match is not
    /// a function's (GHC's -Wincomplete-uni-patterns, not checked).
    ///
    /// It runs once the whole group is inferred, because a local function
    /// need not declare its type: `ty_of` gives the type the group's
    /// inference has arrived at for the function whose last equation is
    /// the binding of that index — its signature where it has one, else
    /// what its equations and the uses inside the group made of its
    /// pre-registered variable. That is as much as a case knows of its
    /// scrutinee where it stands (`check_case`), and all the check needs:
    /// a column with a constructor pattern has the constructor's type from
    /// that pattern (a GADT index included, since an undeclared parameter
    /// is unified with the constructor's result type), and a column of
    /// variables and wildcards matches every value whatever its type is,
    /// so a function polymorphic in such a column is judged without it.
    /// A type argument still open here is one the function is polymorphic
    /// in or one a later use will fix; it is read as "any type", which
    /// asks for every constructor of an index-refined type that could
    /// arrive at some instantiation.
    fn local_function_coverage(
        &mut self,
        binds: &[LocalDef],
        group: LocalGroup,
        pattern_bindings: &[Span],
        ty_of: impl Fn(usize) -> Ty,
    ) {
        let mut start = 0;
        while start < binds.len() {
            let first = &binds[start];
            let mut end = start + 1;
            while end < binds.len() && binds[end].name == first.name {
                end += 1;
            }
            let equations = &binds[start..end];
            start = end;
            if first.patterns.is_empty() {
                continue;
            }
            let width = first.patterns.len();
            let rows = written_rows(
                equations.iter().filter(|ld| ld.patterns.len() == width).map(|ld| ld.patterns.as_slice()),
            );
            let col_tys = argument_types(&ty_of(end - 1), width);
            // The diagnostic is IN the local binding: its context line
            // names the binding and the definition it belongs to, as every
            // other diagnostic of the binding does (`in_binding`).
            let frame = local_binding_frame(first, group, pattern_bindings);
            let framed = frame.is_some();
            self.ctx_stack.extend(frame);
            let ctx = self.context_now().unwrap_or_else(|| "this definition".to_string());
            if framed {
                self.ctx_stack.pop();
            }
            self.report_coverage(&format!("'{}'", first.name), ctx, &rows, &col_tys, first.span);
        }
    }

    /// Infer one FUNCTION equation of a let group (`f (Just x) y = e`):
    /// each parameter pattern is checked at a fresh type and binds over the
    /// body, and the equation's type is the arrows over the parameters to
    /// the body's type — the twin of `check_where_binding`'s function case,
    /// minus that path's per-binding error recovery. Each arrow takes a
    /// fresh multiplicity variable, as a lambda's does, so the function can
    /// be used at a `%1` type. An existential a parameter pattern unpacks
    /// must not escape into the equation's own type.
    fn infer_local_equation(
        &mut self,
        bind: &LocalDef,
        env: &TypeEnv,
    ) -> Result<(TExpr, Vec<TPattern>, Ty, Subst), DiagnosticKind> {
        let mut local_env = env.clone();
        let mut s = Subst::empty();
        let mut params: Vec<(Ty, Mult)> = Vec::with_capacity(bind.patterns.len());
        let mut tpatterns = Vec::with_capacity(bind.patterns.len());
        let skolems_before = self.pattern_skolems.len();
        let pat_mark = self.pat_givens.len();
        for pat in &bind.patterns {
            let param_ty = self.fresh_var("_lp");
            // (No equalities: a fresh parameter variable has no skolem to
            // refine. The contexts of the constructors matched are given
            // to the body.)
            let (tp, ps, _) = self.check_pattern(pat, &param_ty, &mut local_env)?;
            s = s.compose(&ps);
            params.push((param_ty, self.fresh_mult()));
            tpatterns.push(tp);
        }
        let body_env = local_env.applied(&s);
        let (te, body_ty, bs) = self.in_region(&SkolemMap::new(), pat_mark, |ck| {
            ck.infer_expr(&bind.body, &body_env)
        })?;
        s = s.compose(&bs);
        let fn_ty = params.iter().rev().fold(body_ty.apply_subst(&s), |acc, (pt, m)| {
            Ty::arrow_m(pt.apply_subst(&s), acc, *m)
        });
        self.check_existential_escape(&fn_ty, skolems_before)?;
        Ok((te, tpatterns, fn_ty, s))
    }

    /// A `where`/`let` binding's declared type (C6), converted and
    /// freshened — or `None` when the binding has no signature line.
    ///
    /// A local signature is a signature like any other (Haskell 2010
    /// §4.4.1). Its variables are quantified where it stands, so `where h
    /// :: a -> a` under `f :: a -> String` names a new `a` (a body that
    /// ties the two together is rejected by `check_local_sig`'s escape
    /// check, as GHC rejects it) — except a variable an enclosing
    /// signature binds with a WRITTEN `forall`, which scopes over that
    /// definition's body and is the enclosing variable here too (GHC's
    /// ScopedTypeVariables, part of its default language): `scoped_tyvars`.
    /// Its class context is what a use owes and what the body may assume
    /// (`LocalSig::context`). A foreign (Lua) declaration is top-level
    /// only.
    ///
    /// What reading the signature's type reports directly (an unknown type
    /// name, a kind error) is located at the signature line: a type
    /// carries no positions of its own.
    fn local_sig(&mut self, ld: &LocalDef) -> Result<Option<LocalSig>, DiagnosticKind> {
        let reported = self.errors.len();
        let sig = self.read_local_sig(ld);
        if let Some(at) = ld.sig_span {
            for diag in &mut self.errors[reported..] {
                diag.span.get_or_insert(at);
            }
        }
        // A signature that could not be read (an unknown type in it, a
        // kind error) is reported as that and is no signature to hold the
        // binding against: the mismatch that would follow is its
        // consequence.
        if self.errors.len() > reported {
            return sig.map(|_| None);
        }
        sig
    }

    fn read_local_sig(&mut self, ld: &LocalDef) -> Result<Option<LocalSig>, DiagnosticKind> {
        let Some(sig) = &ld.sig else { return Ok(None) };
        self.check_type_kind(sig, &format!("the type signature for '{}'", ld.name));
        if extract_ffi_info(sig).is_some() {
            return Err(DiagnosticKind::Other(format!(
                "the local binding '{}' declares a foreign (Lua) type; a foreign declaration \
                 binds a host function and is top-level only — declare '{}' at the top level \
                 and call it from here",
                ld.name, ld.name
            )));
        }
        let (constraints, _) = sig.signature_context();
        let written: Vec<(String, Ty)> = constraints.iter()
            .map(|c| (c.class_name.clone(), self.ast_type_to_ty(&c.type_arg)))
            .collect();
        for (class, _) in &written {
            if !self.classes.contains_key(class) {
                return Err(DiagnosticKind::Other(format!(
                    "the type signature for '{}' names the class '{}' in its context, and no \
                     class of that name is in scope",
                    ld.name, class
                )));
            }
        }
        let declared = self.ast_type_to_ty(sig);
        // The enclosing definitions' scoped variables, except the names
        // this signature's own written quantifier binds anew.
        let (scoped, rebound) = self.scoped_subst(&declared);
        let (ty, renames) = self.freshen_sig_type_mapped(&declared.apply_subst(&scoped));
        // (The context reads the scoped variables as the type does; a
        // name the signature's own quantifier binds is not among them.)
        let written: Vec<(String, Ty)> = written.into_iter()
            .map(|(class, arg)| (class, arg.apply_subst(&scoped)))
            .collect();
        let context = Self::context_at_use(&written, &ty, &renames);
        let own_vars: Vec<TyVar> = ty.free_vars().into_iter()
            .filter(|v| renames.values().any(|fresh| *fresh == v.name))
            .collect();
        // Every constraint must be about a variable of the type — one
        // that is not can be decided by no use (GHC: the signature is
        // ambiguous).
        for (class, arg) in &context {
            let vars = arg.free_vars();
            if let Some(v) = vars.iter().find(|v| v.id == u32::MAX) {
                return Err(DiagnosticKind::Other(format!(
                    "the type signature for '{}' has '{} {}' in its context, and the type \
                     variable '{}' does not occur in the type: no use of '{}' could ever \
                     decide it, so the constraint is ambiguous",
                    ld.name, class, paren_ty(arg), v.name, ld.name
                )));
            }
        }
        let scoped_here: Vec<(String, Ty)> = rebound.iter()
            .filter_map(|name| {
                let fresh = renames.get(name)?;
                let tv = own_vars.iter().find(|v| v.name == *fresh)?;
                Some((name.clone(), Ty::Var(tv.clone())))
            })
            .collect();
        let source_names = renames.into_iter().map(|(src, fresh)| (fresh, src)).collect();
        Ok(Some(LocalSig { ty, declared, source_names, context, own_vars, scoped: scoped_here }))
    }

    /// The scoped variables that are still flexible: those of an
    /// enclosing local signature (a top-level signature's are rigid
    /// skolems while its body is checked).
    fn scoped_flexible_vars(&self) -> Vec<TyVar> {
        self.scoped_tyvars.iter()
            .filter_map(|(_, t)| match t {
                Ty::Var(v) => Some(v.clone()),
                _ => None,
            })
            .collect()
    }

    /// The scoped type variables (`scoped_tyvars`) as a substitution for
    /// a type the program wrote inside the definition — a local
    /// signature, a type ascription — and the names that type's own
    /// written quantifier binds, which are new variables there and not
    /// the enclosing ones.
    fn scoped_subst(&self, written: &Ty) -> (Subst, Vec<String>) {
        let mut rebound: Vec<String> = Vec::new();
        let mut t = written;
        while let Ty::Forall(v, inner) = t {
            rebound.push(v.name.clone());
            t = inner;
        }
        // The innermost binder of a name is the one in scope.
        let mut map: HashMap<TyVar, Ty> = HashMap::new();
        for (name, ty) in self.scoped_tyvars.iter().rev() {
            if !rebound.contains(name) {
                map.entry(TyVar { name: name.clone(), id: u32::MAX }).or_insert_with(|| ty.clone());
            }
        }
        (Subst::from_map(map), rebound)
    }

    /// The scheme a local binding with a signature is used at: its
    /// declared type over its own variables, with its context.
    fn local_sig_scheme(&mut self, env: &TypeEnv, sig: &LocalSig, group: u32) -> Scheme {
        let mut scheme = self.generalize(env, &sig.ty);
        scheme.vars.retain(|v| sig.own_vars.contains(v));
        scheme.context = sig.context.clone();
        for v in &scheme.vars {
            self.local_quantified.insert(v.clone(), group);
        }
        scheme
    }

    /// The bindings of a group have all been checked and generalized: what
    /// follows is the group's scope.
    fn end_local_group(&mut self, st: &GroupState) {
        self.open_groups.retain(|g| *g != st.uid);
    }

    /// A use of a local binding has instantiated its scheme: note, for
    /// each variable the binding was generalized over without a
    /// constraint, the type the use gave it and whether the use stands in
    /// the binding's own group (`settle_local_generality`).
    fn note_local_instance(&mut self, scheme: &Scheme, inst_map: &HashMap<TyVar, Ty>) {
        let Binder::Let { group, .. } = scheme.binder else { return };
        if scheme.vars.is_empty() || self.local_unconstrained.is_empty() {
            return;
        }
        let in_group = self.open_groups.contains(&group);
        for v in &scheme.vars {
            if self.local_unconstrained.contains(v) && let Some(at) = inst_map.get(v) {
                self.local_insts.push((v.clone(), at.clone(), in_group));
            }
        }
    }

    /// Generalizing a binding before the rest of its group is checked
    /// must not change what the group compiles to. When a group was typed
    /// as one, a binding the group's OWN code used had the type of that
    /// use — the use unified with the binding's monomorphic type, and
    /// only what was still open at the end of the group was quantified.
    /// Typed in dependency order the binding is generalized first and the
    /// sibling's use is an instance of it; where every use of the binding
    /// — in the group and in its scope — gives a quantified variable the
    /// same type, and one of those uses is in the group, the two typings
    /// describe the same program, and the binding is given the type it
    /// had: the variable is bound to that type in the definition's final
    /// substitution. The typed tree then carries the concrete type (a
    /// call inside the binding is to the specialized callee, the
    /// enclosing function stays as inlinable as it was) instead of a type
    /// variable nothing will ever instantiate differently. A variable the
    /// uses disagree on stays quantified — that is the polymorphism the
    /// program needs — and so does one only the group's scope uses, as it
    /// always was.
    ///
    /// The image must be a type that is in scope where the binding
    /// stands: it may mention a variable another local binding still
    /// quantifies only if the binding's group stands INSIDE that binding
    /// (`group_parents`) — otherwise the binding would be typed with a
    /// variable that is not in scope there; such a variable is settled
    /// first if it can be, hence the iteration — and no rigid variable
    /// other than the definition's own signature variables (`demote`). Only variables without a class
    /// constraint are settled here; a constrained one is
    /// `specialize_locals`' to decide.
    fn settle_local_generality(&mut self, subst: &Subst, demote: &HashMap<u32, Ty>) -> Subst {
        let insts = std::mem::take(&mut self.local_insts);
        if insts.is_empty() {
            return Subst::empty();
        }
        // Per variable, in order of first use: the types of its uses, and
        // whether one of them is in the binding's own group.
        let mut order: Vec<TyVar> = Vec::new();
        let mut uses: HashMap<TyVar, (Vec<Ty>, bool)> = HashMap::new();
        for (v, at, in_group) in insts {
            let entry = uses.entry(v.clone()).or_insert_with(|| {
                order.push(v);
                (Vec::new(), false)
            });
            entry.0.push(at.apply_subst(subst));
            entry.1 |= in_group;
        }
        let mut open: HashMap<TyVar, u32> = self.local_quantified.clone();
        let mut settled: HashMap<TyVar, Ty> = HashMap::new();
        loop {
            let so_far = Subst::from_map(settled.clone());
            let mut changed = false;
            for v in &order {
                if settled.contains_key(v) {
                    continue;
                }
                let (ats, in_group) = &uses[v];
                if !*in_group {
                    continue;
                }
                let first = ats[0].apply_subst(&so_far);
                if !ats[1..].iter().all(|t| t.apply_subst(&so_far) == first) {
                    continue;
                }
                let enclosing: &[u32] = open.get(v)
                    .and_then(|g| self.group_parents.get(g))
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                if first.free_vars().iter().any(|fv| {
                    open.get(fv).is_some_and(|owner| !enclosing.contains(owner))
                }) {
                    continue;
                }
                let mut rigid: Vec<(String, u32)> = Vec::new();
                first.collect_skolems(&mut rigid);
                if rigid.iter().any(|(_, id)| !demote.contains_key(id)) {
                    continue;
                }
                settled.insert(v.clone(), first);
                open.remove(v);
                changed = true;
            }
            if !changed {
                break;
            }
        }
        // Each image through the others (one may have been settled after a
        // binding that mentions it).
        let all = Subst::from_map(settled.clone());
        Subst::from_map(settled.into_iter().map(|(v, t)| {
            let mut t = t;
            for _ in 0..8 {
                let next = t.apply_subst(&all);
                if next == t { break; }
                t = next;
            }
            (v, t)
        }).collect())
    }

    /// Check a local binding's inferred type against its signature (C6),
    /// the way `check_function` checks a top-level body: each variable the
    /// signature quantifies is a rigid skolem while the two are unified,
    /// so a body less general than its signature (`h :: a -> a; h y =
    /// True`) is a signature mismatch; a skolem that reaches the
    /// environment outside the binding's `group` (or `outer`, the
    /// enclosing function's type) is the body tying the signature's
    /// variable to the enclosing definition (`h :: b -> b; h y = x` with
    /// `x` a parameter of the enclosing function), rejected as GHC rejects
    /// it.
    ///
    /// The class constraints the body raised (`self.wanted` from
    /// `wanted_mark` on) are then solved as far as they are about the
    /// signature's variables, under the signature's context as givens: a
    /// constraint is reduced through the instances (`Applicative (ST s)`
    /// asks nothing of `s`; `Show [b]` asks `Show b`), and what it comes
    /// down to at a signature variable is either given by the context —
    /// solved, and gone — or a class use the signature does not provide
    /// (`h :: a -> a; h y = y + 1`). What it comes down to elsewhere is
    /// the enclosing definition's to solve and stays wanted. On success
    /// the unifier is returned with the skolems demoted back to the
    /// signature's flexible variables, so the enclosing substitution never
    /// carries them and generalization sees ordinary variables.
    #[allow(clippy::too_many_arguments)]
    fn check_local_sig(
        &mut self,
        name: &str,
        sig: &LocalSig,
        inferred: &Ty,
        subst: &Subst,
        env: &TypeEnv,
        group: &[String],
        outer: Option<&Ty>,
        wanted_mark: usize,
    ) -> Result<Subst, DiagnosticKind> {
        let sig_ty = sig.ty.apply_subst(subst);
        let mut sk_map: HashMap<TyVar, Ty> = HashMap::new();
        let mut demote: HashMap<u32, Ty> = HashMap::new();
        let mut ids: Vec<u32> = Vec::new();
        for v in sig_ty.free_vars() {
            // A scoped variable of an enclosing local signature stays what
            // it is there.
            if !sig.own_vars.contains(&v) {
                continue;
            }
            let id = self.next_var;
            self.next_var += 1;
            let sname = sig.source_names.get(&v.name).cloned().unwrap_or_else(|| {
                v.stem().to_string()
            });
            sk_map.insert(v.clone(), Ty::Skolem(sname.clone(), id));
            demote.insert(id, Ty::Var(v.clone()));
            ids.push(id);
            // Registered with the classes the context gives the variable
            // (`entail_step` reads them), and so that a diagnostic
            // mentioning the skolem gets the signature-variable provenance
            // note (never removed: the note is computed when the error is
            // pushed, after this returns).
            let givens: Vec<String> = sig.context.iter()
                .filter(|(_, arg)| matches!(arg, Ty::Var(cv) if *cv == v))
                .map(|(class, _)| class.clone())
                .collect();
            self.existential_skolems.insert(id, ExSkolemInfo {
                var: sname,
                con: format!("the signature of '{}'", name),
                givens,
                origin: SkolemOrigin::Signature { fn_name: name.to_string() },
            });
        }
        let rigid_subst = Subst::from_map(sk_map);
        let rigid = sig_ty.apply_subst(&rigid_subst);
        let inferred = inferred.apply_subst(subst);
        let us = match self.unify(&inferred, &rigid) {
            Ok(us) => us,
            Err(_) => {
                // A rigid variable of the ENCLOSING signature in the inferred
                // type that spells like one of this signature's variables:
                // both print as `a`, so the message must say they differ.
                let mut sks = Vec::new();
                inferred.collect_skolems(&mut sks);
                let shadowed = sks.into_iter()
                    .map(|(n, _)| n)
                    .find(|n| sig.source_names.values().any(|src| src == n));
                return Err(DiagnosticKind::LocalSigMismatch {
                    name: name.to_string(),
                    declared: sig.declared.clone(),
                    inferred,
                    shadowed,
                });
            }
        };
        let probe = subst.compose(&us);
        let local_skolem = |t: &Ty| -> Option<String> {
            let mut sks = Vec::new();
            t.collect_skolems(&mut sks);
            sks.into_iter().find(|(_, i)| ids.contains(i)).map(|(n, _)| n)
        };
        let escaped = env
            .applied(&probe)
            .iter()
            .filter(|(n, _)| !group.iter().any(|g| g == n))
            .find_map(|(_, s)| local_skolem(&s.ty))
            .or_else(|| outer.and_then(|t| local_skolem(&t.apply_subst(&probe))));
        if let Some(var) = escaped {
            return Err(DiagnosticKind::Other(format!(
                "the local binding '{}' is declared '{}', but its body ties the signature's \
                 type variable '{}' to a type from the enclosing definition; the variables \
                 of a local signature are the binding's own, universally quantified, so \
                 nothing outside '{}' may fix them — give the signature the concrete type, \
                 or pass the enclosing value to '{}' as an argument",
                name, sig.declared, var, name, name
            )));
        }
        // The context's constraints at compound types (`Show [b] =>`) are
        // givens at exactly those types, beside the enclosing definition's
        // (`ctx_givens`), while the body's constraints are reduced.
        let outer_givens = self.ctx_givens.len();
        let compound = self.normal_givens(
            sig.context.iter()
                .filter(|(_, arg)| !matches!(arg, Ty::Var(_)))
                .map(|(class, arg)| (class.clone(), arg.apply_subst(subst).apply_subst(&rigid_subst))),
        );
        self.ctx_givens.extend(compound);
        let body_wanted: Vec<Wanted> = self.wanted.split_off(wanted_mark.min(self.wanted.len()));
        let mut missing: Option<DiagnosticKind> = None;
        for w in body_wanted {
            let at = w.ty.apply_subst(&probe);
            if local_skolem(&at).is_none() {
                self.wanted.push(w);
                continue;
            }
            // What the matches around the constraint give it is in force
            // while it is reduced, as at the function boundary.
            let at = match w.givens.as_deref() {
                Some(g) => self.judge_under(&w.ty, Some(g), &probe, &HashMap::new(), &HashMap::new()),
                None => at,
            };
            let mut leaves: Vec<(String, Ty)> = Vec::new();
            self.residual_leaves(&w.class, &at, &mut leaves);
            self.local_givens.clear();
            self.local_givens_shown.clear();
            for (class, leaf) in leaves {
                match local_skolem(&leaf) {
                    Some(var) => {
                        let id = ids.iter().copied().find(|i| leaf.contains_skolem(&var, *i)).unwrap_or(0);
                        missing.get_or_insert(match &leaf {
                            Ty::Skolem(..) => DiagnosticKind::MissingContextConstraint {
                                class,
                                ty: Ty::Skolem(var, id),
                            },
                            _ => DiagnosticKind::NoInstance { class, ty: leaf },
                        });
                    }
                    None => self.wanted.push(Wanted {
                        class,
                        ty: leaf,
                        span: w.span,
                        givens: w.givens.clone(),
                    }),
                }
            }
        }
        self.ctx_givens.truncate(outer_givens);
        if let Some(e) = missing {
            return Err(e);
        }
        Ok(us.demote_skolems(&demote))
    }

    /// Reject a type that mentions an existential skolem minted after
    /// `since` (a snapshot of `pattern_skolems.len()`). Called on any type
    /// that outlives the pattern match which unpacked the existential — the
    /// result type of a case expression, or the whole function type of a
    /// clause (which also catches leaks into parameter types, e.g. an outer
    /// lambda-bound function unified against `skolem -> r`). The concrete
    /// type was erased at packing time, so nothing outside the match may
    /// name it.
    fn check_existential_escape(&self, ty: &Ty, since: usize) -> Result<(), DiagnosticKind> {
        for (sk_name, sk_id) in &self.pattern_skolems[since..] {
            if ty.contains_skolem(sk_name, *sk_id) {
                let con = self.existential_skolems.get(sk_id)
                    .map(|i| i.con.clone())
                    .unwrap_or_default();
                return Err(DiagnosticKind::ExistentialEscape {
                    var: sk_name.clone(),
                    con,
                    ty: ty.clone(),
                });
            }
        }
        Ok(())
    }

    // --- Pattern checking (returns typed pattern) ---

    /// Check `pattern` against the type `expected` of the value it matches,
    /// binding its variables in `env`. Returns the typed pattern, the
    /// substitution the match determined, and the branch's GIVENS: the GADT
    /// refinements the match introduces (`unify_refining`). A constructor
    /// pattern whose result type is more specific than the scrutinee's
    /// rigid index (`I :: Int -> E Int` against `E a`) does not fail — it
    /// proves `a ~ Int` for the one branch it guards, and the caller that
    /// owns that branch (a case alternative, a function clause) applies the
    /// givens to its view of the environment and the expected result type
    /// before checking the branch, then forgets them. Nested patterns see
    /// the refinements of their enclosing ones already applied, so two
    /// patterns of one match cannot refine the same index twice; a
    /// contradictory pair (`MkP (I n) (B b)` for `MkP :: E a -> E a -> P
    /// a`) is a plain mismatch. A caller for which no skolem can occur in
    /// the expected type (fresh parameter variables) gets no givens.
    pub(super) fn check_pattern(
        &mut self, pattern: &Pattern, expected: &Ty, env: &mut TypeEnv,
    ) -> Result<(TPattern, Subst, SkolemMap), DiagnosticKind> {
        match pattern {
            // (A variable of the parser's match lowering is a variable; the
            // patterns it stands for are checked where the lowered
            // right-hand side re-matches them.)
            Pattern::Var(name) | Pattern::Lowered { binder: name, .. } => {
                // Rank-2: if expected type is forall-quantified, bind as polymorphic scheme
                let scheme = Self::forall_to_scheme(expected);
                env.insert(name.clone(), scheme);
                // This binder's type variables are determined by how it is used,
                // so record it for the ambiguity check at the function boundary.
                self.binder_types.push(expected.clone());
                Ok((TPattern::Var(name.clone(), expected.clone()), Subst::empty(), SkolemMap::new()))
            }
            Pattern::Wildcard => Ok((TPattern::Wildcard, Subst::empty(), SkolemMap::new())),
            // As-pattern `xs@p`: the binder holds the WHOLE scrutinee, so it
            // binds at the expected type exactly like a Var (rank-2 scheme
            // conversion and the ambiguity record included), and the inner
            // pattern is checked against the same type — its substitution is
            // the result (the binder's type refines through it when applied).
            Pattern::As(name, inner) => {
                let scheme = Self::forall_to_scheme(expected);
                env.insert(name.clone(), scheme);
                self.binder_types.push(expected.clone());
                let (tinner, s, g) = self.check_pattern(inner, expected, env)?;
                Ok((TPattern::As(name.clone(), Box::new(tinner)), s, g))
            }
            Pattern::LitPat(lit) => {
                match lit {
                    // A numeric literal pattern is Num-polymorphic like the
                    // expression literal: it matches at the scrutinee's numeric
                    // type (Int, Integer, or a user Num), not a fixed Int —
                    // Haskell 2010 §3.17.2 defines the match as `scrutinee ==
                    // fromInteger k`, so it wants `Eq` of that type as well
                    // as `Num` (GHC: "Could not deduce (Eq a) arising from
                    // the literal"); the recorded type lets the missing-`Eq`
                    // diagnostic name the pattern as the reason.
                    Literal::Integer(_) | Literal::BigInteger(_) => {
                        self.want("Num".to_string(), expected.clone());
                        self.want("Eq".to_string(), expected.clone());
                        self.lit_pat_eq_wanted.push(expected.clone());
                        // The carried type is the EXPECTED type, resolved by
                        // whatever substitution closes over it later
                        // (TPattern::apply_subst); the monomorphizer and
                        // codegen pick the comparison from it
                        // (`literal_pattern_use`, `collect_pattern_conditions`).
                        Ok((
                            TPattern::LitPat(Self::convert_literal(lit), expected.clone()),
                            Subst::empty(),
                            SkolemMap::new(),
                        ))
                    }
                    _ => {
                        let lit_ty = self.literal_type(lit);
                        let s = self.unify(expected, &lit_ty)?;
                        let ty = expected.clone().apply_subst(&s);
                        Ok((TPattern::LitPat(Self::convert_literal(lit), ty), s, SkolemMap::new()))
                    }
                }
            }
            Pattern::Constructor { name, args } => {
                let con_key = name.to_string();
                let con_info = self.constructors.get(&con_key)
                    .ok_or_else(|| self.unbound_constructor(name))?.clone();

                if args.len() != con_info.field_types.len() {
                    return Err(DiagnosticKind::PatternArgCount {
                        constructor: name.clone(), expected: con_info.field_types.len(), got: args.len(),
                    });
                }

                let mut tv_map = HashMap::new();
                for tv in &con_info.type_vars {
                    if let Ty::Var(fresh) = self.fresh_var("_p") {
                        tv_map.insert(tv.clone(), Ty::Var(fresh));
                    }
                }
                // The classes the constructor's context states for one of
                // its variables as such (`Show a`): what is known of the
                // rigid constant that stands for the variable in a match.
                let classes_of = |var: &str| -> Vec<String> {
                    con_info.context.iter()
                        .filter(|(_, arg)| matches!(arg, Ty::Var(v) if v.name == var))
                        .map(|(class, _)| class.clone())
                        .collect()
                };
                // Existential type variables become fresh RIGID skolem
                // constants, scoped to this pattern-match branch: the
                // concrete type was erased when the value was packed, so the
                // body may not assume anything about it — a skolem unifies
                // only with itself, never with a concrete type. Provenance is
                // recorded so (a) `has_instance` satisfies a wanted class
                // constraint on the skolem from exactly the constructor's
                // declared context and nothing else, (b) the escape checks in
                // `check_clause` / `Expr::Case` know which skolems this
                // pattern introduced, (c) diagnostics can say where the
                // hidden type came from, and (d) the pattern node itself
                // carries the type each context variable has here for the
                // monomorphizer, which binds the constructor's captured
                // dictionaries to THESE types — the name alone is ambiguous
                // once another existential pattern over a same-named
                // variable is nested inside (see `tir::MatchGivens`).
                for tv in &con_info.existential_vars {
                    let sk_id = self.next_var;
                    self.next_var += 1;
                    tv_map.insert(tv.clone(), Ty::Skolem(tv.name.clone(), sk_id));
                    self.pattern_skolems.push((tv.name.clone(), sk_id));
                    self.existential_skolems.insert(sk_id, ExSkolemInfo {
                        var: tv.name.clone(),
                        con: name.clone(),
                        givens: classes_of(&tv.name),
                        origin: SkolemOrigin::Existential,
                    });
                }
                let own_vars: Vec<TyVar> = tv_map.values()
                    .filter_map(|t| match t { Ty::Var(v) => Some(v.clone()), _ => None })
                    .collect();
                let tv_subst = Subst::from_map(tv_map);
                let result_ty = con_info.result_type.apply_subst(&tv_subst);
                // The refining unifier: a GADT constructor's result type may
                // pin a rigid index of the scrutinee type for this branch.
                let (mut subst, mut givens) = self.unify_refining(expected, &result_ty)?;

                // A variable of the constructor's own type that the match
                // leaves in the image of a refinement is RIGID from here
                // on: `P :: E b -> E b -> E (b, b)` matched at `E a` proves
                // `a ~ (b, b)` for some `b` the value was built at, which
                // the alternative knows as little about as about an
                // existential's hidden type (GHC: "'b' is a rigid type
                // variable bound by a pattern with constructor"). Left
                // flexible, the alternative could bind it — `ev x + 1` made
                // it `Int`, and the function then ran on a pair. (A
                // variable some type outside the pattern was unified with
                // stays as it was: it is that type's, not the match's.)
                let mut rigid: HashMap<TyVar, Ty> = HashMap::new();
                if !givens.is_empty() {
                    self.refined_in_fn = true;
                    let mut image_vars: Vec<TyVar> = Vec::new();
                    let mut ids: Vec<&u32> = givens.keys().collect();
                    ids.sort();
                    for id in ids {
                        for v in givens[id].free_vars() {
                            if !image_vars.contains(&v) { image_vars.push(v); }
                        }
                    }
                    for tv in &con_info.type_vars {
                        let Ty::Var(fresh) = Ty::Var(tv.clone()).apply_subst(&tv_subst) else { continue };
                        if !image_vars.contains(&fresh) || subst.binds_outside_to(&fresh, &own_vars) {
                            continue;
                        }
                        let sk_id = self.next_var;
                        self.next_var += 1;
                        rigid.insert(fresh, Ty::Skolem(tv.name.clone(), sk_id));
                        self.pattern_skolems.push((tv.name.clone(), sk_id));
                        self.existential_skolems.insert(sk_id, ExSkolemInfo {
                            var: tv.name.clone(),
                            con: name.clone(),
                            givens: classes_of(&tv.name),
                            origin: SkolemOrigin::Refinement,
                        });
                    }
                }
                if !rigid.is_empty() {
                    let rigid = Subst::from_map(rigid);
                    subst = subst.compose(&rigid);
                    for img in givens.values_mut() {
                        *img = img.apply_subst(&rigid);
                    }
                }

                // What the match gives, for the passes after the checker:
                // the equalities it proved, and the type each variable of
                // the constructor's context stands for here.
                let mut sk_names: Vec<(String, u32)> = Vec::new();
                expected.collect_skolems(&mut sk_names);
                let mut eqs: Vec<(Ty, Ty)> = givens.iter()
                    .filter_map(|(id, img)| sk_names.iter().find(|(_, i)| i == id)
                        .map(|(n, _)| (Ty::Skolem(n.clone(), *id), img.clone())))
                    .collect();
                eqs.sort_by_key(|(lhs, _)| match lhs { Ty::Skolem(_, id) => *id, _ => 0 });
                let at_match = |t: &Ty, subst: &Subst| t.apply_subst(&tv_subst).apply_subst(subst);
                let mut ctx_vars: Vec<TyVar> = Vec::new();
                for (_, arg) in &con_info.context {
                    for v in arg.free_vars() {
                        if !ctx_vars.contains(&v) { ctx_vars.push(v); }
                    }
                }
                let match_givens = MatchGivens {
                    vars: ctx_vars.iter()
                        .map(|v| (v.name.clone(), at_match(&Ty::Var(v.clone()), &subst)))
                        .collect(),
                    eqs,
                };
                // And for the checker: the constructor's context, at the
                // types of this match, is given to the alternative the
                // pattern guards (the owner of the alternative takes it
                // from `pat_givens`) — and to the patterns of the fields,
                // whose own demands (a literal pattern's `Eq` and `Num`)
                // stand under this match.
                let own_classes: Vec<ClassGiven> = con_info.context.iter()
                    .map(|(class, arg)| ClassGiven {
                        class: class.clone(),
                        ty: at_match(arg, &subst),
                        con: name.clone(),
                    })
                    .collect();
                self.pat_givens.extend(own_classes.iter().cloned());

                let mut targs = Vec::new();
                for (arg_pat, field_ty) in args.iter().zip(&con_info.field_types) {
                    let expected_field = field_ty
                        .apply_subst(&tv_subst)
                        .apply_subst(&subst)
                        .demote_skolems(&givens);
                    let (tp, s, g) = self.with_givens(&givens, own_classes.clone(), |ck| {
                        ck.check_pattern(arg_pat, &expected_field, env)
                    })?;
                    subst = subst.compose(&s);
                    Self::extend_givens(&mut givens, g);
                    targs.push(tp);
                }

                Ok((TPattern::Constructor { name: con_key, args: targs, givens: match_givens }, subst, givens))
            }
            // Only a record pattern without a positional form arrives
            // here (`lower_record_patterns` has replaced every other one):
            // this is where the reason is reported.
            Pattern::Record { name, fields } => {
                let positional = self.record_pattern(name, fields)?;
                self.check_pattern(&positional, expected, env)
            }
            Pattern::Paren(inner) => self.check_pattern(inner, expected, env),
            // A position marker: a pattern that does not fit the type it is
            // matched at is where the error is — the innermost such
            // pattern (`error_span`), so a wrong literal inside `Just "a"`
            // is reported at the literal — and what the pattern asks for
            // (a numeric literal's `Num` and `Eq`) arises here. The marker
            // is erased.
            Pattern::Spanned(span, inner) => {
                let outer = self.arising_at.replace(*span);
                // (An equality the pattern's match leaves waiting is
                // reported at the pattern too.)
                let outer_site = self.eq_site.replace(*span);
                let r = self.check_pattern(inner, expected, env);
                self.arising_at = outer;
                self.eq_site = outer_site;
                if r.is_err() {
                    self.blame(Some(*span));
                }
                r
            }
            // A bang changes when the value is evaluated, not its type.
            Pattern::Bang(inner) => {
                let (tinner, s, g) = self.check_pattern(inner, expected, env)?;
                Ok((TPattern::Bang(Box::new(tinner)), s, g))
            }
            Pattern::Lazy { .. } => unreachable!("the parser lowers every lazy pattern"),
            Pattern::OpChain(_) => unreachable!("{}", crate::fixity::UNGROUPED),
            Pattern::Tuple(pats) => {
                // Expect a Tuple type with matching arity
                let elem_types: Vec<Ty> = pats.iter().map(|_| self.fresh_var("_t")).collect();
                let tuple_ty = Ty::Tuple(elem_types.clone());
                let s = self.unify(expected, &tuple_ty)?;
                let mut subst = s;
                let mut givens = SkolemMap::new();
                let mut tpats = Vec::new();
                for (p, et) in pats.iter().zip(elem_types.iter()) {
                    let et_resolved = et.apply_subst(&subst).demote_skolems(&givens);
                    let (tp, ps, g) = self.check_pattern(p, &et_resolved, env)?;
                    subst = subst.compose(&ps);
                    Self::extend_givens(&mut givens, g);
                    tpats.push(tp);
                }
                Ok((TPattern::Tuple(tpats), subst, givens))
            }
        }
    }

    /// Raise the wanted `class ty` where inference stands: at the
    /// expression being inferred (`arising_at`), under what the enclosing
    /// pattern matches give (`region`).
    pub(super) fn want(&mut self, class: String, ty: Ty) {
        self.wanted.push(Wanted { class, ty, span: self.arising_at, givens: self.region.clone() });
    }

    /// Run `f` under the givens of one more pattern match: the equalities
    /// `eqs` it proved and the class constraints `classes` its
    /// constructors' contexts state. Everything `f` raises — a class
    /// constraint (`want`), an equality that waits — carries them.
    pub(super) fn with_givens<T>(
        &mut self,
        eqs: &SkolemMap,
        classes: Vec<ClassGiven>,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if eqs.is_empty() && classes.is_empty() {
            return f(self);
        }
        let outer_eqs = self.eq_givens.clone();
        let outer_classes = self.class_givens.len();
        let outer_region = self.region.take();
        Self::extend_givens(&mut self.eq_givens, eqs.clone());
        self.class_givens.extend(classes);
        self.region = Some(std::rc::Rc::new(Givens {
            eqs: self.eq_givens.clone(),
            classes: self.class_givens.clone(),
        }));
        let out = f(self);
        self.eq_givens = outer_eqs;
        self.class_givens.truncate(outer_classes);
        self.region = outer_region;
        out
    }

    /// Run `f` as the right-hand side the patterns checked since
    /// `pat_mark` guard (a clause's body, guards and where-bindings; a
    /// case alternative; a local equation's body): under the equalities
    /// `eqs` those patterns proved and the class constraints their
    /// constructors' contexts give (`pat_givens` from `pat_mark` on).
    pub(super) fn in_region<T>(
        &mut self,
        eqs: &SkolemMap,
        pat_mark: usize,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let classes = self.pat_givens.split_off(pat_mark.min(self.pat_givens.len()));
        self.with_givens(eqs, classes, f)
    }

    /// Add the givens of a nested pattern to its enclosing match's. The
    /// nested pattern was checked with the enclosing givens already applied
    /// to its expected type, so the two sets refine disjoint skolems; an
    /// earlier image may still mention a skolem the nested pattern refines
    /// (`a ~ [b]` then `b ~ Int`), so the earlier images are resolved
    /// through the new givens.
    pub(super) fn extend_givens(acc: &mut SkolemMap, new: SkolemMap) {
        if new.is_empty() {
            return;
        }
        for img in acc.values_mut() {
            *img = img.demote_skolems(&new);
        }
        acc.extend(new);
    }

    /// `env` as one match branch sees it: the accumulated substitution
    /// applied, then the branch's GADT givens (`TypeEnv::refined`). With no
    /// givens this is `TypeEnv::applied`'s borrow-when-unchanged fast path.
    fn branch_env<'a>(env: &'a TypeEnv, subst: &Subst, givens: &SkolemMap) -> std::borrow::Cow<'a, TypeEnv> {
        let applied = env.applied(subst);
        if givens.is_empty() {
            applied
        } else {
            std::borrow::Cow::Owned(applied.refined(givens))
        }
    }

    // --- Expression inference (returns typed expr) ---

    /// Depth-guard wrapper around `infer_expr_inner`: expression inference
    /// recurses along the desugared expression structure, whose depth is not
    /// bounded by the parser (a 10,000-element list literal is flat source
    /// but a 10,000-deep cons chain here). Past the limit the walk stops with
    /// a clean diagnostic BEFORE recursing deeper, so it can never overflow
    /// the native stack. See `crate::MAX_NESTING_DEPTH` /
    /// `crate::COMPILER_STACK_SIZE` for how limit and stack are calibrated.
    ///
    /// Position markers (`Expr::Spanned`) are taken off HERE, not by a
    /// recursive call: a marker is not a level of the expression, so it
    /// costs neither nesting depth nor stack. What arises while the marked
    /// expression is inferred arises at the marker (`arising_at`), and the
    /// marker is gone from the typed tree.
    pub(super) fn infer_expr(&mut self, expr: &Expr, env: &TypeEnv) -> Result<(TExpr, Ty, Subst), DiagnosticKind> {
        let mark = self.pending_mark();
        let outer = self.arising_at;
        let outer_at = self.expr_at;
        if let Some(start) = expr.start() {
            self.expr_at = Some(start);
        }
        let inner = self.enter_marked(expr);
        let r = if self.expr_depth >= crate::MAX_NESTING_DEPTH {
            Err(Self::expr_too_deep())
        } else {
            self.expr_depth += 1;
            let r = self.infer_expr_inner(inner, env);
            self.expr_depth -= 1;
            r
        };
        self.expr_at = outer_at;
        // Where this expression is, should its check have failed: where it
        // begins, or — a compound the compiler wrote, an expression whose
        // marker a caller took off — the innermost marked expression it
        // stands in.
        let here = expr.start().or(self.arising_at);
        self.arising_at = outer;
        match r {
            // The typed expression remembers where it begins (`TExpr::span`).
            // (Its own marker only: an unmarked compound begins where its
            // leftmost part does, which that part says.)
            Ok((te, ty, s)) => Ok((te.at(Self::marker_of(expr)), ty, s)),
            // Outside the check of a definition the error is the caller's.
            Err(e) if self.ctx_stack.is_empty() => {
                self.blame(expr.start());
                Err(e)
            }
            // The error is at the innermost expression whose inference
            // failed (`error_span`): this one, unless a part of it has
            // said so first. It is reported here and the expression is
            // the marker from here on (`recover`).
            Err(e) => {
                let ty = self.recover(e, mark, here);
                Ok((TExpr::new(TExprKind::Var("error".into()), ty.clone()), ty, Subst::empty()))
            }
        }
    }

    /// The position marker `expr` itself carries, if it is marked.
    fn marker_of(expr: &Expr) -> Option<Span> {
        match expr {
            Expr::Spanned(span, _) => Some(*span),
            _ => None,
        }
    }

    /// `expr` under its position markers, with the innermost marker's
    /// position made the current one (`arising_at`; the caller restores it).
    fn enter_marked<'e>(&mut self, expr: &'e Expr) -> &'e Expr {
        let mut e = expr;
        while let Expr::Spanned(span, inner) = e {
            self.arising_at = Some(*span);
            e = inner;
        }
        e
    }

    /// The "expression nested too deeply" diagnostic shared by `infer_expr`
    /// and `check_expr_typed`.
    fn expr_too_deep() -> DiagnosticKind {
        DiagnosticKind::Other(format!(
            "expression nested too deeply (limit {}): the compiler walks \
             expressions with bounded recursion so it can report this error \
             instead of crashing; note that a long chain also counts — a list \
             literal nests one level per element, an operator chain one level \
             per operand — so split the expression into smaller definitions",
            crate::MAX_NESTING_DEPTH
        ))
    }

    fn infer_expr_inner(&mut self, expr: &Expr, env: &TypeEnv) -> Result<(TExpr, Ty, Subst), DiagnosticKind> {
        match expr {
            Expr::Spanned(..) => unreachable!("`infer_expr` takes the position markers off"),
            Expr::Var(name) => {
                if let Some(scheme) = env.lookup(name) {
                    let scheme = scheme.clone();
                    let (ty, inst_map) = self.instantiate_with_map(&scheme);
                    self.emit_use_constraints(name, &inst_map);
                    self.emit_scheme_context(&scheme, &inst_map);
                    self.note_local_instance(&scheme, &inst_map);
                    Ok((TExpr::new(TExprKind::Var(name.clone()), ty.clone()), ty, Subst::empty()))
                } else if let Some(con) = self.existential_fields.get(name) {
                    // The field exists, but its type is existential — a
                    // selector would hand the hidden type to any caller,
                    // outside every match scope.
                    Err(DiagnosticKind::Other(format!(
                        "Field '{}' of constructor '{}' has an existential type, so it has no selector function: the field's type was erased when the value was packed, and a selector would carry it out of the pattern match that is the only place it may be used. Pattern-match the constructor positionally instead ('case v of {} x -> …')",
                        name, con, con)))
                } else if let Some(kind) = self.scope_error(name) {
                    // A reference import resolution found no declaration
                    // for in its module's scope (hidden, ambiguous, …).
                    Err(kind)
                } else {
                    Err(DiagnosticKind::UnboundVariable(name.clone()))
                }
            }
            Expr::Con(name) => {
                let con_key = name.to_string();
                if let Some(scheme) = env.lookup(&con_key) {
                    let scheme = scheme.clone();
                    let (ty, inst_map) = self.instantiate_with_map(&scheme);
                    // Applying a constructor OWES its context at the
                    // types of this use (`Ev :: Ev Maybe` needs
                    // `Applicative Maybe`; packing into `forall a. Show a
                    // => Showable a` needs `Show` of the packed type):
                    // construction is where the evidence the value carries
                    // is taken, and for an existential variable the only
                    // moment its type is known at all. Each constraint is
                    // a wanted at the instantiation of its argument.
                    if let Some(ci) = self.constructors.get(&con_key)
                        && !ci.context.is_empty()
                    {
                        let inst = Subst::from_map(inst_map.clone());
                        let owed: Vec<(String, Ty)> = ci.context.iter()
                            .map(|(class, arg)| (class.clone(), arg.apply_subst(&inst)))
                            .collect();
                        for (class, at) in owed {
                            self.want(class, at);
                        }
                    }
                    Ok((TExpr::new(TExprKind::Con(con_key), ty.clone()), ty, Subst::empty()))
                } else {
                    Err(self.unbound_constructor(name))
                }
            }
            Expr::Lit(lit) => {
                // Numeric literals are polymorphic (GHC): an integer literal is
                // `Num a => a` (via `fromInteger`), a fractional literal is
                // `Fractional a => a` (via `fromRational`). We give the literal a
                // fresh type variable and emit the corresponding wanted; the
                // variable is later unified with the surrounding concrete type,
                // or resolved by defaulting (Integer, then Number) if it stays
                // free. The TIR keeps the raw literal — at a concrete Int or
                // Number type `fromInteger`/`fromRational` is the identity and is
                // erased in codegen; only a user Num type materialises the call
                // (see the monomorphizer's Lit handling).
                match lit {
                    Literal::Integer(_) | Literal::BigInteger(_) => {
                        let ty = self.fresh_var("_lit");
                        if let Ty::Var(v) = &ty {
                            self.want("Num".to_string(), Ty::Var(v.clone()));
                        }
                        Ok((TExpr::new(TExprKind::Lit(Self::convert_literal(lit)), ty.clone()), ty, Subst::empty()))
                    }
                    Literal::Number(_) => {
                        let ty = self.fresh_var("_lit");
                        if let Ty::Var(v) = &ty {
                            self.want("Fractional".to_string(), Ty::Var(v.clone()));
                        }
                        Ok((TExpr::new(TExprKind::Lit(Self::convert_literal(lit)), ty.clone()), ty, Subst::empty()))
                    }
                    _ => {
                        let ty = self.literal_type(lit);
                        Ok((TExpr::new(TExprKind::Lit(Self::convert_literal(lit)), ty.clone()), ty, Subst::empty()))
                    }
                }
            }
            Expr::App(func, arg) => {
                let (tf, ta, final_ty, subst) = self.infer_app(func, arg, env, None)?;
                Ok((
                    TExpr::new(TExprKind::App(Box::new(tf), Box::new(ta)), final_ty.clone()),
                    final_ty,
                    subst,
                ))
            }
            Expr::InfixApp { op, op_at, lhs, rhs } => {
                // Detect bind chains (from do-blocks) and process iteratively
                // to avoid stack overflow on deeply nested expressions.
                if (op == ">>=" || op == ">>") && self.is_bind_chain(rhs) {
                    return self.infer_bind_chain(expr, env);
                }

                // `f $ x` is typed exactly like `f x`, as GHC types it: the
                // one route besides direct application by which an argument
                // reaches a higher-rank parameter (`runST $ do …`,
                // `applyBoth $ id`). Typed as an application of `$`'s own
                // type `(a -> b) -> a -> b`, the parameter's `forall` would
                // have to instantiate `a`, which the unifier refuses. The
                // arrow is `$`'s own (`Many`): a `%1` function is no
                // argument for `$`, in GHC either. The TIR keeps the
                // InfixApp node codegen expects. Only the Prelude's `$`
                // (recognized by its scheme; a program cannot redefine the
                // name at the top level, and a local binder of it is
                // respelled by import resolution) is typed this way.
                if op == "$" && env.lookup(op).is_some_and(is_prelude_dollar) {
                    let (tf, ta, ty, subst) = self.infer_app(lhs, rhs, env, Some(Mult::Many))?;
                    return Ok((
                        TExpr::new(TExprKind::InfixApp {
                            op: op.clone(), lhs: Box::new(tf), rhs: Box::new(ta),
                        }, ty.clone()),
                        ty, subst,
                    ));
                }

                // Desugar to App(App(op, lhs), rhs) for type inference. The
                // operator is marked where it stands, so what arises from
                // it alone — its class constraints, a scope error — is
                // reported there, and the application where its left
                // operand begins, which is where the infix expression does.
                let op_expr = if env.lookup(op).is_some() {
                    Expr::Var(op.clone())
                } else {
                    Expr::OpFunc(op.clone())
                };
                let op_expr = match op_at {
                    Some(at) => op_expr.at(*at),
                    None => op_expr,
                };
                let start = lhs.start();
                let desugared = Expr::App(
                    Box::new(Expr::App(Box::new(op_expr), Box::new(*lhs.clone()))),
                    Box::new(*rhs.clone()),
                );
                let desugared = match start {
                    Some(start) => desugared.at(start),
                    None => desugared,
                };
                let (te, ty, subst) = self.infer_expr(&desugared, env)?;
                // Reconstruct as InfixApp in the TIR for codegen. App
                // inference on the two-argument desugaring always yields
                // App(App(op, lhs), rhs) today; the non-App arms rebuild the
                // inferred TIR as-is (NOT re-infer — a second inference pass
                // would emit every wanted constraint twice) in case a future
                // App special case returns another node kind.
                match te.kind {
                    TExprKind::App(f, rhs_t) => {
                        let f_ty = f.ty.clone();
                        match f.kind {
                            TExprKind::App(_, lhs_t) => Ok((
                                TExpr::new(TExprKind::InfixApp {
                                    op: op.clone(), lhs: lhs_t, rhs: rhs_t,
                                }, ty.clone()),
                                ty, subst,
                            )),
                            inner => Ok((
                                TExpr::new(TExprKind::App(
                                    Box::new(TExpr::new(inner, f_ty)),
                                    rhs_t,
                                ), ty.clone()),
                                ty, subst,
                            )),
                        }
                    }
                    kind => Ok((TExpr::new(kind, ty.clone()), ty, subst)),
                }
            }
            Expr::OpChain(_) | Expr::Section { .. } => unreachable!("{}", crate::fixity::UNGROUPED),
            Expr::Negate(inner) => {
                let (te, ty, s) = self.infer_expr(inner, env)?;
                // Unary minus is GHC's `negate`, a Num method: `-x` at a
                // non-Num type must be rejected here (No instance for
                // `Num Bool`), not crash in the emitted Lua arithmetic.
                // Same wanted the numeric-literal arms push; an unresolved
                // inner type flows into numeric defaulting like theirs.
                self.want("Num".to_string(), ty.clone());
                Ok((TExpr::new(TExprKind::Negate(Box::new(te)), ty.clone()), ty, s))
            }
            Expr::Lambda { params, body } => {
                let mut local_env = env.clone();
                let mut param_info = Vec::new();
                for param in params {
                    let param_ty = self.fresh_var("_l");
                    // Each lambda arrow gets a fresh multiplicity variable so
                    // the lambda can be used at a `%1` type: checking it
                    // against `a %1 -> b` binds the variable to One, and the
                    // linear-usage pass then reads the resolved arrow to know
                    // the binder must be consumed exactly once (usage.rs).
                    let mult = self.fresh_mult();
                    if param != "_" {
                        local_env.insert(param.clone(), Scheme::lambda(param_ty.clone()));
                    }
                    param_info.push((param.clone(), param_ty, mult));
                }
                let (tbody, body_ty, subst) = self.infer_expr(body, &local_env)?;
                let func_ty = param_info.iter().rev().fold(body_ty, |acc, (_, pt, m)| {
                    Ty::arrow_m(pt.apply_subst(&subst), acc, *m)
                });
                let typed_params: Vec<(String, Ty)> = param_info.iter()
                    .map(|(n, t, _)| (n.clone(), t.apply_subst(&subst)))
                    .collect();
                Ok((
                    TExpr::new(TExprKind::Lambda { params: typed_params, body: Box::new(tbody) }, func_ty.clone()),
                    func_ty, subst,
                ))
            }
            Expr::If { cond, then_branch, else_branch } => {
                let (tc, cond_ty, s1) = self.infer_expr(cond, env)?;
                let sb = self.unify_at(&cond_ty, &Ty::Con("Bool".into()), cond.fault())?;
                let s1 = s1.compose(&sb);
                let env2 = env.applied(&s1);
                let (tt, then_ty, s2) = self.infer_expr(then_branch, &env2)?;
                let env3 = env2.applied(&s2);
                let (te, else_ty, s3) = self.infer_expr(else_branch, &env3)?;
                // then/else agree cleanly on their own; a mismatch reconciling
                // them belongs at the else branch, not the clause head.
                let s4 = self.unify_at(&then_ty.apply_subst(&s3), &else_ty, else_branch.fault())?;
                let final_ty = then_ty.apply_subst(&s3).apply_subst(&s4);
                Ok((
                    TExpr::new(TExprKind::If {
                        cond: Box::new(tc), then_branch: Box::new(tt), else_branch: Box::new(te),
                    }, final_ty.clone()),
                    final_ty, s1.compose(&s2).compose(&s3).compose(&s4),
                ))
            }
            Expr::Case { scrutinee, branches } => self.check_case(scrutinee, branches, None, env),
            Expr::Let { .. } => {
                // Process the whole spine of directly nested `let`s
                // ITERATIVELY, threading one owned environment and one
                // accumulated substitution along it. A do-block whose
                // statements are all `let`s desugars to one nested `Expr::Let`
                // per statement; recursing per level cloned the environment
                // and re-composed the inner substitution at every step, which
                // made such blocks quadratic to typecheck (and burned nesting
                // depth linearly). This mirrors `infer_bind_chain`'s iterative
                // handling of `>>=` chains, including how it threads the
                // accumulated substitution through `infer_let_group`.
                let mut env_acc = env.clone();
                let mut subst = AccSubst::new();
                let mut tgroups: Vec<Vec<TLocalDef>> = Vec::new();
                let mut cur: &Expr = expr;
                while let Expr::Let { binds, body } = cur {
                    let (tbinds, new_env, new_subst) =
                        self.infer_let_group(binds, env_acc, subst)?;
                    env_acc = new_env;
                    subst = new_subst;
                    tgroups.push(tbinds);
                    cur = body;
                }
                let (tbody, body_ty, s) = self.infer_expr(cur, &env_acc)?;
                subst.compose_with(&s);
                // Rebuild the nested TIR lets bottom-up; every level of the
                // spine has the innermost body's type.
                let mut te = tbody;
                for tbinds in tgroups.into_iter().rev() {
                    te = TExpr::new(
                        TExprKind::Let { binds: tbinds, body: Box::new(te) },
                        body_ty.clone(),
                    );
                }
                Ok((te, body_ty, subst.into_subst()))
            }
            Expr::Do(_) => unreachable!("Do should be desugared to >>= before type checking"),
            Expr::Paren(inner) => {
                let (te, ty, s) = self.infer_expr(inner, env)?;
                Ok((TExpr::new(TExprKind::Paren(Box::new(te)), ty.clone()), ty, s))
            }
            Expr::OpFunc(op) => {
                if let Some(scheme) = env.lookup(op) {
                    let scheme = scheme.clone();
                    // A first-class operator section is a USE of the operator
                    // like any Var: its class constraints must be emitted on
                    // the instantiation, or `zipWith (+) [True] [False]`
                    // typechecks (the bare instantiate dropped the Num
                    // context) and crashes in the emitted Lua arithmetic.
                    let (ty, inst_map) = self.instantiate_with_map(&scheme);
                    self.emit_use_constraints(op, &inst_map);
                    self.emit_scheme_context(&scheme, &inst_map);
                    self.note_local_instance(&scheme, &inst_map);
                    Ok((TExpr::new(TExprKind::OpFunc(op.clone()), ty.clone()), ty, Subst::empty()))
                } else if let Some(kind) = self.scope_error(op) {
                    // A hidden or ambiguous operator, like a Var.
                    Err(kind)
                } else {
                    Err(DiagnosticKind::UnboundVariable(format!("({})", op)))
                }
            }
            Expr::Ascription(inner, declared_ty) => {
                // The ascribed type is user-written type syntax like any
                // signature: it must be a well-kinded complete type
                // (`x :: Maybe` or `xs :: [] Int Int` is a kind
                // error, not a unification puzzle).
                self.check_type_kind(declared_ty, "a type ascription");
                let expected = self.ast_type_to_ty(declared_ty);
                // A variable an enclosing signature's written `forall`
                // scopes over this expression is that definition's
                // variable (`scoped_tyvars`), not one the ascription
                // quantifies.
                let (scoped, _) = self.scoped_subst(&expected);
                let expected = expected.apply_subst(&scoped);
                let expected = self.freshen_sig_type(&expected);
                // An ascription's type variables are RIGID: `(5 :: a)`
                // claims the expression has EVERY type `a`, which only a
                // genuinely polymorphic expression satisfies — GHC rejects
                // it (`a` is universally quantified at the ascription).
                // Freshening them flexible let the variable unify with the
                // literal's type and numeric defaulting then accepted it.
                // Each variable becomes a skolem with no givens, so a class
                // wanted landing on it fails with the rigid-variable
                // provenance note. Once the expression has been checked
                // against the rigid type, the ascription's variables are
                // INSTANTIATED afresh for the use — `(id :: a -> a) 5` is
                // legal in GHC (the ascription quantifies `a`), and used to
                // be rejected here as "cannot match rigid 'a' with Int".
                let mut sk_map = HashMap::new();
                let mut demote: HashMap<u32, Ty> = HashMap::new();
                let scoped_flexible = self.scoped_flexible_vars();
                for v in expected.free_vars() {
                    // (A scoped variable of an enclosing local signature
                    // is not the ascription's to quantify.)
                    if scoped_flexible.contains(&v) {
                        continue;
                    }
                    let sk_id = self.next_var;
                    self.next_var += 1;
                    // Display by the SOURCE name (trim the freshener's id
                    // digits) so the diagnostic prints what the user wrote.
                    let sname = v.stem().to_string();
                    sk_map.insert(v.clone(), Ty::Skolem(sname.clone(), sk_id));
                    self.existential_skolems.insert(sk_id, ExSkolemInfo {
                        var: sname,
                        con: "a type ascription".to_string(),
                        givens: vec![],
                        origin: SkolemOrigin::Ascription,
                    });
                    // The fresh flexible variable each skolem becomes for
                    // the use of the ascribed value.
                    let fresh_id = self.next_var;
                    self.next_var += 1;
                    demote.insert(sk_id, Ty::Var(TyVar { name: v.name.clone(), id: fresh_id }));
                }
                let expected = expected.apply_subst(&Subst::from_map(sk_map));
                let (te, inferred, subst) = self.infer_expr(inner, env)?;
                let s = self.unify(&inferred, &expected)?;
                let full_subst = subst.compose(&s);
                // Instantiate: the checked value's type and TIR carry the
                // fresh variables. A class constraint the inner expression
                // emitted ON the skolem stays on it and is reported as
                // rigid (`(show :: a -> String)` needs `Show a` — GHC
                // rejects it too).
                let final_ty = inferred.apply_subst(&s).demote_skolems(&demote);
                let mut resolved_te = te.apply_subst(&full_subst);
                if !demote.is_empty() { resolved_te.demote_skolems(&demote); }
                Ok((resolved_te, final_ty, full_subst))
            }
            Expr::RecordCon { constructor, fields } => {
                // Desugar to positional application by reordering fields
                // to match the data declaration order
                if !self.constructors.contains_key(constructor) {
                    return Err(self.unbound_constructor(constructor));
                }
                let desugared = match self.con_record_fields.get(constructor).cloned() {
                    Some(names) => self.record_construction(constructor, &names, fields)?,
                    None => self.fieldless_construction(constructor, fields)?,
                };
                self.infer_expr(&desugared, env)
            }
            Expr::RecordUpdate { expr, updates } => self.record_update(expr, updates, env),
            Expr::Tuple(elems) => {
                let mut telems = Vec::new();
                let mut elem_types = Vec::new();
                let mut subst = Subst::empty();
                for e in elems {
                    let env2 = env.applied(&subst);
                    let (te, ty, s) = self.infer_expr(e, &env2)?;
                    subst = subst.compose(&s);
                    elem_types.push(ty);
                    telems.push(te);
                }
                let tuple_ty = Ty::Tuple(elem_types);
                Ok((TExpr::new(TExprKind::Tuple(telems), tuple_ty.clone()), tuple_ty, subst))
            }
        }
    }

    /// Is `expr` the continuation of a bind chain, i.e. the ONE-parameter
    /// lambda the do-block desugarer produces for `x <- m; rest` (or `\_ ->`
    /// for `m; rest`), whose body is the next statement's `>>=`/`>>`? A
    /// lambda with more parameters is a user-written continuation function
    /// (`m >>= \x y -> …`) and is typed by the ordinary infix rule — the
    /// flattener binds exactly one parameter per statement, so admitting a
    /// two-parameter lambda here silently dropped its second parameter
    /// (unbound, or resolving to an outer binder of the same name) where GHC
    /// reports the type error.
    pub(super) fn is_bind_chain(&self, expr: &Expr) -> bool {
        match expr.unspanned() {
            Expr::Lambda { params, body } if params.len() == 1 => {
                match body.unspanned() {
                    Expr::InfixApp { op, .. } if op == ">>=" || op == ">>" => true,
                    Expr::Let { body, .. } => matches!(body.unspanned(),
                        Expr::InfixApp { op, .. } if op == ">>=" || op == ">>"),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Type-check a bind chain iteratively. Flattens the right-spine of
    /// InfixApp(>>=)/InfixApp(>>)/Let into a heap-allocated Vec and processes
    /// each statement in a loop, avoiding deep stack recursion.
    pub(super) fn infer_bind_chain(&mut self, expr: &Expr, env: &TypeEnv) -> Result<(TExpr, Ty, Subst), DiagnosticKind> {
        // Flatten the bind chain into a list of statements
        enum BindStmt<'a> {
            Bind { op: &'a str, lhs: &'a Expr, param: &'a str, },
            Let { binds: &'a [LocalDef] },
        }

        let mut stmts: Vec<BindStmt> = Vec::new();
        let mut current = expr;

        loop {
            match current.unspanned() {
                Expr::InfixApp { op, lhs, rhs, .. } if op == ">>=" || op == ">>" => {
                    // A one-parameter lambda is the desugarer's continuation
                    // (see is_bind_chain); anything else — including a
                    // multi-parameter lambda — is the chain's terminal.
                    if let Expr::Lambda { params, body } = rhs.unspanned()
                        && let [param] = params.as_slice()
                    {
                        stmts.push(BindStmt::Bind { op, lhs, param });
                        current = body;
                        continue;
                    }
                    // Non-lambda RHS: a first-class use of the operator —
                    // `m >>= f` applies a continuation FUNCTION, `a >> b`
                    // sequences two action expressions. Either way the whole
                    // InfixApp is the chain's TERMINAL, typed below by the
                    // ordinary infix rule (the same one that types it at top
                    // level). It must NOT be flattened into one more
                    // statement: doing so made the rhs the terminal, so a
                    // final `step 1 >>= print` after another do-statement
                    // unified `print`'s function type with the do-block's
                    // monad ("Cannot unify 'IO a' with 'b -> IO ()'"), and a
                    // final `a >> b` forced `>>`'s second argument against a
                    // synthetic continuation arrow ("'IO a' with 'b -> c'").
                    break;
                }
                Expr::Let { binds, body } => {
                    stmts.push(BindStmt::Let { binds });
                    current = body;
                    continue;
                }
                _ => break,
            }
        }

        // Process each statement iteratively. The substitution accumulates
        // once per statement, so it uses the indexed accumulator (AccSubst):
        // composing through the plain representation re-walks the whole
        // accumulated map each step, which is quadratic over a long chain.
        let mut local_env = env.clone();
        let mut subst = AccSubst::new();
        // Collect typed results to reconstruct bottom-up
        struct TypedBind {
            op: String,
            lhs_te: TExpr,
            param: String,
            param_ty: Ty,
            /// The `m b` result type of this bind (the type of the whole
            /// `lhs >>= \param -> rest`). Unified with the continuation's
            /// type in the backward pass below.
            result_ty: Ty,
        }
        enum TypedStmt {
            Bind(Box<TypedBind>),
            Let(Vec<TLocalDef>),
        }
        let mut typed_stmts: Vec<TypedStmt> = Vec::new();

        for stmt in &stmts {
            match stmt {
                BindStmt::Bind { op, lhs, param } => {
                    // Type-check: lhs >>= \param -> rest
                    // Desugar the single InfixApp to App(App(op, lhs), rhs_placeholder)
                    let op_expr = if local_env.lookup(op).is_some() {
                        Expr::Var(op.to_string())
                    } else {
                        Expr::OpFunc(op.to_string())
                    };
                    // Infer op type
                    let (_top, op_ty, s_op) = self.infer_expr(&op_expr, &local_env)?;
                    subst.compose_with(&s_op);
                    local_env.apply_subst_mut(&s_op);

                    // Infer lhs type
                    let (tlhs, lhs_ty, s_lhs) = self.infer_expr(lhs, &local_env)?;
                    subst.compose_with(&s_lhs);
                    local_env.apply_subst_mut(&s_lhs);

                    // Unify: op_ty ~ lhs_ty -> (param_ty -> result_ty) -> result_ty
                    let param_ty = self.fresh_var("_bp");
                    let result_ty = self.fresh_var("_br");
                    let op_ty = op_ty.apply_subst(&s_lhs);
                    let expected_op = Ty::arrow(lhs_ty, Ty::arrow(
                        Ty::arrow(param_ty.clone(), result_ty.clone()),
                        result_ty.clone(),
                    ));
                    // A statement that is no action of the block's monad
                    // is where the error is.
                    let s_unify = self.unify_at(&op_ty, &expected_op, lhs.fault())?;
                    subst.compose_with(&s_unify);
                    local_env.apply_subst_mut(&s_unify);
                    let bound_ty = param_ty.apply_subst(&s_unify);

                    // Bind parameter
                    if *param != "_" {
                        local_env.insert(param.to_string(), Scheme::lambda(bound_ty.clone()));
                    }

                    typed_stmts.push(TypedStmt::Bind(Box::new(TypedBind {
                        op: op.to_string(),
                        lhs_te: tlhs,
                        param: param.to_string(),
                        param_ty: bound_ty,
                        result_ty,
                    })));
                }
                BindStmt::Let { binds } => {
                    let (tbinds, new_env, new_subst) =
                        self.infer_let_group(binds, local_env, subst)?;
                    subst = new_subst;
                    local_env = new_env;
                    typed_stmts.push(TypedStmt::Let(tbinds));
                }
            }
        }

        // Type-check the terminal expression
        let (te_terminal, terminal_ty, s_term) = self.infer_expr(current, &local_env)?;
        subst.compose_with(&s_term);

        // Backward pass: unify each bind's result type with the type of its
        // continuation (the rest of the chain). For `lhs >>= \p -> rest` the
        // bind's `m b` result IS the type of `rest`, so the do-block's monad
        // flows both ways along the chain. Without this, a bind whose lhs
        // doesn't pin the monad by itself (e.g. `x <- fmap f (pure 1)`) stays
        // polymorphic when later statements are the only thing that determine
        // the monad, and monomorphization can't resolve the class methods.
        // The non-chain (short do-block) path gets this unification for free
        // from the general App rule; this restores it for the iterative path.
        // A `let` statement is transparent here: `let ... in rest` has the
        // type of `rest`.
        let mut cont_ty = terminal_ty.clone();
        // Where the continuation of the bind at hand begins: the statement
        // after it, which is what does not fit when the two disagree.
        let mut cont_at = current.start();
        for (tstmt, stmt) in typed_stmts.iter().zip(&stmts).rev() {
            if let (TypedStmt::Bind(tb), BindStmt::Bind { lhs, .. }) = (tstmt, stmt) {
                let rt = tb.result_ty.apply_subst(&subst);
                let s = self.unify_at(&rt, &cont_ty.apply_subst(&subst), cont_at)?;
                subst.compose_with(&s);
                cont_ty = rt.apply_subst(&s);
                cont_at = lhs.start();
            }
        }

        // Reconstruct the nested TExpr bottom-up, applying the final
        // substitution to all stored expressions so that type variables
        // resolved later in the chain are propagated back.
        let mut result_te = te_terminal.apply_subst(&subst);
        let mut result_ty = terminal_ty.apply_subst(&subst);

        for tstmt in typed_stmts.into_iter().rev() {
            match tstmt {
                TypedStmt::Bind(tb) => {
                    let param_ty = tb.param_ty.apply_subst(&subst);
                    let lambda_ty = Ty::arrow(param_ty.clone(), result_ty.clone());
                    let lambda = TExpr::new(
                        TExprKind::Lambda {
                            params: vec![(tb.param, param_ty)],
                            body: Box::new(result_te),
                        },
                        lambda_ty.clone(),
                    );
                    let infix_ty = result_ty.clone();
                    result_te = TExpr::new(
                        TExprKind::InfixApp {
                            op: tb.op,
                            lhs: Box::new(tb.lhs_te.apply_subst(&subst)),
                            rhs: Box::new(lambda),
                        },
                        infix_ty.clone(),
                    );
                    result_ty = infix_ty;
                }
                TypedStmt::Let(binds) => {
                    let let_ty = result_ty.clone();
                    let binds = binds.into_iter().map(|b| TLocalDef {
                        name: b.name,
                        patterns: b.patterns.into_iter().map(|p| p.apply_subst(&subst)).collect(),
                        body: b.body.apply_subst(&subst),
                        scheme: b.scheme.map(|mut s| { s.ty = s.ty.apply_subst(&subst); s }),
                    }).collect();
                    result_te = TExpr::new(
                        TExprKind::Let { binds, body: Box::new(result_te) },
                        let_ty,
                    );
                }
            }
        }

        Ok((result_te, result_ty, subst.into_subst()))
    }

    // Depth-guard wrapper; see `infer_expr`. Bidirectional checking recurses
    // into itself (lambda bodies, branches) without passing through
    // `infer_expr`, so it maintains the same counter.
    /// A case expression: INFERRED when `expected` is `None` (the result
    /// type is a fresh variable every branch unifies with) or CHECKED
    /// against a known result type. The two differ only for a branch whose
    /// pattern refines a GADT index (`check_pattern`'s givens): the branch
    /// is checked in a view of the environment and of the result type with
    /// the refinement applied — `case e of I n -> n` against a result type
    /// `a` with `e :: E a` checks `n :: Int` against `Int`, since `a ~ Int`
    /// holds there — and the refinement goes no further than the branch.
    /// Only a KNOWN result type can be refined; inferring one makes the
    /// first refined branch's concrete type the case's result (GHC rejects
    /// the shape outright: the result variable is untouchable under the
    /// local equality), which a second branch at another index then
    /// contradicts. Checking mode reaches a case through every result
    /// position the checker propagates an expected type to
    /// (`check_expr_typed`): a clause body or guard body, the branches of
    /// an if or case, the body of a let, a pattern-guard join point.
    fn check_case(
        &mut self,
        scrutinee: &Expr,
        branches: &[CaseBranch],
        expected: Option<&Ty>,
        env: &TypeEnv,
    ) -> Result<(TExpr, Ty, Subst), DiagnosticKind> {
        // A case without alternatives (`case v of {}`, GHC's EmptyCase) is
        // checked as written — a scrutinee, no branch, any result type —
        // and whether the EMPTY alternative list covers the scrutinee's
        // type is judged below. The typed tree keeps it that way only
        // until the binding's usage check has read it
        // (`lower_match_failures`).
        let written_empty = branches.is_empty();
        let (ts, scrut_ty, s1) = self.infer_expr(scrutinee, env)?;
        let checking = expected.is_some();
        let result_ty = match expected {
            Some(t) => t.clone(),
            None => self.fresh_var("_c"),
        };
        let mut subst = s1;
        let mut tbranches = Vec::new();
        // Has some branch refined the scrutinee's index so far? With the
        // result type INFERRED, that is the cause of a later mismatch
        // against it (see `inferred_result_refinement_note`).
        let mut refined = false;

        for branch in branches {
            // Cow fast path (see `TypeEnv::applied`): the whole env
            // is rebuilt only when the accumulated substitution
            // actually touches it — `to_mut` clones on first
            // pattern binding, so branch-local bindings still never
            // leak into the next branch's env.
            let mut branch_env = env.applied(&subst);
            let scrut_ty = scrut_ty.apply_subst(&subst);
            // Any existential skolem this branch's pattern mints must
            // stay inside the branch; snapshot to check that below.
            let skolems_before = self.pattern_skolems.len();
            let pat_mark = self.pat_givens.len();
            let (tp, pat_subst, givens) =
                self.check_pattern(&branch.pattern, &scrut_ty, branch_env.to_mut())?;
            subst = subst.compose(&pat_subst);
            refined |= !givens.is_empty();

            // A branch may carry guards (`pat | g1 -> e1 | g2 -> e2`).
            // Each guard condition must be Bool and each guard body must
            // agree with the case result type, exactly as for function
            // clause guards. When guards are present the branch body is
            // structurally absent (`None`) — the guard chain IS the
            // body.
            debug_assert!(
                branch.guards.is_empty() == branch.body.is_some(),
                "case branch violates the body/guards exclusion                          (guards: {}, body: {})",
                branch.guards.len(),
                if branch.body.is_some() { "Some" } else { "None" },
            );
            // What the pattern gives — its refinements, its constructors'
            // contexts — holds for the branch's guards and its body: for
            // every class constraint raised there and every equality
            // deferred there (`Wanted::givens`, `WantedEq::givens`).
            let rhs = self.in_region(&givens, pat_mark, |ck| -> Result<(Vec<TGuard>, Option<TExpr>), DiagnosticKind> {
                let mut tguards = Vec::new();
                for guard in &branch.guards {
                    let genv = Self::branch_env(&branch_env, &subst, &givens);
                    let (tcond, cond_ty, gs1) = ck.infer_expr(&guard.condition, &genv)?;
                    let gs2 = ck.unify_at(
                        &cond_ty.apply_subst(&gs1), &Ty::Con("Bool".into()), guard.condition.fault())?;
                    subst = subst.compose(&gs1).compose(&gs2);
                    let genv2 = Self::branch_env(&branch_env, &subst, &givens);
                    let ret = result_ty.apply_subst(&subst).demote_skolems(&givens);
                    let (tgbody, gbs) = ck.check_branch_body(&guard.body, &ret, &genv2, checking, refined)?;
                    subst = subst.compose(&gbs);
                    tguards.push(TGuard { condition: tcond, body: tgbody });
                }

                let tb = match &branch.body {
                    Some(body) => {
                        let benv = Self::branch_env(&branch_env, &subst, &givens);
                        let ret = result_ty.apply_subst(&subst).demote_skolems(&givens);
                        let (tb, body_subst) = ck.check_branch_body(body, &ret, &benv, checking, refined)?;
                        subst = subst.compose(&body_subst);
                        Some(tb)
                    }
                    // A guarded branch: its guard bodies were checked
                    // against the result type above; there is no body.
                    None => None,
                };
                Ok((tguards, tb))
            });
            let (tguards, tb) = rhs?;
            // The case's result outlives the branch, so an unpacked
            // existential's skolem must not appear in it (e.g.
            // `case s of Foo x -> x`). Leaks into longer-lived types
            // that are not the result (an outer binder's type) are
            // caught by the same check at the clause boundary.
            self.check_existential_escape(&result_ty.apply_subst(&subst), skolems_before)?;
            tbranches.push(TCaseBranch { pattern: tp, guards: tguards, body: tb });
        }

        // Coverage of the alternatives, as the program wrote them
        // (`written_rows`).
        let case_patterns: Vec<&Pattern> = branches.iter()
            .map(|b| &b.pattern)
            .collect();
        let resolved_scrut_ty = scrut_ty.apply_subst(&subst);
        let fn_name = self.current_fn.clone().unwrap_or_else(|| "<expr>".into());
        let what = format!("case expression in {}", self.def_named(&fn_name));
        let ctx = self.def_context(&fn_name);
        // At the `case`: the marked expression being inferred (for a case
        // the compiler wrote, the construct it stands for — a lambda over
        // a pattern is marked at its backslash).
        let at = self.arising_at;
        // A case without alternatives has no pattern to read a constructor
        // set from: its coverage is a property of the scrutinee's TYPE
        // alone (`empty_case_witnesses`). A type inference has not fixed
        // yet is judged once the enclosing binding is solved.
        let rejected = if !written_empty {
            let rows = written_rows(branches.iter().map(|b| std::slice::from_ref(&b.pattern)));
            self.report_coverage(&what, ctx, &rows, &[Some(resolved_scrut_ty.clone())], at)
        } else if matches!(type_head(&resolved_scrut_ty), Ty::Var(_)) {
            self.empty_cases.push((resolved_scrut_ty.clone(), self.arising_at));
            false
        } else {
            let missing = self.empty_case_witnesses(&resolved_scrut_ty);
            if !missing.is_empty() {
                self.report_missing_patterns(&what, ctx, &missing, at);
            }
            !missing.is_empty()
        };

        // Every case that leaves the checker is total (the invariant
        // `lower_match_failures` states): one that is not proven so gets
        // the alternative that fails. A rejected case needs none, and a
        // case without alternatives gets its own (`lower_match_failures`).
        if !rejected
            && !written_empty
            && !self.case_is_proven_total(&case_patterns, &tbranches, &resolved_scrut_ty)
        {
            tbranches.push(TCaseBranch::fall_off());
        }

        let final_ty = result_ty.apply_subst(&subst);
        Ok((
            TExpr::new(TExprKind::Case { scrutinee: Box::new(ts), branches: tbranches }, final_ty.clone()),
            final_ty, subst,
        ))
    }

    /// Is every value of `scrut_ty` matched by an alternative that then
    /// yields a result? The proving posture of the coverage matrix over
    /// the alternatives that cannot fall through: one without guards, or
    /// one whose guard chain holds a guard that is always true
    /// (`guard_always_holds`). An alternative whose guards may all fail
    /// proves nothing about the values its pattern matches — GHC tries the
    /// next alternative for them, and past the last one the case fails —
    /// so its row is left out.
    ///
    /// The answer errs to "not proven" only: a case whose guards cover
    /// every value between them (`n | n > 0 -> …; n | n <= 0 -> …`), or
    /// whose coverage rests on a GADT index ruling a nested constructor
    /// out, is total and gets the failing alternative all the same, which
    /// is then never reached.
    fn case_is_proven_total(
        &self,
        patterns: &[&Pattern],
        tbranches: &[TCaseBranch],
        scrut_ty: &Ty,
    ) -> bool {
        let rows: Vec<Vec<&Pattern>> = patterns.iter().zip(tbranches)
            .filter(|(_, b)| b.guards.is_empty() || b.guards.iter().any(|g| guard_always_holds(&g.condition)))
            .map(|(p, _)| vec![*p])
            .collect();
        self.proven_total(&rows, &[Some(scrut_ty.clone())])
    }

    /// The deviation note for a branch body that failed against an
    /// INFERRED case result after some branch refined the scrutinee's GADT
    /// index: the refined branch fixed the result to its concrete type.
    /// GHC solves the outer equalities first, so a later use of the value
    /// (`r` in `ev e = r where r = case e of …`) can still determine the
    /// result type before the branches are judged; mata-ll's checker
    /// unifies as it goes and cannot. Recorded on `error_notes`, attached
    /// when the diagnostic is pushed.
    fn inferred_result_refinement_note(&mut self) {
        self.error_notes.push(
            "the result type of this case expression is inferred, and a branch whose \
             constructor pattern refines a GADT index (`a ~ Int` under `I n`) fixes the \
             inferred result to that branch's concrete type; another branch at another \
             index then cannot agree with it. GHC can still recover the intended result \
             type from a later use of the value; mata-ll needs it where the match is \
             checked — move the case expression into the body of a function with a type \
             signature (the clause body here), where its result type is known"
                .to_string(),
        );
    }

    /// The body of one case branch or guard against the branch's view of
    /// the result type: checked when the case is, inferred and unified
    /// otherwise. A mismatch is located at the branch (the statement
    /// marker on the body), not the clause head; when the result type is
    /// inferred and a branch has refined the scrutinee's index (`refined`),
    /// the mismatch carries the deviation note.
    fn check_branch_body(
        &mut self,
        body: &Expr,
        ret: &Ty,
        env: &TypeEnv,
        checking: bool,
        refined: bool,
    ) -> Result<(TExpr, Subst), DiagnosticKind> {
        if checking {
            return self.check_expr_typed(body, ret, env)
                .inspect_err(|_| self.blame(body.fault()));
        }
        let (tb, body_ty, body_subst) = self.infer_expr(body, env)?;
        let s = self.unify_at(&ret.apply_subst(&body_subst), &body_ty, body.fault())
            .inspect_err(|_| {
                if refined {
                    self.inferred_result_refinement_note();
                }
            })?;
        Ok((tb, body_subst.compose(&s)))
    }

    /// One application `func arg`: the typing shared by `Expr::App` and by
    /// the Prelude's `f $ x`, which GHC types exactly like `f x` (the
    /// InfixApp arm routes it here). `mult` is the multiplicity of the
    /// arrow the application expects: `None` mints a flexible one that
    /// adopts the applied function's own (so a `%1` function applies like
    /// any other, and the linear-usage pass reads the resolved arrow),
    /// `Some(Mult::Many)` is `$`'s own arrow — a `%1` function is not an
    /// argument for `$`, in GHC either. Returns the typed function, the
    /// typed argument, the result type and the substitution.
    ///
    /// This is the one place a polymorphic argument is accepted. When the
    /// function's parameter type is `forall a. …`, the quantifier is
    /// skolemized and the argument checked against the rigid body; the
    /// unifier itself never instantiates a `Forall` (types.rs), so a rank-2
    /// function reaching its parameter any other way — through `map`, `.`,
    /// `flip`, a list, a variable — is rejected there, as GHC rejects it.
    /// Two escape checks keep the skolem inside the argument: it may not
    /// occur in the result type, and it may not occur in the type of any
    /// binding of the environment — a lambda-bound or do-bound `f` has ONE
    /// monomorphic type, and `applyBoth f` would fix it at the rigid `a`
    /// (GHC: "type variable 'a' would escape its scope").
    ///
    /// A lambda argument whose expected type has a `forall`-typed parameter
    /// of its own (rank 3: `nest :: ((forall a. a -> a) -> Int) -> Int`,
    /// `nest (\f -> f 3)`) is CHECKED against that type instead of inferred,
    /// so its binder gets the polymorphic type; inferred, `f` would be a
    /// monomorphic variable that no `forall` could ever match.
    fn infer_app(
        &mut self, func: &Expr, arg: &Expr, env: &TypeEnv, mult: Option<Mult>,
    ) -> Result<(TExpr, TExpr, Ty, Subst), DiagnosticKind> {
        if mult.is_none()
            && let Expr::App(head, each) = func.unspanned()
            && let Expr::Lambda { params, body } = each.unspanned()
            && matches!(head.unspanned(), Expr::Var(n) if n == WiredIn::ConcatMap.name())
        {
            return self.infer_generator(head, params, body, arg, env);
        }
        let (tf, func_ty, s1) = self.infer_expr(func, env)?;
        let env2 = env.applied(&s1);
        let ret_ty = self.fresh_var("_r");

        // Rank 3: a lambda argument against a known parameter type whose
        // own parameters include a quantified type.
        let check_lambda = is_lambda_expr(arg) && match &func_ty {
            Ty::Arrow(p, _, _) => {
                let mut body: &Ty = p;
                while let Ty::Forall(_, inner) = body { body = inner; }
                arrow_has_forall_param(body)
            }
            _ => false,
        };
        if check_lambda {
            let Ty::Arrow(param_ty, func_ret, _) = &func_ty else { unreachable!() };
            let (expected, skolems) = self.skolemize_rank2_param(param_ty);
            let (ta, s2) = self.check_expr_typed(arg, &expected, &env2)?;
            let s_ret = self.unify(&ret_ty, &func_ret.apply_subst(&s2))?;
            let combined = s2.compose(&s_ret);
            self.check_rank2_escape(&skolems, &ret_ty, &combined, &env2)?;
            let final_ty = ret_ty.apply_subst(&combined);
            return Ok((tf, ta, final_ty, s1.compose(&combined)));
        }

        let (ta, arg_ty, s2) = self.infer_expr(arg, &env2)?;
        let func_ty = func_ty.apply_subst(&s2);
        // The expected arrow at an application carries a FLEXIBLE
        // multiplicity unless the caller fixed it: it adopts the applied
        // function's own (so a `%1` function can be applied like any
        // other), and the linear-usage pass later reads the resolved
        // multiplicity to decide how the application charges the argument
        // (usage.rs).
        let app_mult = match mult {
            Some(m) => m,
            None => self.fresh_mult(),
        };

        // Rank-2: if the function expects a forall-quantified argument,
        // skolemize the quantified variable and check the argument against it
        let s3 = if let Ty::Arrow(ref param_ty, ref func_ret, _) = func_ty {
            if let Ty::Forall(..) = **param_ty {
                let (skolem_body, skolems) = self.skolemize_rank2_param(param_ty);
                // Directly check the argument against the skolemized param type
                let s_arg = self.unify_at(&arg_ty, &skolem_body, arg.fault())?;
                // Connect return type
                let s_ret = self.unify(&ret_ty, &func_ret.apply_subst(&s_arg))?;
                let combined = s_arg.compose(&s_ret);
                let env3 = env2.applied(&s2);
                self.check_rank2_escape(&skolems, &ret_ty, &combined, &env3)?;
                combined
            } else {
                // The function takes an argument, so a mismatch is between
                // its parameter type and this argument: the argument is
                // what is wrong (GHC: "In the first argument of 'f',
                // namely 'x'").
                self.unify_at(&func_ty, &Ty::arrow_m(arg_ty, ret_ty.clone(), app_mult), arg.fault())?
            }
        } else {
            // Not (yet) a function type: the application as a whole is
            // blamed, by `infer_expr` — it begins where its function does,
            // which is also where an equality is reported that waits for
            // the function's type to become one (`Fn a ~ b -> c`).
            self.unify_sited(&func_ty, &Ty::arrow_m(arg_ty, ret_ty.clone(), app_mult), func.start())?
        };

        let final_ty = ret_ty.apply_subst(&s3);
        Ok((tf, ta, final_ty, s1.compose(&s2).compose(&s3)))
    }

    /// `concatMap (\x -> rest) source` — what a list comprehension's
    /// generator `x <- source` is (`Parser::desugar_list_comprehension`) —
    /// typed in SOURCE order: the generator's list first, then the lambda
    /// checked with its binder at the element type. The general rule types
    /// the function before its last argument, so every qualifier after the
    /// generator was inferred with `x` at an unknown type, and a qualifier
    /// that misused `x` was only found out when the list arrived: `[y | x
    /// <- xs, let y = x + 1, y && True]` blamed `xs`. GHC checks the
    /// qualifiers left to right and reports the guard. The typed tree is
    /// the application's, as the general rule builds it.
    fn infer_generator(
        &mut self, head: &Expr, params: &[String], body: &Expr, source: &Expr, env: &TypeEnv,
    ) -> Result<(TExpr, TExpr, Ty, Subst), DiagnosticKind> {
        let (thead, head_ty, s0) = self.infer_expr(head, env)?;
        let env1 = env.applied(&s0);
        let (tsource, source_ty, s1) = self.infer_expr(source, &env1)?;
        let each_ty = self.fresh_var("_g");
        let ret_ty = self.fresh_var("_r");
        let (m_each, m_source) = (self.fresh_mult(), self.fresh_mult());
        let wanted = Ty::arrow_m(
            each_ty.clone(),
            Ty::arrow_m(source_ty, ret_ty.clone(), m_source),
            m_each,
        );
        let s2 = self.unify_at(&head_ty.apply_subst(&s1), &wanted, source.fault())?;
        let subst = s0.compose(&s1).compose(&s2);
        let env2 = env.applied(&subst);
        let (teach, s3) = self.check_lambda(params, body, &each_ty.apply_subst(&subst), &env2)?;
        let subst = subst.compose(&s3);
        let final_ty = ret_ty.apply_subst(&subst);
        let partial_ty = Ty::arrow_m(
            tsource.ty.apply_subst(&subst), final_ty.clone(), subst.resolve_mult(m_source),
        );
        let tf = TExpr::new(TExprKind::App(Box::new(thead), Box::new(teach)), partial_ty);
        Ok((tf, tsource, final_ty, subst))
    }

    /// Skolemize a higher-rank parameter type: every leading quantifier
    /// (`forall a. forall b. T`, as the parser nests `forall a b. T`) is
    /// replaced by a fresh rigid skolem in the body. Returns the rigid body
    /// and the skolems minted, for the escape checks.
    fn skolemize_rank2_param(&mut self, param_ty: &Ty) -> (Ty, Vec<(String, u32)>) {
        let mut skolems = vec![];
        let mut current: &Ty = param_ty;
        let mut vars = vec![];
        while let Ty::Forall(v, inner) = current {
            vars.push(v.clone());
            current = inner;
        }
        let mut skolem_body = current.clone();
        for var in &vars {
            let sk_id = self.next_var;
            self.next_var += 1;
            skolems.push((var.name.clone(), sk_id));
            let sk = Ty::Skolem(var.name.clone(), sk_id);
            skolem_body = skolem_body.apply_subst(
                &Subst::singleton(var.clone(), sk),
            );
            // Register the skolem with NO givens so a residual
            // class constraint on it (e.g. `Num a` from a
            // `\x -> x + 1` argument) is rejected as
            // unsatisfiable instead of silently deferred. An
            // UNREGISTERED skolem is treated as "defer to the
            // caller" (solve.rs `has_instance`), which is wrong
            // here: the argument is sealed as `forall a. …`, so
            // there is no enclosing context to ever discharge
            // the constraint — the value simply is not
            // polymorphic enough. `Ty::Forall` carries no
            // context, so a constrained higher-rank quantifier
            // (`forall a. Num a => a -> a`) cannot pass givens
            // here; that context is dropped upstream in
            // `ast_type_to_ty`.
            self.existential_skolems.insert(sk_id, ExSkolemInfo {
                var: var.name.clone(),
                con: "a higher-rank argument".to_string(),
                givens: vec![],
                origin: SkolemOrigin::Rank2Arg,
            });
        }
        (skolem_body, skolems)
    }

    /// The escape checks of a higher-rank application (see `infer_app`):
    /// none of the parameter's skolems may occur in the application's
    /// result type, nor in the type of a binding of the environment the
    /// argument was checked in — `env` is that environment, `combined`
    /// the substitution the application produced, so a binding escaped
    /// exactly when a variable free in `env` was bound to a type that
    /// mentions a skolem.
    fn check_rank2_escape(
        &mut self, skolems: &[(String, u32)], ret_ty: &Ty, combined: &Subst, env: &TypeEnv,
    ) -> Result<(), DiagnosticKind> {
        let final_ret = ret_ty.apply_subst(combined);
        for (sk_name, sk_id) in skolems {
            if final_ret.contains_skolem(sk_name, *sk_id) {
                return Err(DiagnosticKind::Other(format!(
                    "Rigid type variable '{}' escapes its scope", sk_name
                )));
            }
        }
        for v in combined.ty_domain() {
            if !env.is_free_var(v) {
                continue;
            }
            let Some(img) = combined.lookup(v) else { continue };
            let img = img.apply_subst(combined);
            for (sk_name, sk_id) in skolems {
                if !img.contains_skolem(sk_name, *sk_id) {
                    continue;
                }
                let mut binders: Vec<String> = env.iter()
                    .filter(|(_, sch)| sch.free_vars().contains(v))
                    .map(|(n, _)| if n == "__sec" {
                        // The parameter of the lambda an operator section
                        // lowers to (modules.rs `section`): `(applyBoth $)`
                        // is `\__sec -> applyBoth $ __sec`.
                        "the missing operand of the operator section".to_string()
                    } else {
                        format!("'{}'", n)
                    })
                    .collect();
                binders.sort();
                binders.dedup();
                let binder = if binders.is_empty() {
                    "a binding in scope".to_string()
                } else {
                    binders.join(", ")
                };
                self.error_notes.push(format!(
                    "GHC rejects this the same way (\"type variable '{}' would escape its scope\"): \
                     a lambda parameter, a do-bound or a let-bound variable without a signature \
                     has one monomorphic type, so it can never be the polymorphic value a \
                     'forall {}. …' parameter demands. Pass the polymorphic value itself (`id`, \
                     a top-level function, or a local binding whose definition is polymorphic), \
                     directly or with '$'",
                    sk_name, sk_name));
                return Err(DiagnosticKind::Other(format!(
                    "Rigid type variable '{}' of a higher-rank parameter type would escape into \
                     the type of {}: this application would fix the type of {} at the \
                     parameter's rigid '{}', but {} has ONE monomorphic type and the \
                     parameter wants a value that works at EVERY '{}'",
                    sk_name, binder, binder, sk_name, binder, sk_name
                )));
            }
        }
        Ok(())
    }

    /// Check a lambda against a KNOWN function type (see `infer_app`):
    /// each binder is bound at the corresponding parameter type — a
    /// quantified one as a polymorphic scheme, exactly as a function
    /// clause's pattern binds under a rank-2 signature — and the body is
    /// checked against what remains. More binders than the expected type
    /// has arrows: the remainder is an ordinary arrow the lambda invents,
    /// unified in.
    fn check_lambda(
        &mut self, params: &[String], body: &Expr, expected: &Ty, env: &TypeEnv,
    ) -> Result<(TExpr, Subst), DiagnosticKind> {
        let mut local_env = env.clone();
        let mut param_info: Vec<(String, Ty, Mult)> = Vec::new();
        let mut rest = expected.clone();
        let mut subst = Subst::empty();
        for param in params {
            let (param_ty, mult, next) = match rest.apply_subst(&subst) {
                Ty::Arrow(p, r, m) => (*p, m, *r),
                other => {
                    let param_ty = self.fresh_var("_l");
                    let ret = self.fresh_var("_lr");
                    let mult = self.fresh_mult();
                    let u = self.unify(&other, &Ty::arrow_m(param_ty.clone(), ret.clone(), mult))?;
                    subst = subst.compose(&u);
                    (param_ty, mult, ret)
                }
            };
            if param != "_" {
                local_env.insert(param.clone(), Self::forall_to_scheme(&param_ty));
            }
            param_info.push((param.clone(), param_ty, mult));
            rest = next;
        }
        let body_env = local_env.applied(&subst);
        let (tbody, s2) = self.check_expr_typed(body, &rest.apply_subst(&subst), &body_env)?;
        let subst = subst.compose(&s2);
        let func_ty = param_info.iter().rev().fold(tbody.ty.clone(), |acc, (_, pt, m)| {
            Ty::arrow_m(pt.apply_subst(&subst), acc, subst.resolve_mult(*m))
        });
        let typed_params: Vec<(String, Ty)> = param_info.iter()
            .map(|(n, t, _)| (n.clone(), t.apply_subst(&subst)))
            .collect();
        Ok((
            TExpr::new(TExprKind::Lambda { params: typed_params, body: Box::new(tbody) }, func_ty),
            subst,
        ))
    }

    pub(super) fn check_expr_typed(&mut self, expr: &Expr, expected: &Ty, env: &TypeEnv) -> Result<(TExpr, Subst), DiagnosticKind> {
        // Position markers come off here, as in `infer_expr`.
        let mark = self.pending_mark();
        let outer = self.arising_at;
        let outer_at = self.expr_at;
        if let Some(start) = expr.start() {
            self.expr_at = Some(start);
        }
        let inner = self.enter_marked(expr);
        let r = if self.expr_depth >= crate::MAX_NESTING_DEPTH {
            Err(Self::expr_too_deep())
        } else {
            self.expr_depth += 1;
            let r = self.check_expr_typed_inner(inner, expected, env);
            self.expr_depth -= 1;
            r
        };
        self.expr_at = outer_at;
        let here = expr.start().or(self.arising_at);
        self.arising_at = outer;
        match r {
            Ok((te, s)) => Ok((te.at(Self::marker_of(expr)), s)),
            Err(e) if self.ctx_stack.is_empty() => {
                self.blame(expr.start());
                Err(e)
            }
            // As in `infer_expr`: an expression that does not have the
            // expected type is where the error is, and is the marker from
            // here on — which has every type, the expected one too.
            Err(e) => {
                let _ = self.recover(e, mark, here);
                Ok((TExpr::new(TExprKind::Var("error".into()), expected.clone()), Subst::empty()))
            }
        }
    }

    /// Check `expr` against a KNOWN type. The expected type is pushed into
    /// the forms whose value is one of their sub-expressions — a statement
    /// marker, parentheses, the branches of an if or a case, the body of a
    /// let — so a case alternative deep inside a clause body is checked
    /// against the clause's result type (what a GADT refinement needs; see
    /// `check_case`). A let's join points (`LocalDef::is_join_point`: the
    /// lazily bound "rest of the alternatives" the parser's pattern-guard
    /// lowering produces) stand in result position by construction, so
    /// they are checked against the same expected type instead of being
    /// inferred — the refinement a later alternative needs would otherwise
    /// be lost at the join. Every other form is inferred and unified with
    /// the expected type, as before.
    pub(super) fn check_expr_typed_inner(&mut self, expr: &Expr, expected: &Ty, env: &TypeEnv) -> Result<(TExpr, Subst), DiagnosticKind> {
        match expr {
            Expr::Spanned(..) => unreachable!("`check_expr_typed` takes the position markers off"),
            Expr::Paren(inner) => {
                let (te, s) = self.check_expr_typed(inner, expected, env)?;
                let ty = te.ty.clone();
                Ok((TExpr::new(TExprKind::Paren(Box::new(te)), ty), s))
            }
            Expr::If { cond, then_branch, else_branch } => {
                let (tc, cond_ty, s1) = self.infer_expr(cond, env)?;
                let sb = self.unify_at(&cond_ty, &Ty::Con("Bool".into()), cond.fault())?;
                let s1 = s1.compose(&sb);
                let env2 = env.applied(&s1);
                let (tt, s2) = self.check_expr_typed(then_branch, &expected.apply_subst(&s1), &env2)
                    .inspect_err(|_| self.blame(then_branch.fault()))?;
                let s12 = s1.compose(&s2);
                let env3 = env.applied(&s12);
                let (te, s3) = self.check_expr_typed(else_branch, &expected.apply_subst(&s12), &env3)
                    .inspect_err(|_| self.blame(else_branch.fault()))?;
                let subst = s12.compose(&s3);
                let final_ty = expected.apply_subst(&subst);
                Ok((
                    TExpr::new(TExprKind::If {
                        cond: Box::new(tc), then_branch: Box::new(tt), else_branch: Box::new(te),
                    }, final_ty),
                    subst,
                ))
            }
            Expr::Case { scrutinee, branches } => {
                let (te, _, s) = self.check_case(scrutinee, branches, Some(expected), env)?;
                Ok((te, s))
            }
            // A lambda against a known function type is CHECKED: each
            // binder is bound at its parameter type and the body checked
            // against what remains (`check_lambda`), as GHC checks it. That
            // is what gives a binder the polymorphic type of a quantified
            // parameter (rank 3), and what puts an error where it is: in
            // `h :: Int -> Int; h = \(Just q) -> q` the pattern does not
            // fit the parameter type, and inferring the lambda first would
            // only find that its finished type differs from the expected
            // one.
            Expr::Lambda { params, body } if matches!(expected, Ty::Arrow(..)) => {
                self.check_lambda(params, body, expected, env)
            }
            // A tuple against a tuple type of its arity: each component is
            // checked against its component type (`(ev e, case e of …)`
            // against `(a, a)` reaches the case with `a` known).
            Expr::Tuple(elems) if matches!(expected, Ty::Tuple(ts) if ts.len() == elems.len()) => {
                let Ty::Tuple(elem_tys) = expected else { unreachable!() };
                let mut telems = Vec::new();
                let mut subst = Subst::empty();
                for (e, ety) in elems.iter().zip(elem_tys) {
                    let env2 = env.applied(&subst);
                    let (te, s) = self.check_expr_typed(e, &ety.apply_subst(&subst), &env2)?;
                    subst = subst.compose(&s);
                    telems.push(te);
                }
                let tuple_ty = expected.apply_subst(&subst);
                Ok((TExpr::new(TExprKind::Tuple(telems), tuple_ty), subst))
            }
            Expr::Let { .. } => {
                // The iterative spine walk of the inferring arm (see there),
                // with the body — and each join point — checked.
                let mut env_acc = env.clone();
                let mut subst = AccSubst::new();
                let mut tgroups: Vec<Vec<TLocalDef>> = Vec::new();
                let mut cur: &Expr = expr;
                while let Expr::Let { binds, body } = cur {
                    if let [join] = binds.as_slice() && join.is_join_point() {
                        let ret = expected.apply_subst(&subst);
                        let (te, s) = self.check_expr_typed(&join.body, &ret, &env_acc)?;
                        subst.compose_with(&s);
                        env_acc.apply_subst_mut(&s);
                        env_acc.insert(join.name.clone(), Scheme::lambda(ret.apply_subst(&s)));
                        tgroups.push(vec![TLocalDef { name: join.name.clone(), patterns: Vec::new(), body: te, scheme: None }]);
                    } else {
                        let (tbinds, new_env, new_subst) =
                            self.infer_let_group(binds, env_acc, subst)?;
                        env_acc = new_env;
                        subst = new_subst;
                        tgroups.push(tbinds);
                    }
                    cur = body;
                }
                let ret = expected.apply_subst(&subst);
                let (tbody, s) = self.check_expr_typed(cur, &ret, &env_acc)?;
                subst.compose_with(&s);
                let body_ty = ret.apply_subst(&s);
                let mut te = tbody;
                for tbinds in tgroups.into_iter().rev() {
                    te = TExpr::new(
                        TExprKind::Let { binds: tbinds, body: Box::new(te) },
                        body_ty.clone(),
                    );
                }
                Ok((te, subst.into_subst()))
            }
            _ => {
                let (te, inferred, subst) = self.infer_expr(expr, env)?;
                let s = self.unify(&inferred.apply_subst(&subst), &expected.apply_subst(&subst))?;
                let final_ty = inferred.apply_subst(&subst).apply_subst(&s);
                // Apply the full composed substitution to inner types so that type
                // variables resolved by the expected type (e.g. monad type from function
                // sig) propagate into sub-expressions through variable chains
                let full_subst = subst.compose(&s);
                let resolved_te = te.apply_subst(&full_subst);
                Ok((TExpr { span: resolved_te.span, kind: resolved_te.kind, ty: final_ty }, full_subst))
            }
        }
    }

    /// Generate a TIR function for an FFI declaration.
    /// The function body calls the named Lua function directly.
    pub(super) fn generate_ffi_function(&mut self, name: &str, lua_name: &str, ffi_kind: FfiKind, ty: &Ty, sig: std::rc::Rc<crate::boundary::ImportSig>) -> TFunction {
        // Count argument types from the function type
        let mut arg_types = Vec::new();
        let mut current = ty.clone();
        while let Ty::Arrow(a, b, _) = current {
            arg_types.push(*a);
            current = *b;
        }
        let ret_ty = current;

        // Zero-arg Pure FFI: constant access (e.g., math.pi), not a function call.
        // Zero-arg IO FFI still needs to call the function (e.g., io.flush()).
        if arg_types.is_empty() && matches!(ffi_kind, FfiKind::Pure) {
            let body = TExpr::new(
                TExprKind::SpecCall {
                    original: name.to_string(),
                    specialized: SpecKind::Const(lua_name.to_string()),
                    args: vec![],
                },
                ret_ty.clone(),
            );
            return TFunction {
                name: name.to_string(),
                ty: ty.clone(),
                clauses: vec![TClause {
                    span: None,
                    patterns: vec![],
                    guards: vec![],
                    body: Some(body),
                    where_binds: vec![],
                }],
                specialized: false,
                spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
            };
        }

        // Generate parameter names and patterns
        let params: Vec<(String, Ty)> = arg_types.iter().enumerate()
            // `__ffi` puts the minted wrapper parameters in the compiler's
            // reserved `__` namespace: lexer-rejected in source, exempt from
            // sanitize_name's user-underscore mangling.
            .map(|(i, t)| (format!("__ffi{}", i), t.clone()))
            .collect();

        let patterns: Vec<TPattern> = params.iter()
            .map(|(n, t)| TPattern::Var(n.clone(), t.clone()))
            .collect();

        // Build the call expression: lua_func(_ffi0, _ffi1, ...). Function-typed
        // (callback) parameters are wrapped so the Lua host can call them with
        // positional arguments — see OutgoingCallback. Only the arity and
        // IO-ness are fixed here; the boundary conversions are derived at
        // codegen time from the monomorphized callback type.
        //
        // A parameter *declared* `Maybe a` is an optional Lua parameter (see
        // SPEC "Optional parameters"): it is marked with FfiMaybeArg so codegen
        // unwraps `Just x` to `x`, passes `Nothing` as nil, and truly omits the
        // trailing run of nil optionals from the call. The mark is decided
        // here, from the declared signature: a type variable that a use
        // instantiates at `Maybe` is a value argument, a structural Maybe
        // (`Just x` the bare x, `Nothing` an explicit nil). The
        // receiver of a method-call FFI (arg 0 of a `:method` name) is never
        // optional — there is no call without a receiver.
        //
        // What an argument IS — a callback, an optional parameter, a value —
        // is the answer of `boundary::Cx::import_arg` for its declared
        // type, the function that validated the declaration and that
        // codegen converts the argument by: a newtype is its field at the
        // boundary, so a newtype over a function is the callback and a
        // newtype over a `Maybe` the optional parameter. An argument the
        // declaration check rejected (reported there) is left a plain
        // value.
        let is_method_call = lua_name.starts_with(':');
        let env = self.boundary.clone();
        let cx = crate::boundary::Cx::declaration(&env, &sig);
        let call_args: Vec<TExpr> = params.iter().enumerate()
            .map(|(i, (n, t))| {
                let var = TExpr::new(TExprKind::Var(n.clone()), t.clone());
                match cx.import_arg(t, &Subst::empty(), is_method_call && i == 0) {
                    Ok(crate::boundary::ArgForm::Callback(cb)) => TExpr::new(
                        TExprKind::OutgoingCallback {
                            callee: Box::new(var),
                            arity: cb.args.len(),
                            run_io: cb.run_io,
                            sig: sig.clone(),
                            index: i,
                        },
                        t.clone(),
                    ),
                    Ok(crate::boundary::ArgForm::Optional(_)) => TExpr::new(
                        TExprKind::FfiMaybeArg { value: Box::new(var) },
                        t.clone(),
                    ),
                    Ok(crate::boundary::ArgForm::Value(_)) | Err(_) => var,
                }
            })
            .collect();

        // The declared shape of what ONE call hands back — the result with
        // its form's wrappers peeled (`IO`, the `Either String _` of
        // LuaTry/LuaCatch/LuaIOCatch, the list of a LuaIterator) — decides
        // how many of the call's return values the result consumes: a
        // top-level tuple is Lua's multi-value return, under EVERY form.
        // Decided once, here, from the declaration (see `HostFn`).
        let host = HostFn::declared(lua_name, sig);

        let specialized = match ffi_kind {
            FfiKind::Iterator => SpecKind::Iter(host),
            FfiKind::Try => SpecKind::Try(host),
            FfiKind::Catch => SpecKind::Pcall(host),
            FfiKind::IOCatch => SpecKind::IoPcall(host),
            FfiKind::IO => SpecKind::Io(host),
            FfiKind::Pure => SpecKind::Host(host),
        };

        let body = TExpr::new(
            TExprKind::SpecCall {
                original: name.to_string(),
                specialized,
                args: call_args,
            },
            ret_ty.clone(),
        );

        TFunction {
            name: name.to_string(),
            ty: ty.clone(),
            clauses: vec![TClause {
                span: None,
                patterns,
                guards: vec![],
                body: Some(body),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        }
    }

    /// Check that function-typed parameters in an export signature return LuaIO.
    /// Lua functions are untrusted and assumed effectful, so callback parameters
    /// must have their return type in `LuaIO s a` form.
    pub(super) fn check_export_callbacks(&mut self, name: &str, ty: &Type) {
        // Walk the arrow chain to find parameters
        let mut current = ty.unspanned();
        // Skip forall
        if let Type::Forall { inner, .. } = current {
            current = inner.unspanned();
        }
        // Walk arrow parameters
        while let Type::Arrow(param, ret, _) = current {
            self.check_callback_param(name, param);
            current = ret.unspanned();
        }
    }

    /// If a parameter is a function type, check its return type ends in LuaIO/ScopedLuaIO.
    pub(super) fn check_callback_param(&mut self, export_name: &str, param: &Type) {
        // Unwrap parens
        let p = match param.unspanned() {
            Type::Paren(inner) => inner.unspanned(),
            other => other,
        };
        // Check if this parameter is a function type
        if let Type::Arrow(..) = p {
            // Find the ultimate return type of this callback
            let mut ret = p;
            while let Type::Arrow(_, r, _) = ret {
                ret = r.unspanned();
            }
            // Unwrap parens on return type
            let ret = match ret {
                Type::Paren(inner) => inner.unspanned(),
                _ => ret,
            };
            // Must be ScopedLuaIO or an IO-like type
            let is_lua_io = match ret {
                Type::ScopedLuaIO { .. } => true,
                Type::App(outer, _) => {
                    if let Type::App(con, _) = outer.unspanned() {
                        matches!(con.unspanned(), Type::Con(c) if c == "LuaIO")
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if !is_lua_io {
                self.push_error_part(
                    DiagnosticKind::Other(format!(
                        "Export '{}': callback parameter must return LuaIO s a. \
                         Lua functions are untrusted and assumed effectful.",
                        export_name
                    )),
                    format!("export declaration of '{}'", export_name),
                    param.start(),
                );
            }
        }
    }

    /// Strict soundness check for FFI declarations that pass an mata-ll callback
    /// out to a Lua function and thread a polymorphic state through it (the
    /// fold pattern). The state must round-trip through Lua opaquely, which is
    /// only sound when it is one shared polymorphic type variable across the
    /// callback's accumulator argument, the callback's result, the FFI's
    /// initial-state argument, and the FFI's return. Concrete callbacks (no
    /// type variables, e.g. `String -> String`) thread no opaque state and are
    /// allowed without further checks.
    pub(super) fn validate_ffi_callbacks(&mut self, name: &str, ty: &Ty) {
        let ctx = || format!("FFI declaration of '{}'", name);
        let (arg_tys, ret) = ty.peel_arrows();
        // A callback is an argument that is a function at the boundary: a
        // function type, or a newtype over one (a newtype is its field
        // there — `boundary::Cx::peel`, the peel that makes the argument a
        // callback everywhere else).
        let env = self.boundary.clone();
        let callbacks: Vec<Ty> = arg_tys.iter()
            .map(|t| crate::boundary::Cx::closed(&env).peel(t))
            .filter(|t| matches!(t, Ty::Arrow(..)))
            .collect();
        let mut err = |msg: String| {
            self.push_error_ctx(DiagnosticKind::Other(msg), ctx());
        };

        // The FFI's value-return type (peel an IO/LuaIO effect wrapper).
        let ffi_value_ret = match ret {
            Ty::IO(inner) | Ty::LuaIO(_, inner) => inner.as_ref(),
            other => other,
        };

        for cb in &callbacks {
            if callback_value_vars(cb).is_empty() {
                continue; // concrete callback: no opaque state to keep sound
            }
            // Polymorphic (stateful) callback: enforce the shared-variable rule.
            let s = match ffi_value_ret {
                Ty::Var(v) => v.clone(),
                _ => {
                    err(format!(
                        "FFI '{}' passes a polymorphic callback, so its return type \
                         must be the threaded state (a type variable); found a concrete type.",
                        name));
                    return;
                }
            };
            let (cb_args, cb_ret) = cb.peel_arrows();
            // Result must be `S` (pure) or `LuaIO s S` (effectful). `IO S` is
            // rejected: effectful callbacks are standardized on `LuaIO s acc`.
            let result_ok = match cb_ret {
                Ty::Var(v) => *v == s,
                Ty::LuaIO(_, inner) => matches!(inner.as_ref(), Ty::Var(v) if *v == s),
                _ => false,
            };
            if !result_ok {
                err(format!(
                    "FFI '{}': callback must return the threaded state '{}' (pure) \
                     or 'LuaIO s {}' (effectful).",
                    name, s.name, s.name));
            }
            // The callback must take the state as an accumulator argument.
            if !cb_args.iter().any(|a| matches!(a, Ty::Var(v) if *v == s)) {
                err(format!(
                    "FFI '{}': callback must take the threaded state '{}' as an argument.",
                    name, s.name));
            }
            // The FFI must take the initial state as a direct argument.
            if !arg_tys.iter().any(|a| matches!(a, Ty::Var(v) if *v == s)) {
                err(format!(
                    "FFI '{}': must take the initial state '{}' as an argument.",
                    name, s.name));
            }
        }
    }
}

/// Why a program that wrote no `fail` wants `MonadFail`: the do-bind
/// desugaring asked for it. Said on the "No instance" diagnostics for the
/// class, where the reader otherwise sees a constraint the source never
/// mentions.
/// Why a signature lacking `Eq` rejects a definition with an integer
/// literal pattern: the pattern's match IS an `==` (Haskell 2010 §3.17.2).
fn literal_pattern_eq_note(var: &str) -> String {
    format!(
        "an integer literal pattern matches when the value it is matched against is `== fromInteger <literal>` \
         (Haskell 2010 §3.17.2), so the type it is matched at needs an `Eq` instance as well as `Num`, and a \
         signature that leaves the type as general as `{var}` must say so: add `Eq {var}` to its context. \
         GHC rejects this the same way (\"Could not deduce (Eq {var}) arising from the literal\")"
    )
}

fn monad_fail_note(class: &str) -> Option<String> {
    (class == "MonadFail").then(|| {
        "a pattern that can fail to match on the left of `<-` in a do-block (`Just x <- action`) \
         calls the monad's `fail` when it does not match (Haskell 2010 §3.14, GHC's MonadFail \
         desugaring), and only a monad with a MonadFail instance has one — [], Maybe, IO and \
         LuaIO do; Either, ST and a user monad without an `instance MonadFail` do not. Bind \
         the value to a variable and match it with `case`, or give the monad a MonadFail \
         instance. A pattern that cannot fail — a variable, a tuple, a newtype or \
         single-constructor pattern of such — asks for nothing"
            .to_string()
    })
}

/// Is `e` a lambda, under any `Spanned`/`Paren` wrappers? (`infer_app`
/// decides whether an argument is checked against a rank-3 parameter type.)
fn is_lambda_expr(e: &Expr) -> bool {
    match e {
        Expr::Spanned(_, inner) | Expr::Paren(inner) => is_lambda_expr(inner),
        Expr::Lambda { .. } => true,
        _ => false,
    }
}

/// Does the arrow chain of `t` have a `forall`-typed parameter — is it a
/// rank-2 function type? (`(forall a. a -> a) -> Int`: yes; `Int -> Int`
/// and `forall a. a -> a` itself: no.)
fn arrow_has_forall_param(t: &Ty) -> bool {
    let mut cur = t;
    while let Ty::Arrow(p, r, _) = cur {
        if matches!(**p, Ty::Forall(..)) {
            return true;
        }
        cur = r;
    }
    false
}

/// Is this the scheme of the Prelude's `$` — `forall a b. (a -> b) -> a
/// -> b` over two distinct quantified variables? A program's own operator
/// of that type can only apply its function to its argument (or diverge),
/// so typing its uses like an application is sound for it as well.
fn is_prelude_dollar(scheme: &Scheme) -> bool {
    let Ty::Arrow(f, rest, _) = &scheme.ty else { return false };
    let (Ty::Arrow(a1, b1, _), Ty::Arrow(a2, b2, _)) = (f.as_ref(), rest.as_ref()) else { return false };
    scheme.vars.len() == 2
        && a1 == a2 && b1 == b2 && a1 != b1
        && matches!(a1.as_ref(), Ty::Var(v) if scheme.vars.contains(v))
        && matches!(b1.as_ref(), Ty::Var(v) if scheme.vars.contains(v))
}

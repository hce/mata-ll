//! Type inference: function/clause checking, pattern checking, expression
//! inference, exhaustiveness, and FFI signature validation. Moved verbatim
//! out of the monolithic typechecker.rs; `use super::*` keeps every name
//! resolution identical.

use super::*;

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
}

impl Checker {
    // --- Exhaustiveness checking ---

    /// Check if a list of patterns exhaustively covers a data type.
    /// Returns rendered witnesses of missing cases, or empty if exhaustive
    /// (or undecidable — see `missing_witnesses`).
    /// When `scrutinee_ty` is provided, GADT constructors whose return type
    /// cannot unify with it are excluded (they are unreachable).
    pub(super) fn check_exhaustiveness(&self, patterns: &[&Pattern], scrutinee_ty: Option<&Ty>) -> Vec<String> {
        let rows: Vec<Vec<PatCell<'_>>> = patterns.iter()
            .map(|p| vec![PatCell::P(p)])
            .collect();
        self.check_exhaustiveness_matrix(&rows, &[scrutinee_ty.cloned()])
    }

    /// Matrix (all-columns) entry: `rows` are the clauses' pattern rows,
    /// `col_tys` the per-column scrutinee types where known. Returns each
    /// missing-case witness as one rendered row ("Nothing", "True _",
    /// "Just (Leaf _)").
    pub(super) fn check_exhaustiveness_matrix(
        &self,
        rows: &[Vec<PatCell<'_>>],
        col_tys: &[Option<Ty>],
    ) -> Vec<String> {
        self.missing_witnesses(rows, col_tys, WITNESS_CAP, Posture::Reject)
            .into_iter()
            .map(|w| {
                let row: Vec<String> = w.into_iter().map(|c| c.text).collect();
                row.join(" ")
            })
            .collect()
    }

    /// The WARNING posture of the matrix (G3): literal columns are treated
    /// as open domains — a literal covers exactly itself, and the
    /// infinitely many other values are covered only by a catch-all row —
    /// instead of the hard checker's accept-everything over-approximation.
    /// Returned witnesses are value shapes that reach the runtime
    /// "Non-exhaustive patterns" error. Run it only when the hard checker
    /// found nothing: its result is a warning (GHC's default is silent
    /// here; -Wincomplete-patterns reports the same gap), never an error,
    /// because completeness over an infinite domain is undecidable and the
    /// fall-off may be the author's deliberate bottom.
    pub(super) fn literal_fallthrough_witnesses(
        &self,
        rows: &[Vec<PatCell<'_>>],
        col_tys: &[Option<Ty>],
    ) -> Vec<String> {
        self.missing_witnesses(rows, col_tys, WITNESS_CAP, Posture::Warn)
            .into_iter()
            .map(|w| {
                let row: Vec<String> = w.into_iter().map(|c| c.text).collect();
                row.join(" ")
            })
            .collect()
    }

    /// The G3 warning, shared by function-clause and case matches: when the
    /// hard checker passed but the warning posture finds literal
    /// fall-throughs, record a warning naming the unmatched shapes. The
    /// `has_open_literal` gate keeps literal-free matches free of the
    /// second matrix pass (without an open literal the postures cannot
    /// differ).
    fn warn_literal_fallthrough(
        &mut self,
        where_: &str,
        ctx_fn: &str,
        rows: &[Vec<PatCell<'_>>],
        col_tys: &[Option<Ty>],
        span: Option<Span>,
    ) {
        // Skip the whole pass inside the Prelude region — push_warning_span
        // would drop the result anyway (Prelude-internal warnings are never
        // the user's business), so the second matrix walk is pure waste.
        if self.checking_prelude {
            return;
        }
        let has_lit = rows.iter().flatten()
            .any(|c| matches!(c, PatCell::P(p) if has_open_literal(p)));
        if !has_lit {
            return;
        }
        let open = self.literal_fallthrough_witnesses(rows, col_tys);
        if open.is_empty() {
            return;
        }
        self.push_warning_span(
            DiagnosticKind::Other(format!(
                "literal patterns in {} have no catch-all: nothing matches {}",
                where_, open.join(", "))),
            format!("definition of '{}'", ctx_fn),
            span,
            vec![
                "a match on number or string literals can never be proven \
                 complete (the type has infinitely many values), so the \
                 unmatched values fail at runtime with 'Non-exhaustive \
                 patterns'. Add a final catch-all clause (a variable or '_' \
                 pattern) to cover them.".to_string(),
                "GHC's default is silent here (-Wincomplete-patterns reports \
                 the same gap); mata-ll warns by default, matching its \
                 compile-time rejection of incomplete matches over \
                 enumerable types.".to_string(),
            ],
        );
    }

    /// What a case WITHOUT alternatives (`case v of {}`, GHC's EmptyCase)
    /// fails to match at scrutinee type `ty`: nothing exactly when `ty` is
    /// a data type none of whose constructors can build a value of it — a
    /// type declared without constructors (`data Void`), or a GADT index
    /// no constructor returns. Otherwise one witness per constructor, or
    /// `_` for a type that is not a data type (a number, a function, a
    /// type variable: any value at all). The scrutinee is evaluated before
    /// anything is matched, so the question is only about the type's OWN
    /// constructor set: a type whose constructors exist but can never be
    /// applied to defined arguments (a strict field or a newtype over an
    /// empty type) counts as inhabited here, where GHC's checker looks
    /// through the strictness (HASKDIFF, "Types without constructors").
    pub(super) fn empty_case_witnesses(&self, ty: &Ty) -> Vec<String> {
        let Ty::Con(type_name) = type_head(ty) else {
            return vec!["_".to_string()];
        };
        // The constructors of the type, in declaration order. A built-in
        // data type (`Maybe`, `Ordering`) is in the constructor table
        // only; a declared one is in `type_cons` even when it has none.
        let mut cons: Vec<(&String, &ConInfo)> = self.constructors.iter()
            .filter(|(_, info)| info.type_name == *type_name)
            .collect();
        if cons.is_empty() && !self.type_cons.contains_key(type_name) {
            return vec!["_".to_string()];
        }
        cons.sort_by_key(|(key, info)| (info.variant_index, key.as_str()));
        cons.into_iter()
            .filter(|(_, info)| self.gadt_reachable(&info.result_type, ty))
            .take(WITNESS_CAP)
            .map(|(key, info)| {
                let args = vec![Witness::atomic("_"); info.field_types.len()];
                Witness::of_con(key, &args).text
            })
            .collect()
    }

    /// Maranget-style usefulness of the all-wildcard row against `rows`:
    /// the returned witnesses (capped at `cap`) are value shapes no row
    /// matches — i.e. the match is NOT exhaustive. An empty result means
    /// covered, or coverage was UNDECIDABLE: a non-Bool literal heads an
    /// infinite domain (`f 0 = …; f 1 = …` can never be proven complete),
    /// and mata-ll's NonExhaustive is a hard ERROR where GHC only warns —
    /// so an undecidable column errs toward accepting: every row is kept
    /// (as if the column matched anything) and checking continues in the
    /// remaining columns. That is the `Reject` posture; `Warn` and `Prove`
    /// decide the same question with less taken on trust (`Posture`).
    /// Guards are the callers' business: every row passed counts as
    /// covering what its patterns match. The rejecting and warning callers
    /// pass guarded rows too (a guard chain's fall-off is a deliberate
    /// runtime error — see non_exhaustive_live.mll); the proving caller
    /// passes only the rows that cannot fall through
    /// (`case_is_proven_total`).
    ///
    /// Bool literal patterns ARE decidable — `True`/`False` parse as
    /// literals but form a two-constructor domain, and the old
    /// top-constructor checker's literal bail left every Bool match
    /// unchecked (F4). Tuples recurse into their components, constructor
    /// arguments are checked recursively, and every clause column
    /// participates (the old checker looked at column 0 only).
    fn missing_witnesses(
        &self,
        rows: &[Vec<PatCell<'_>>],
        col_tys: &[Option<Ty>],
        cap: usize,
        posture: Posture,
    ) -> Vec<Vec<Witness>> {
        if cap == 0 {
            return Vec::new();
        }
        if col_tys.is_empty() {
            // Width 0: the wildcard row is useful iff no row remains.
            return if rows.is_empty() { vec![vec![]] } else { Vec::new() };
        }
        let rest_tys = &col_tys[1..];
        let heads: Vec<Head<'_>> = rows.iter().map(|r| self.cell_head(r[0])).collect();

        // Undecidable column. Hard posture: keep every row
        // (over-approximate coverage — sound for a hard error) and continue
        // right of it. Warning and proving postures: a literal covers
        // exactly itself — specialize per distinct seen literal (a
        // decidable gap BEHIND a literal is still found), then the
        // complement, which only catch-all rows cover.
        if heads.iter().any(|h| matches!(h, Head::OtherLit(_))) {
            if posture == Posture::Reject {
                let sub: Vec<Vec<PatCell<'_>>> = rows.iter().map(|r| r[1..].to_vec()).collect();
                return prepend_witness(
                    self.missing_witnesses(&sub, rest_tys, cap, posture),
                    Witness::atomic("_"),
                );
            }
            let mut seen: Vec<&Literal> = Vec::new();
            for h in &heads {
                if let Head::OtherLit(l) = h
                    && !seen.iter().any(|s| same_literal(s, l))
                {
                    seen.push(l);
                }
            }
            let mut out = Vec::new();
            for lit in &seen {
                if out.len() >= cap {
                    break;
                }
                let sub_rows: Vec<Vec<PatCell<'_>>> = rows.iter().zip(&heads)
                    .filter(|(_, h)| match h {
                        Head::OtherLit(l) => same_literal(l, lit),
                        Head::Wild => true,
                        _ => false,
                    })
                    .map(|(r, _)| r[1..].to_vec())
                    .collect();
                let text = literal_witness_text(lit);
                let w = Witness { atomic: !text.starts_with('-'), text };
                out.extend(prepend_witness(
                    self.missing_witnesses(&sub_rows, rest_tys, cap - out.len(), posture),
                    w,
                ));
            }
            if out.len() < cap {
                let sub_rows: Vec<Vec<PatCell<'_>>> = rows.iter().zip(&heads)
                    .filter(|(_, h)| matches!(h, Head::Wild))
                    .map(|(r, _)| r[1..].to_vec())
                    .collect();
                let listed = seen.iter()
                    .map(|l| literal_witness_text(l))
                    .collect::<Vec<_>>()
                    .join(", ");
                out.extend(prepend_witness(
                    self.missing_witnesses(&sub_rows, rest_tys, cap - out.len(), posture),
                    Witness::atomic(format!("(not one of {})", listed)),
                ));
            }
            return out;
        }

        // Tuple column: one constructor, positional components.
        if let Some(arity) = heads.iter().find_map(|h| match h {
            Head::Tup(ps) => Some(ps.len()),
            _ => None,
        }) {
            let comp_tys: Vec<Option<Ty>> = match col_tys[0].as_ref() {
                Some(Ty::Tuple(ts)) if ts.len() == arity =>
                    ts.iter().map(|t| Some(t.clone())).collect(),
                _ => vec![None; arity],
            };
            let mut sub_tys = comp_tys;
            sub_tys.extend(rest_tys.iter().cloned());
            let mut sub_rows: Vec<Vec<PatCell<'_>>> = Vec::new();
            for r in rows {
                match self.cell_head(r[0]) {
                    Head::Tup(ps) if ps.len() == arity => {
                        let mut row: Vec<PatCell<'_>> =
                            ps.iter().map(PatCell::P).collect();
                        row.extend_from_slice(&r[1..]);
                        sub_rows.push(row);
                    }
                    Head::Wild => {
                        let mut row = vec![PatCell::Wild; arity];
                        row.extend_from_slice(&r[1..]);
                        sub_rows.push(row);
                    }
                    _ => {}
                }
            }
            return self.missing_witnesses(&sub_rows, &sub_tys, cap, posture)
                .into_iter()
                .map(|mut w| {
                    let comps: Vec<Witness> = w.drain(..arity).collect();
                    let text = format!(
                        "({})",
                        comps.iter().map(|c| c.text.as_str())
                            .collect::<Vec<_>>().join(", ")
                    );
                    let mut row = vec![Witness::atomic(text)];
                    row.append(&mut w);
                    row
                })
                .collect();
        }

        // Bool column: True/False are a complete two-constructor domain.
        if heads.iter().any(|h| matches!(h, Head::BoolLit(_))) {
            let mut out = Vec::new();
            for want in [true, false] {
                let sub_rows: Vec<Vec<PatCell<'_>>> = rows.iter().zip(&heads)
                    .filter(|(_, h)| matches!(h, Head::BoolLit(b) if *b == want)
                        || matches!(h, Head::Wild))
                    .map(|(r, _)| r[1..].to_vec())
                    .collect();
                let name = if want { "True" } else { "False" };
                out.extend(prepend_witness(
                    self.missing_witnesses(&sub_rows, rest_tys, cap - out.len(), posture),
                    Witness::atomic(name),
                ));
                if out.len() >= cap {
                    break;
                }
            }
            return out;
        }

        // Constructor column.
        let first_con = heads.iter().find_map(|h| match h {
            Head::Con(key, _) => Some(key.clone()),
            _ => None,
        });
        if let Some(key0) = first_con
            && let Some(info0) = self.constructors.get(&key0)
        {
            let type_name = info0.type_name.clone();
            // All constructors of the column's type, GADT-filtered against
            // the column type when known: a constructor is excluded only
            // when its result type is definitely APART from the scrutinee
            // type (gadt_reachable), not when unification fails — a RIGID
            // scrutinee index (the skolem of `f :: G b -> …`) refuses to
            // unify with every indexed result type, which silently dropped
            // REQUIRED cases. The caller chooses `b`, so every constructor
            // whose index b could be instantiated to is reachable.
            let all: Vec<(String, ConInfo)> = self.constructors.iter()
                .filter(|(_, info)| info.type_name == type_name)
                .filter(|(_, info)| match col_tys[0].as_ref() {
                    Some(sty) => self.gadt_reachable(&info.result_type, sty),
                    None => true,
                })
                .map(|(n, i)| (n.clone(), i.clone()))
                .collect();
            let seen: Vec<&str> = heads.iter().filter_map(|h| match h {
                Head::Con(k, _) => Some(k.as_str()),
                _ => None,
            }).collect();
            // An INDEX-REFINED type (a GADT whose constructors return
            // different indices — `VNil :: Vec Z a` vs `VCons :: Vec (S n)
            // a`): matching one constructor refines the index, which can
            // rule out constructors in nested positions and in SIBLING
            // columns sharing the index (`vzip VNil VNil`). Deciding that
            // requires propagating type refinement through specialization —
            // a full GADT coverage engine. NonExhaustive is a hard error,
            // so short of that engine a SEEN constructor of such a type
            // counts as covering without recursion (never a false
            // rejection); MISSING constructors are still reported, filtered
            // by the column type as before (gadt_exhaustive_rigid).
            // Computed over ALL of the type's constructors, not the
            // column-filtered set — the filter can leave a single survivor
            // (`Vec ('S ('S n))` keeps only VCons), which says nothing
            // about whether the TYPE refines its index.
            let peers: Vec<&ConInfo> = self.constructors.values()
                .filter(|info| info.type_name == type_name)
                .collect();
            let index_refined = peers.iter().enumerate().any(|(i, a)| {
                peers.iter().skip(i + 1).any(|b| {
                    !self.gadt_reachable(&a.result_type, &b.result_type)
                })
            });
            let mut out = Vec::new();
            for (ckey, cinfo) in &all {
                if out.len() >= cap {
                    break;
                }
                let arity = cinfo.field_types.len();
                if seen.contains(&ckey.as_str()) {
                    // The proving posture takes nothing on trust: it
                    // recurses as for any other type, which can only ask
                    // for more than the refined index lets arrive.
                    if index_refined && posture != Posture::Prove {
                        continue;
                    }
                    // Specialize by this constructor and recurse into its
                    // arguments. A field type participates only when it is
                    // CLOSED — an open field (`a` in `Just a`) offers no
                    // GADT filtering, and its column's constructor set is
                    // recovered from the patterns themselves.
                    let mut sub_tys: Vec<Option<Ty>> = cinfo.field_types.iter()
                        .map(|t| if t.free_vars().is_empty() { Some(t.clone()) } else { None })
                        .collect();
                    sub_tys.extend(rest_tys.iter().cloned());
                    let mut sub_rows: Vec<Vec<PatCell<'_>>> = Vec::new();
                    for r in rows {
                        match self.cell_head(r[0]) {
                            Head::Con(k, args) if k == *ckey => {
                                // A constructor written with fewer args
                                // than fields is an arity error reported
                                // elsewhere; pad to keep the matrix
                                // rectangular.
                                let mut row: Vec<PatCell<'_>> =
                                    args.iter().map(PatCell::P).collect();
                                row.resize(arity, PatCell::Wild);
                                row.truncate(arity);
                                row.extend_from_slice(&r[1..]);
                                sub_rows.push(row);
                            }
                            Head::Wild => {
                                let mut row = vec![PatCell::Wild; arity];
                                row.extend_from_slice(&r[1..]);
                                sub_rows.push(row);
                            }
                            _ => {}
                        }
                    }
                    let sub = self.missing_witnesses(&sub_rows, &sub_tys, cap - out.len(), posture);
                    out.extend(sub.into_iter().map(|mut w| {
                        let args: Vec<Witness> = w.drain(..arity).collect();
                        let mut row = vec![Witness::of_con(ckey, &args)];
                        row.append(&mut w);
                        row
                    }));
                } else {
                    // Missing constructor: it is a real witness head only
                    // if the default matrix (rows that match ANY value of
                    // this column) fails to cover the rest.
                    let sub_rows: Vec<Vec<PatCell<'_>>> = rows.iter().zip(&heads)
                        .filter(|(_, h)| matches!(h, Head::Wild))
                        .map(|(r, _)| r[1..].to_vec())
                        .collect();
                    let sub = self.missing_witnesses(&sub_rows, rest_tys, cap - out.len(), posture);
                    out.extend(sub.into_iter().map(|mut w| {
                        let args = vec![Witness::atomic("_"); arity];
                        let mut row = vec![Witness::of_con(ckey, &args)];
                        row.append(&mut w);
                        row
                    }));
                }
            }
            return out;
        }

        // All-wildcard column: drop it.
        let sub_rows: Vec<Vec<PatCell<'_>>> = rows.iter().zip(&heads)
            .filter(|(_, h)| matches!(h, Head::Wild))
            .map(|(r, _)| r[1..].to_vec())
            .collect();
        prepend_witness(
            self.missing_witnesses(&sub_rows, rest_tys, cap, posture),
            Witness::atomic("_"),
        )
    }

    /// The head shape of a matrix cell, stripping `Paren`/`As` (an
    /// as-pattern matches exactly when its inner pattern matches; the
    /// binder adds nothing to coverage).
    fn cell_head<'a>(&self, cell: PatCell<'a>) -> Head<'a> {
        let mut p = match cell {
            PatCell::Wild => return Head::Wild,
            PatCell::P(p) => p,
        };
        loop {
            match p {
                Pattern::Paren(inner)
                | Pattern::As(_, inner)
                | Pattern::Bang(inner)
                | Pattern::Spanned(_, inner) => p = inner.as_ref(),
                Pattern::Lazy { .. } => unreachable!("the parser lowers every lazy pattern"),
                Pattern::OpChain(_) => unreachable!("{}", crate::fixity::UNGROUPED),
                // A record pattern still here has no positional form (see
                // `lower_record_patterns`): inference reports why. As for
                // an unregistered constructor below, it counts as a
                // catch-all so no second error follows.
                Pattern::Record { .. } => return Head::Wild,
                Pattern::Var(_) | Pattern::Wildcard => return Head::Wild,
                Pattern::Constructor { name, args } => {
                    // An unregistered name is an error reported
                    // elsewhere; count it as a catch-all so no spurious
                    // second error follows.
                    return if self.constructors.contains_key(name) {
                        Head::Con(name.to_string(), args)
                    } else {
                        Head::Wild
                    };
                }
                Pattern::Tuple(ps) => return Head::Tup(ps),
                Pattern::LitPat(Literal::Bool(b)) => return Head::BoolLit(*b),
                // `()` is the ONLY value of its type: the pattern matches
                // everything that can arrive, exactly like a wildcard (and
                // unlike every other literal, whose domain is infinite).
                Pattern::LitPat(Literal::Unit) => return Head::Wild,
                Pattern::LitPat(l) => return Head::OtherLit(l),
            }
        }
    }

    /// Could a GADT constructor's result type and the scrutinee type be
    /// EQUAL under some instantiation of their variables?  The negation is
    /// apartness (the same notion the closed-type-family reduction uses):
    /// only a definitely-apart constructor may be dropped from the required
    /// set.  Skolems and variables are flexible — a rigid `b` in
    /// `f :: G b -> …` is chosen by the CALLER, so a `MkInt :: G Int`
    /// result is reachable — and a stuck type-family application could
    /// reduce to anything, so it too is never apart.  Concrete mismatches
    /// (`G Int` vs `MkBool :: G Bool`) are apart and stay excluded.
    /// Unrecognized shape pairs fall back to the old unification probe,
    /// which errs toward excluding (never toward a false missing-case
    /// error — NonExhaustive is a hard error).
    fn gadt_reachable(&self, con_result: &Ty, scrut: &Ty) -> bool {
        // A stuck family application on either side is a wildcard.
        let family_headed = |t: &Ty| {
            let mut head = t;
            while let Ty::App(f, _) = head {
                head = f.as_ref();
            }
            matches!(head, Ty::Con(n) if self.is_type_family(n))
        };
        if family_headed(con_result) || family_headed(scrut) {
            return true;
        }
        match (con_result, scrut) {
            (Ty::Forall(_, x), _) => self.gadt_reachable(x, scrut),
            (_, Ty::Forall(_, y)) => self.gadt_reachable(con_result, y),
            (Ty::Skolem(..), _) | (_, Ty::Skolem(..)) => true,
            (Ty::Var(_), _) | (_, Ty::Var(_)) => true,
            (Ty::Con(x), Ty::Con(y)) => x == y,
            (Ty::Promoted(x), Ty::Promoted(y)) => x == y,
            (Ty::Unit, Ty::Unit) => true,
            (Ty::App(f1, a1), Ty::App(f2, a2)) => {
                self.gadt_reachable(f1, f2) && self.gadt_reachable(a1, a2)
            }
            (Ty::List(x), Ty::List(y)) | (Ty::IO(x), Ty::IO(y)) => self.gadt_reachable(x, y),
            (Ty::LuaIO(_, x), Ty::LuaIO(_, y)) => self.gadt_reachable(x, y),
            (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => {
                xs.iter().zip(ys).all(|(x, y)| self.gadt_reachable(x, y))
            }
            (Ty::Arrow(x1, y1, _), Ty::Arrow(x2, y2, _)) => {
                self.gadt_reachable(x1, x2) && self.gadt_reachable(y1, y2)
            }
            _ => self.unify(con_result, scrut).is_ok(),
        }
    }

}

/// Witness cap per match: enough to show the shape of what is missing
/// without exploding on wide types.
const WITNESS_CAP: usize = 4;

/// What the coverage matrix is asked (`Checker::missing_witnesses`). The
/// three differ only where coverage cannot be decided, and each errs to
/// the side its answer is used for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Posture {
    /// May the match be REJECTED? A witness is a compile error, so what
    /// cannot be decided counts as covered: a literal column matches
    /// anything, and a seen constructor of an index-refined GADT covers
    /// without a look at its arguments.
    Reject,
    /// Which values of a literal column does nothing match? A literal
    /// covers exactly itself; a witness is a warning. Index-refined
    /// constructors are trusted as in `Reject`, so no warning names a
    /// value the index rules out.
    Warn,
    /// Is the match PROVEN total? Nothing is trusted: a literal covers
    /// itself, and an index-refined constructor's arguments and sibling
    /// columns are checked like any other's — asking for more than can
    /// arrive, never for less. An empty answer is a proof; a witness only
    /// says the proof was not found, and the match keeps its failing
    /// alternative (`Checker::case_is_proven_total`).
    Prove,
}

/// A cell of the coverage matrix: a borrowed source pattern, or a
/// synthetic wildcard introduced when specialization expands a catch-all
/// row into a constructor's argument columns.
#[derive(Clone, Copy)]
pub(super) enum PatCell<'a> {
    P(&'a Pattern),
    Wild,
}

/// The head shape of a matrix cell after stripping `Paren`/`As`.
enum Head<'a> {
    Wild,
    /// Registered constructor key + its argument patterns.
    Con(String, &'a [Pattern]),
    Tup(&'a [Pattern]),
    BoolLit(bool),
    /// A non-Bool, non-Unit literal: infinite domain, undecidable column.
    /// Carries the literal so the warning and proving postures can
    /// specialize per distinct value and render the complement.
    OtherLit(&'a Literal),
}

/// A rendered missing-case witness cell, tracking whether it needs parens
/// when nested as a constructor argument.
#[derive(Clone)]
struct Witness {
    text: String,
    atomic: bool,
}

impl Witness {
    fn atomic(text: impl Into<String>) -> Self {
        Witness { text: text.into(), atomic: true }
    }

    fn of_con(name: &str, args: &[Witness]) -> Self {
        if args.is_empty() {
            return Witness::atomic(name);
        }
        // A constructor operator between its two arguments, as it is
        // written and as GHC prints a missing pattern: `(_ :+: _)`, `(_ :
        // _)`. The name is canonical here (`Shapes.:+:`), and its last
        // part says whether it is an operator.
        if let [lhs, rhs] = args
            && crate::lexer::unqualified(name).starts_with(':')
        {
            // An operand that is a prefix application binds tighter
            // than any operator (`Just _ : _`); a negative literal keeps
            // its parentheses.
            let operand = |w: &Witness| {
                if w.text.starts_with('-') { format!("({})", w.text) } else { w.text.clone() }
            };
            return Witness::atomic(format!("({} {} {})", operand(lhs), name, operand(rhs)));
        }
        let mut text = String::from(name);
        for a in args {
            text.push(' ');
            if a.atomic {
                text.push_str(&a.text);
            } else {
                text.push('(');
                text.push_str(&a.text);
                text.push(')');
            }
        }
        Witness { text, atomic: false }
    }
}

/// Prepend `w` to every witness row.
fn prepend_witness(rows: Vec<Vec<Witness>>, w: Witness) -> Vec<Vec<Witness>> {
    rows.into_iter()
        .map(|mut r| {
            let mut row = vec![w.clone()];
            row.append(&mut r);
            row
        })
        .collect()
}

/// Literal identity for coverage: two literal patterns cover the same
/// values iff they are the same literal. (An i64-range integer is never
/// spelled as a `BigInteger` — the parser only falls back past i64 — so
/// the cross-variant case cannot alias.)
fn same_literal(a: &Literal, b: &Literal) -> bool {
    match (a, b) {
        (Literal::Integer(x), Literal::Integer(y)) => x == y,
        (Literal::BigInteger(x), Literal::BigInteger(y)) => x == y,
        (Literal::Number(x), Literal::Number(y)) => x == y,
        (Literal::Str(x), Literal::Str(y)) => x == y,
        (Literal::Bool(x), Literal::Bool(y)) => x == y,
        (Literal::Unit, Literal::Unit) => true,
        _ => false,
    }
}

/// Witness text for a literal pattern (warning posture).
fn literal_witness_text(l: &Literal) -> String {
    match l {
        Literal::Integer(n) => n.to_string(),
        Literal::BigInteger(s) => s.clone(),
        Literal::Number(x) => format!("{}", x),
        Literal::Str(bytes) => format!("{:?}", String::from_utf8_lossy(bytes)),
        Literal::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Literal::Unit => "()".to_string(),
    }
}

/// The context line of a diagnostic inside a `where` binding. The
/// binding the parser writes for a lazy pattern that binds no variable
/// (`~(_, _)`: `Parser::take_lazy`) has a name of the compiler's own,
/// which is no name of the program's: the context then names what the
/// binding is.
fn where_binding_context(name: &str, ctx: &str) -> String {
    if name.starts_with(crate::ast::LAZY_PATTERN_PREFIX) {
        format!("the match of a lazy pattern ({ctx})")
    } else {
        format!("the where-binding '{name}' ({ctx})")
    }
}

/// Does this pattern (recursively) contain a literal the matrix treats as
/// an open domain (non-Bool, non-Unit)? The cheap gate for the warning
/// posture: without one, the warning pass cannot differ from the hard
/// pass, so it is skipped.
fn has_open_literal(p: &Pattern) -> bool {
    match p {
        Pattern::LitPat(Literal::Bool(_) | Literal::Unit) => false,
        Pattern::LitPat(_) => true,
        Pattern::Paren(inner)
        | Pattern::As(_, inner)
        | Pattern::Bang(inner)
        | Pattern::Spanned(_, inner) => has_open_literal(inner),
        Pattern::Lazy { .. } => unreachable!("the parser lowers every lazy pattern"),
        Pattern::OpChain(_) => unreachable!("{}", crate::fixity::UNGROUPED),
        Pattern::Constructor { args, .. } => args.iter().any(has_open_literal),
        Pattern::Record { fields, .. } => fields.iter().any(|(_, p)| has_open_literal(p)),
        Pattern::Tuple(ps) => ps.iter().any(has_open_literal),
        Pattern::Var(_) | Pattern::Wildcard => false,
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

/// The head of a type application: `T` of `T a b`, the type itself when it
/// is no application.
fn type_head(ty: &Ty) -> &Ty {
    let mut head = ty;
    while let Ty::App(f, _) = head {
        head = f.as_ref();
    }
    head
}

impl Checker {

    // --- Function checking ---

    pub(super) fn check_function(&mut self, name: &str, clauses: &[Clause], declared_ty: &Ty) -> Option<TFunction> {
        self.current_fn = Some(name.to_string());
        self.wanted.clear();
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
                    format!("definition of '{}'", name),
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
                    format!("definition of '{}'", name),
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
                format!("clause {} of '{}'", clause_idx + 1, name)
            } else {
                format!("definition of '{}'", name)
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
            let wanted_before = self.wanted.len();
            let lit_pat_before = self.lit_pat_eq_wanted.len();
            let empty_cases_before = self.empty_cases.len();
            match self.check_clause(clause, &fresh_ty, &sig_skolems, &clause_ctx) {
                Ok((tc, clause_subst)) => {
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
                    self.wanted.truncate(wanted_before);
                    self.lit_pat_eq_wanted.truncate(lit_pat_before);
                    self.empty_cases.truncate(empty_cases_before);
                    // The error is where inference found it (`error_span`);
                    // the clause head is the fallback for one that is about
                    // the equation itself (its arity against a type that is
                    // no function).
                    let span = self.error_at(clause.span);
                    self.push_error_span(e, clause_ctx, span);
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
        let final_ty = fresh_ty.apply_subst(&overall_subst).demote_skolems(&demote);
        let tclauses: Vec<TClause> = tclauses.into_iter()
            .map(|c| {
                let mut c = c.apply_subst(&overall_subst);
                if !demote.is_empty() { c.demote_skolems(&demote); }
                // The typed tree leaves the checker in type-family normal
                // form: see `TClause::normalize_types`.
                c.normalize_types(&self.ty_families);
                c
            })
            .collect();

        let span = clauses.first().map(|c| c.span).unwrap_or_default();
        self.discharge_wanted_constraints(
            name, span, &final_ty, &declared_cvars, &compound_givens, &overall_subst, &demote, &renames);
        // Check exhaustiveness of the clauses' pattern matrix — every
        // argument column, not just the first (F4). Only rows of the
        // common arity participate (an arity mismatch is its own error).
        if !clauses.is_empty() && !clauses[0].patterns.is_empty() {
            let width = clauses[0].patterns.len();
            let rows: Vec<Vec<PatCell<'_>>> = clauses.iter()
                .filter(|c| c.patterns.len() == width)
                .map(|c| c.patterns.iter().map(PatCell::P).collect())
                .collect();
            // Argument types for GADT-aware exhaustiveness — from the
            // DECLARED signature (fresh_ty): the caller chooses `b` in `f
            // :: G b -> Int`, so the declared type is the set of values
            // that can arrive and every index's constructors are required.
            // (final_ty is that same type today — a clause's GADT
            // refinement is a given of the clause, not a binding — but the
            // declared type is what the rule is ABOUT, so it is named.)
            let mut col_tys: Vec<Option<Ty>> = Vec::with_capacity(width);
            let mut t = &fresh_ty;
            for _ in 0..width {
                if let Ty::Arrow(a, to, _) = t {
                    col_tys.push(Some(a.as_ref().clone()));
                    t = to.as_ref();
                } else {
                    col_tys.push(None);
                }
            }
            let missing = self.check_exhaustiveness_matrix(&rows, &col_tys);
            if !missing.is_empty() {
                self.push_error_span(
                    DiagnosticKind::NonExhaustive(format!(
                        "'{}': missing patterns for {}", name, missing.join(", ")
                    )),
                    format!("definition of '{}'", name),
                    clauses[0].span,
                );
            } else {
                self.warn_literal_fallthrough(
                    &format!("'{}'", name), name,
                    &rows, &col_tys, Some(clauses[0].span));
            }
        }

        self.current_fn = None;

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
        compound_givens: &[(String, Ty)],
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
        // The empty cases whose scrutinee type was still open where they
        // stood (`check_case`): the binding is solved now, so the type is
        // either known or one nothing will ever fix — and a value of an
        // unknown type may be any value.
        for (sty, use_span) in std::mem::take(&mut self.empty_cases) {
            let rty = sty.apply_subst(&overall_subst).demote_skolems(&demote);
            let missing = self.empty_case_witnesses(&rty);
            if !missing.is_empty() {
                self.push_error_span(
                    DiagnosticKind::NonExhaustive(format!(
                        "case expression in '{}': missing patterns for {}",
                        name, missing.join(", ")
                    )),
                    format!("definition of '{}'", name),
                    use_span.unwrap_or(span),
                );
            }
        }
        for (class, cty, use_span) in std::mem::take(&mut self.wanted) {
            let rty = cty.apply_subst(&overall_subst).demote_skolems(&demote);
            // The statement the constraint arose in, when one is known; the
            // binding's own span otherwise (a clause head, a signature).
            let span = use_span.unwrap_or(span);
            if !self.has_instance(&class, &rty) {
                // When the failure is an instance whose declared context is
                // unsatisfied, say WHICH context constraint failed and at
                // what type — "No instance for 'Show (Tree Blob)'" alone
                // hides that the real gap is 'Show Blob'.
                let ctx_note = self.context_failure_note(&class, &rty);
                let fail_note = monad_fail_note(&class);
                self.push_error_span(
                    DiagnosticKind::NoInstance { class, ty: rty },
                    format!("definition of '{}'", name),
                    span,
                );
                if let Some(diag) = self.errors.last_mut() {
                    diag.notes.extend(ctx_note);
                    diag.notes.extend(fail_note);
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
                self.push_error_span(
                    DiagnosticKind::AmbiguousType { class, ty: rty },
                    format!("definition of '{}'", name),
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
                    if self.stuck_leaf_given(compound_givens, &lc, &lty) {
                        continue;
                    }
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
                    self.push_error_span(
                        DiagnosticKind::NoInstance { class: lc, ty: shown },
                        format!("definition of '{}'", name),
                        span,
                    );
                    if let Some(diag) = self.errors.last_mut() {
                        diag.notes.push(why);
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
                            .unwrap_or_else(|| {
                                // Not in the freshening map (already fresh
                                // in the signature — an alpha-renamed
                                // instance-method variable): strip the
                                // appended id digits here, where the name
                                // is KNOWN to be freshened. The display
                                // prints verbatim.
                                let trimmed = v.name
                                    .trim_end_matches(|c: char| c.is_ascii_digit());
                                let name = if trimmed.is_empty() { "a" } else { trimmed };
                                TyVar { name: name.to_string(), id: v.id }
                            });
                        let fail_note = monad_fail_note(&rc);
                        // The missing `Eq` is an integer literal pattern's
                        // comparison when such a pattern was checked at
                        // this variable.
                        let lit_pat_note = (rc == "Eq" && self.lit_pat_eq_wanted.iter().any(|t| {
                            t.apply_subst(&overall_subst).demote_skolems(&demote).free_vars().contains(&v)
                        })).then(|| literal_pattern_eq_note(&shown.name));
                        self.push_error_span(
                            DiagnosticKind::MissingContextConstraint { class: rc, ty: Ty::Var(shown) },
                            format!("definition of '{}'", name),
                            span,
                        );
                        if let Some(diag) = self.errors.last_mut() {
                            diag.notes.extend(fail_note);
                            diag.notes.extend(lit_pat_note);
                        }
                    }
                }
            }
        }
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
        for (class, cty, _) in &self.wanted {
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
        for (class, cty, _) in &self.wanted {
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
            if sig_vars.contains(v) { continue; }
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

    pub(super) fn check_clause(&mut self, clause: &Clause, fun_ty: &Ty, sig_skolems: &HashMap<TyVar, Ty>, ctx: &str) -> Result<(TClause, Subst), DiagnosticKind> {
        // Start each clause with no recorded error position (`error_span`):
        // an error raised while checking this clause records where it is,
        // and the caller reports it there.
        self.error_span = None;
        self.error_notes.clear();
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

        // Pre-register where-bound names so the group is mutually recursive
        // (a binding sees itself and its siblings at the shared monomorphic
        // variable while the group is inferred). Shadowed outer schemes are
        // saved: generalization below is over the OUTER environment.
        let mut where_reg_tys: Vec<Ty> = Vec::with_capacity(clause.where_binds.len());
        let mut where_shadowed: Vec<Option<Scheme>> = Vec::with_capacity(clause.where_binds.len());
        let mut where_sigs: Vec<Option<LocalSig>> = Vec::with_capacity(clause.where_binds.len());
        for ld in &clause.where_binds {
            // A binding with a signature (C6) is registered at its DECLARED
            // type, generalized over the signature's own variables, so a
            // sibling checked earlier already uses it polymorphically — the
            // rigid check against the body comes in check_where_binding.
            let sig = match self.local_sig(ld) {
                Ok(sig) => sig,
                Err(e) => {
                    // At the signature line.
                    let at = self.error_at(ld.sig_span.or(ld.span).unwrap_or(clause.span));
                    self.push_error_span(e, where_binding_context(&ld.name, ctx), at);
                    None
                }
            };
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
            // The binder's type is determined by its body/uses; record it so
            // constraints over its variables are not flagged as ambiguous.
            self.binder_types.push(reg_ty.clone());
            where_shadowed.push(local_env.remove(&ld.name));
            let scheme = if sig.is_some() {
                self.generalize(&local_env, &reg_ty)
            } else {
                Scheme::mono(reg_ty.clone())
            };
            local_env.insert(ld.name.clone(), scheme);
            where_reg_tys.push(reg_ty);
            where_sigs.push(sig);
        }
        let where_group: Vec<String> = clause.where_binds.iter().map(|ld| ld.name.clone()).collect();

        // A19: the where-bindings are checked BEFORE the clause body — they
        // used to be checked after it, so the body's uses drove their types
        // through the shared monomorphic variable and a polymorphic helper
        // used at two types could not exist. Checking the definitions first
        // lets each binding be GENERALIZED like a `let` group.
        let mut twhere = Vec::new();
        for (ld, sig) in clause.where_binds.iter().zip(&where_sigs) {
            twhere.push(self.check_where_binding(
                ld, sig.as_ref(), fun_ty, &where_group, clause.span, ctx, &local_env, &mut subst,
            )?);
        }

        // Generalize each where-binding over the outer environment, exactly
        // infer_let_group's step: the group's own registrations come out
        // (restoring any shadowed outer scheme), each binding's resolved
        // type is generalized, and — the monomorphism restriction, plus the
        // deliberate Q37 deviation documented there and in HASKDIFF.md — a
        // variable still carrying an unresolved class constraint stays
        // monomorphic: a where-binding is ONE Lua closure, and a
        // class-polymorphic local would need the per-use specialization
        // monomorphization performs only for top-level functions.
        for (ld, old) in clause.where_binds.iter().zip(where_shadowed) {
            local_env.remove(&ld.name);
            if let Some(old_scheme) = old {
                local_env.insert(ld.name.clone(), old_scheme.apply_subst(&subst));
            }
        }
        let constraint_bound = self.constraint_bound_vars(&subst);
        let mut where_schemes: Vec<Scheme> = Vec::with_capacity(clause.where_binds.len());
        let mut quantified: HashSet<TyVar> = HashSet::new();
        for reg_ty in &where_reg_tys {
            let bind_ty = reg_ty.apply_subst(&subst);
            let genv = local_env.applied(&subst);
            let mut scheme = self.generalize(&genv, &bind_ty);
            scheme.vars.retain(|v| !constraint_bound.contains(v));
            quantified.extend(scheme.vars.iter().cloned());
            where_schemes.push(scheme);
        }
        self.reduce_wanted_over(&quantified, &subst);
        for (ld, scheme) in clause.where_binds.iter().zip(where_schemes) {
            local_env.insert(ld.name.clone(), scheme);
        }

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
                let s2 = self.unify(&cond_ty.apply_subst(&s1), &Ty::Con("Bool".into()))
                    .inspect_err(|_| self.blame(guard.condition.fault()))?;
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
        for pat in &ld.patterns {
            let param_ty = self.fresh_var("_w");
            // On failure, record the error and continue with a wildcard
            // placeholder (see the recovery note in the doc comment).
            // (No givens: a fresh parameter variable has no skolem to refine.)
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

        // On failure, record the error and continue with a placeholder that
        // can never reach codegen. The failed body's substitution is lost
        // (we continue with Subst::empty()), so class constraints emitted
        // while inferring it reference variables whose determinations are
        // gone — discharging them would report spurious ambiguities on top
        // of the real error. Drop them; they are re-checked for real once
        // the reported error is fixed.
        let mut binding_errored = false;
        let wanted_before = self.wanted.len();
        let lit_pat_before = self.lit_pat_eq_wanted.len();
        let empty_cases_before = self.empty_cases.len();
        let (texpr, body_ty, bs) = self.infer_expr(&ld.body, &env).unwrap_or_else(|e| {
            self.wanted.truncate(wanted_before);
            self.lit_pat_eq_wanted.truncate(lit_pat_before);
            self.empty_cases.truncate(empty_cases_before);
            let at = self.error_at(binding_span);
            self.push_error_span(e, where_binding_context(&ld.name, ctx), at);
            binding_errored = true;
            (TExpr::new(TExprKind::Var("error".into()), Ty::Unit), Ty::Unit, Subst::empty())
        });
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
            match self.check_local_sig(&ld.name, sig, &inferred_ty, subst, local_env, group, Some(fun_ty)) {
                Ok(us) => {
                    *subst = subst.compose(&us);
                    where_subst = where_subst.compose(&us);
                }
                Err(e) => {
                    // About the binding against its signature: at the
                    // binding.
                    let at = self.error_at(binding_span);
                    self.push_error_span(e, where_binding_context(&ld.name, ctx), at);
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
                    self.push_error_span(e, where_binding_context(&ld.name, ctx), at);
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
        })
    }

    /// Infer a `let` / do-`let` binding group as **mutually recursive**, then
    /// generalize each binding over the outer environment (let-polymorphism).
    ///
    /// Every name is pre-registered with a fresh monomorphic type variable
    /// before any body is inferred, so a binding may reference itself and its
    /// siblings (e.g. `fib = [1,1] ++ zipWith (+) fib (drop 1 fib)`). This
    /// mirrors the recursive `where`/top-level handling; the difference is the
    /// final generalization step, which `where` omits but `let` needs to keep
    /// `let i = \x -> x in (i 1, i True)` working.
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
        // Pre-register fresh monomorphic vars for the whole group so bindings
        // can see themselves and each other during inference. ONE
        // registration per NAME: a multi-equation local function is several
        // adjacent LocalDefs of one name (the binding-group representation
        // shared with where blocks; the parser has grouped and checked
        // them), and every equation is typed at the name's one shared
        // variable. A shadowed outer scheme is saved so it can come back
        // for the generalization step — generalization is over the OUTER
        // environment, which still contains it.
        let mut names: Vec<String> = Vec::new();
        let mut slot_of: HashMap<&str, usize> = HashMap::new();
        let mut fresh_tys: Vec<Ty> = Vec::new();
        let mut shadowed: Vec<Option<Scheme>> = Vec::new();
        let mut sigs: Vec<Option<LocalSig>> = Vec::new();
        for bind in binds {
            if slot_of.contains_key(bind.name.as_str()) {
                continue;
            }
            slot_of.insert(bind.name.as_str(), names.len());
            names.push(bind.name.clone());
            // A binding with a signature (C6) is registered at its declared
            // type, generalized over the signature's own variables (a sibling
            // uses it polymorphically from the start); its body is checked
            // rigidly against the signature below. A multi-equation function
            // carries the signature on each equation; it is read once.
            // A signature that cannot be read is reported where it stands.
            let sig = self.local_sig(bind).inspect_err(|_| self.blame(bind.sig_span))?;
            let fv = match &sig {
                Some(sig) => sig.ty.clone(),
                None => self.fresh_var("_let"),
            };
            fresh_tys.push(fv.clone());
            // A let binder's type is determined by its body/uses; record it so a
            // class constraint over its variable is not flagged as ambiguous.
            self.binder_types.push(fv.clone());
            shadowed.push(env.remove(&bind.name));
            let scheme = if sig.is_some() { self.generalize(&env, &fv) } else { Scheme::mono(fv) };
            env.insert(bind.name.clone(), scheme);
            sigs.push(sig);
        }
        let group: Vec<String> = names.clone();

        // Infer each equation in the recursive environment and unify its type
        // with its name's pre-registered variable, keeping the environment
        // substituted as bindings resolve (`apply_subst_mut` touches only
        // affected schemes). A function equation's parameter patterns bind
        // over its body alone (`infer_local_equation`).
        let mut tbinds = Vec::new();
        for bind in binds {
            let slot = slot_of[bind.name.as_str()];
            let inferred = if bind.patterns.is_empty() {
                self.infer_expr(&bind.body, &env).map(|(te, ty, s)| (te, Vec::new(), ty, s))
            } else {
                self.infer_local_equation(bind, &env)
            };
            // An error inside the binding that no expression or pattern of
            // it locates is at the binding.
            let (te, tpatterns, bind_ty, s) = inferred.inspect_err(|_| self.blame(bind.span))?;
            subst.compose_with(&s);
            env.apply_subst_mut(&s);
            if let Some(sig) = &sigs[slot] {
                // Rigid check against the declared type (see
                // check_local_sig); the unifier comes back demoted, so the
                // pre-registered unification below is then the identity.
                let us = self.check_local_sig(&bind.name, sig, &bind_ty, &subst, &env, &group, None)
                    .inspect_err(|_| self.blame(bind.span))?;
                subst.compose_with(&us);
                env.apply_subst_mut(&us);
            }
            // The definition against its uses in the group: at the binding.
            let us = self.unify(&fresh_tys[slot].apply_subst(&subst), &bind_ty.apply_subst(&subst))
                .inspect_err(|_| self.blame(bind.span))?;
            subst.compose_with(&us);
            env.apply_subst_mut(&us);
            tbinds.push(TLocalDef { name: bind.name.clone(), patterns: tpatterns, body: te });
        }

        // Take the group's monomorphic pre-registrations back out, restoring
        // any shadowed outer schemes: generalization must see exactly the
        // outer environment. A restored scheme sat outside the environment
        // while the group was inferred, so it catches up on the accumulated
        // substitution here (applying the already-seen prefix again is a
        // no-op: applications resolve variables fully, so they are
        // idempotent).
        for (name, old) in names.iter().zip(shadowed) {
            env.remove(name);
            if let Some(old_scheme) = old {
                env.insert(name.clone(), old_scheme.apply_subst(&subst));
            }
        }

        // Generalize each binding over the outer environment (excluding the
        // group's own monomorphic vars), then extend the environment.
        //
        // Monomorphism restriction: a type variable still carrying an unresolved
        // class constraint is NOT generalized — it stays a shared monomorphic
        // variable so its constraints remain connected to how the binding is
        // used. This matters for numeric literals: `let t = Leaf 1` has type
        // `Tree a` with a pending `Num a`; generalizing `a` would sever that
        // `Num a` from the `Eq (Tree a)` a later `t == …` emits, and neither
        // fragment could then be defaulted. Keeping `a` monomorphic lets the two
        // constraints meet at the enclosing binding's defaulting step. This also
        // brings `let` into line with mata-ll's already-monomorphic `where`
        // bindings, and matches GHC's monomorphism restriction.
        //
        // The constraint-bound variables are the RESIDUAL ones — what the
        // wanteds still need once reduced through the instances (see
        // `constraint_bound_vars`): `Monad (ST s)` from a do-block's `>>=`
        // pins nothing, `Num a` from a literal pins `a`. Computed once per
        // group over every pending wanted.
        let constraint_bound = self.constraint_bound_vars(&subst);
        // Generalize ALL binds against the outer environment BEFORE inserting
        // any of the new schemes: a sibling's scheme is not part of the outer
        // environment and must not influence what a binding may quantify.
        let mut schemes: Vec<Scheme> = Vec::with_capacity(names.len());
        let mut quantified: HashSet<TyVar> = HashSet::new();
        for fresh in &fresh_tys {
            let bind_ty = fresh.apply_subst(&subst);
            let mut scheme = self.generalize(&env, &bind_ty);
            // DELIBERATE DEVIATION (documented in HASKDIFF.md): the
            // restriction applies to let-bound FUNCTIONS too, where GHC
            // exempts bindings with argument patterns (`let f x = x + 1`
            // generalizes there, usable at Int AND Number). A mata-ll
            // let-local is ONE Lua closure — a class-polymorphic local
            // would need per-use specialization, which monomorphization
            // performs only for top-level functions; generalizing here
            // typechecks and then MISCOMPILES (the shared closure's class
            // method resolves for one instantiation and crashes on the
            // other — confirmed by repro during round-3 Q37). Bind at the
            // top level for class-polymorphic reuse.
            scheme.vars.retain(|v| !constraint_bound.contains(v));
            quantified.extend(scheme.vars.iter().cloned());
            schemes.push(scheme);
        }
        self.reduce_wanted_over(&quantified, &subst);
        for (name, scheme) in names.iter().zip(schemes) {
            env.insert(name.clone(), scheme);
        }

        Ok((tbinds, env, subst))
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
        for pat in &bind.patterns {
            let param_ty = self.fresh_var("_lp");
            // (No givens: a fresh parameter variable has no skolem to refine.)
            let (tp, ps, _) = self.check_pattern(pat, &param_ty, &mut local_env)?;
            s = s.compose(&ps);
            params.push((param_ty, self.fresh_mult()));
            tpatterns.push(tp);
        }
        let body_env = local_env.applied(&s);
        let (te, body_ty, bs) = self.infer_expr(&bind.body, &body_env)?;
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
    /// The signature's variables become the binding's OWN fresh variables:
    /// a local signature is read as GHC reads it without
    /// ScopedTypeVariables, so `where h :: a -> a` under `f :: a -> String`
    /// names a new `a`, never the enclosing one (a body that ties the two
    /// together is rejected by `check_local_sig`'s escape check, as GHC
    /// rejects it). A class context is rejected here: mata-ll keeps
    /// class-constrained local bindings monomorphic (one Lua closure; see
    /// HASKDIFF), so the polymorphism such a signature declares could not
    /// be honored. A foreign (Lua) declaration is top-level only.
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
        if let Type::Constrained { constraints, ty } = sig
            && !constraints.is_empty()
        {
            let ctx: Vec<String> = constraints
                .iter()
                .map(|c| format!("{} {}", c.class_name, paren_ty(&self.ast_type_to_ty(&c.type_arg))))
                .collect();
            let ctx = if ctx.len() == 1 { ctx[0].clone() } else { format!("({})", ctx.join(", ")) };
            let rendered = format!("{} => {}", ctx, self.ast_type_to_ty(ty));
            return Err(DiagnosticKind::LocalSigConstrained { name: ld.name.clone(), sig: rendered });
        }
        let declared = self.ast_type_to_ty(sig);
        let (ty, renames) = self.freshen_sig_type_mapped(&declared);
        let source_names = renames.into_iter().map(|(src, fresh)| (fresh, src)).collect();
        Ok(Some(LocalSig { ty, declared, source_names }))
    }

    /// Check a local binding's inferred type against its signature (C6),
    /// the way `check_function` checks a top-level body: each signature
    /// variable is a rigid skolem while the two are unified, so a body
    /// less general than its signature (`h :: a -> a; h y = True`) is a
    /// signature mismatch; a skolem that reaches the environment outside
    /// the binding's `group` (or `outer`, the enclosing function's type) is
    /// the body tying the signature's variable to the enclosing definition
    /// (`h :: b -> b; h y = x` with `x` a parameter of the enclosing
    /// function), rejected as GHC rejects it; a wanted class constraint on
    /// a skolem is a class use the signature does not provide (`h :: a ->
    /// a; h y = y + 1`). On success the unifier is returned with the
    /// skolems demoted back to the signature's flexible variables, so the
    /// enclosing substitution never carries them and generalization sees
    /// ordinary variables.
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
    ) -> Result<Subst, DiagnosticKind> {
        let sig_ty = sig.ty.apply_subst(subst);
        let mut sk_map: HashMap<TyVar, Ty> = HashMap::new();
        let mut demote: HashMap<u32, Ty> = HashMap::new();
        let mut ids: Vec<u32> = Vec::new();
        for v in sig_ty.free_vars() {
            let id = self.next_var;
            self.next_var += 1;
            let sname = sig.source_names.get(&v.name).cloned().unwrap_or_else(|| {
                v.name.trim_end_matches(|ch: char| ch.is_ascii_digit()).to_string()
            });
            sk_map.insert(v.clone(), Ty::Skolem(sname.clone(), id));
            demote.insert(id, Ty::Var(v.clone()));
            ids.push(id);
            // Registered so a diagnostic mentioning the skolem gets the
            // signature-variable provenance note (never removed: the note is
            // computed when the error is pushed, after this returns).
            self.existential_skolems.insert(id, ExSkolemInfo {
                var: sname,
                con: format!("the signature of '{}'", name),
                givens: vec![],
                origin: SkolemOrigin::Signature { fn_name: name.to_string() },
            });
        }
        let rigid = sig_ty.apply_subst(&Subst::from_map(sk_map));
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
            .filter(|(n, _)| !group.contains(n))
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
        for (class, cty, _) in &self.wanted {
            let t = cty.apply_subst(&probe);
            if let Some(var) = local_skolem(&t) {
                let id = ids.iter().copied().find(|i| t.contains_skolem(&var, *i)).unwrap_or(0);
                return Err(DiagnosticKind::MissingContextConstraint {
                    class: class.clone(),
                    ty: Ty::Skolem(var, id),
                });
            }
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
            Pattern::Var(name) => {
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
                        self.wanted.push(("Num".to_string(), expected.clone(), self.arising_at));
                        self.wanted.push(("Eq".to_string(), expected.clone(), self.arising_at));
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
                let mut skolems = Vec::with_capacity(con_info.existential_vars.len());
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
                // carries its (variable, id) pairs for the monomorphizer,
                // which binds the constructor's captured dictionaries to
                // THESE skolems — the name alone is ambiguous once another
                // existential pattern over a same-named variable is nested
                // inside (see `TPattern::Constructor::skolems`).
                for tv in &con_info.existential_vars {
                    let sk_id = self.next_var;
                    self.next_var += 1;
                    tv_map.insert(tv.clone(), Ty::Skolem(tv.name.clone(), sk_id));
                    self.pattern_skolems.push((tv.name.clone(), sk_id));
                    skolems.push((tv.name.clone(), sk_id));
                    let givens = con_info.existential_constraints.iter()
                        .filter(|c| c.type_var == tv.name)
                        .map(|c| c.class_name.clone())
                        .collect();
                    self.existential_skolems.insert(sk_id, ExSkolemInfo {
                        var: tv.name.clone(),
                        con: name.clone(),
                        givens,
                        origin: SkolemOrigin::Existential,
                    });
                }
                let tv_subst = Subst::from_map(tv_map);
                let result_ty = con_info.result_type.apply_subst(&tv_subst);
                // The refining unifier: a GADT constructor's result type may
                // pin a rigid index of the scrutinee type for this branch.
                let (mut subst, mut givens) = self.unify_refining(expected, &result_ty)?;

                let mut targs = Vec::new();
                for (arg_pat, field_ty) in args.iter().zip(&con_info.field_types) {
                    let expected_field = field_ty
                        .apply_subst(&tv_subst)
                        .apply_subst(&subst)
                        .demote_skolems(&givens);
                    let (tp, s, g) = self.check_pattern(arg_pat, &expected_field, env)?;
                    subst = subst.compose(&s);
                    Self::extend_givens(&mut givens, g);
                    targs.push(tp);
                }

                Ok((TPattern::Constructor { name: con_key, args: targs, skolems }, subst, givens))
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
                let r = self.check_pattern(inner, expected, env);
                self.arising_at = outer;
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

    /// Add the givens of a nested pattern to its enclosing match's. The
    /// nested pattern was checked with the enclosing givens already applied
    /// to its expected type, so the two sets refine disjoint skolems; an
    /// earlier image may still mention a skolem the nested pattern refines
    /// (`a ~ [b]` then `b ~ Int`), so the earlier images are resolved
    /// through the new givens.
    fn extend_givens(acc: &mut SkolemMap, new: SkolemMap) {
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
        let outer = self.arising_at;
        let inner = self.enter_marked(expr);
        let r = if self.expr_depth >= crate::MAX_NESTING_DEPTH {
            Err(Self::expr_too_deep())
        } else {
            self.expr_depth += 1;
            let r = self.infer_expr_inner(inner, env);
            self.expr_depth -= 1;
            r
        };
        self.arising_at = outer;
        // The error is at the innermost expression whose inference failed
        // (`error_span`): this one, unless a part of it has said so first.
        if r.is_err() {
            self.blame(expr.start());
        }
        r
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
                    // Packing a value into a constrained existential
                    // constructor (`forall a. Show a => Showable a`) must
                    // prove the declared context for the packed type HERE:
                    // construction is the only moment the concrete type is
                    // still known — after it, only the constraint's evidence
                    // survives. Emit each declared constraint as a wanted on
                    // the instantiation of its existential variable.
                    if let Some(ci) = self.constructors.get(&con_key) {
                        for c in &ci.existential_constraints {
                            if let Some(t) = inst_map.iter()
                                .find(|(v, _)| v.name == c.type_var)
                                .map(|(_, t)| t.clone()) {
                                self.wanted.push((c.class_name.clone(), t, self.arising_at));
                            }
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
                            self.wanted.push(("Num".to_string(), Ty::Var(v.clone()), self.arising_at));
                        }
                        Ok((TExpr::new(TExprKind::Lit(Self::convert_literal(lit)), ty.clone()), ty, Subst::empty()))
                    }
                    Literal::Number(_) => {
                        let ty = self.fresh_var("_lit");
                        if let Ty::Var(v) = &ty {
                            self.wanted.push(("Fractional".to_string(), Ty::Var(v.clone()), self.arising_at));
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
                self.wanted.push(("Num".to_string(), ty.clone(), self.arising_at));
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
                        local_env.insert(param.clone(), Scheme::mono(param_ty.clone()));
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
                let sb = self.unify(&cond_ty, &Ty::Con("Bool".into()))
                    .inspect_err(|_| self.blame(cond.fault()))?;
                let s1 = s1.compose(&sb);
                let env2 = env.applied(&s1);
                let (tt, then_ty, s2) = self.infer_expr(then_branch, &env2)?;
                let env3 = env2.applied(&s2);
                let (te, else_ty, s3) = self.infer_expr(else_branch, &env3)?;
                // then/else agree cleanly on their own; a mismatch reconciling
                // them belongs at the else branch, not the clause head.
                let s4 = self.unify(&then_ty.apply_subst(&s3), &else_ty)
                    .inspect_err(|_| self.blame(else_branch.fault()))?;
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
                for v in expected.free_vars() {
                    let sk_id = self.next_var;
                    self.next_var += 1;
                    // Display by the SOURCE name (trim the freshener's id
                    // digits) so the diagnostic prints what the user wrote.
                    let sname = v.name.trim_end_matches(|ch: char| ch.is_ascii_digit()).to_string();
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

                // The CONSTRUCTOR's own fields in declaration order (see
                // `records.rs`: a field's position belongs to a
                // constructor, not to the field's name).
                let con_key = constructor.to_string();
                let field_order: Vec<(String, usize)> = self
                    .con_record_fields
                    .get(&con_key)
                    .map(|names| names.iter().cloned().enumerate().map(|(i, n)| (n, i)).collect())
                    .unwrap_or_default();

                // Build positional arguments in declaration order
                let num_fields = field_order.len();
                let mut ordered_args: Vec<Option<&Expr>> = vec![None; num_fields];
                for (name, val) in fields {
                    let pos = field_order.iter().position(|(n, _)| n == name);
                    match pos {
                        Some(i) => ordered_args[i] = Some(val),
                        None => return Err(DiagnosticKind::Other(format!(
                            "Unknown field '{}' for constructor '{}'",
                            self.source_name(name), constructor
                        ))),
                    }
                }

                // Check all fields are provided
                for (i, arg) in ordered_args.iter().enumerate() {
                    if arg.is_none() {
                        return Err(DiagnosticKind::Other(format!(
                            "Missing field '{}' in constructor '{}'",
                            field_order[i].0, constructor
                        )));
                    }
                }

                // Desugar to App(App(Con(name), arg1), arg2) ...
                let desugared = ordered_args.iter().fold(
                    Expr::Con(constructor.clone()),
                    |acc, arg| Expr::App(Box::new(acc), Box::new(arg.unwrap().clone())),
                );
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
                    let s_unify = self.unify(&op_ty, &expected_op)
                        .inspect_err(|_| self.blame(lhs.fault()))?;
                    subst.compose_with(&s_unify);
                    local_env.apply_subst_mut(&s_unify);
                    let bound_ty = param_ty.apply_subst(&s_unify);

                    // Bind parameter
                    if *param != "_" {
                        local_env.insert(param.to_string(), Scheme::mono(bound_ty.clone()));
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
                let s = self.unify(&rt, &cont_ty.apply_subst(&subst))
                    .inspect_err(|_| self.blame(cont_at))?;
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
            let mut tguards = Vec::new();
            for guard in &branch.guards {
                let genv = Self::branch_env(&branch_env, &subst, &givens);
                let (tcond, cond_ty, gs1) = self.infer_expr(&guard.condition, &genv)?;
                let gs2 = self.unify(&cond_ty.apply_subst(&gs1), &Ty::Con("Bool".into()))
                    .inspect_err(|_| self.blame(guard.condition.fault()))?;
                subst = subst.compose(&gs1).compose(&gs2);
                let genv2 = Self::branch_env(&branch_env, &subst, &givens);
                let ret = result_ty.apply_subst(&subst).demote_skolems(&givens);
                let (tgbody, gbs) = self.check_branch_body(&guard.body, &ret, &genv2, checking, refined)?;
                subst = subst.compose(&gbs);
                tguards.push(TGuard { condition: tcond, body: tgbody });
            }

            let tb = match &branch.body {
                Some(body) => {
                    let benv = Self::branch_env(&branch_env, &subst, &givens);
                    let ret = result_ty.apply_subst(&subst).demote_skolems(&givens);
                    let (tb, body_subst) = self.check_branch_body(body, &ret, &benv, checking, refined)?;
                    subst = subst.compose(&body_subst);
                    Some(tb)
                }
                // A guarded branch: its guard bodies were checked
                // against the result type above; there is no body.
                None => None,
            };
            // The case's result outlives the branch, so an unpacked
            // existential's skolem must not appear in it (e.g.
            // `case s of Foo x -> x`). Leaks into longer-lived types
            // that are not the result (an outer binder's type) are
            // caught by the same check at the clause boundary.
            self.check_existential_escape(&result_ty.apply_subst(&subst), skolems_before)?;
            tbranches.push(TCaseBranch { pattern: tp, guards: tguards, body: tb });
        }

        // Check exhaustiveness of case patterns
        let case_patterns: Vec<&Pattern> = branches.iter()
            .map(|b| &b.pattern)
            .collect();
        let resolved_scrut_ty = scrut_ty.apply_subst(&subst);
        // A case without alternatives has no pattern to read a constructor
        // set from: its coverage is a property of the scrutinee's TYPE
        // alone (`empty_case_witnesses`). A type inference has not fixed
        // yet is judged once the enclosing binding is solved.
        let missing = if !written_empty {
            self.check_exhaustiveness(&case_patterns, Some(&resolved_scrut_ty))
        } else if matches!(type_head(&resolved_scrut_ty), Ty::Var(_)) {
            self.empty_cases.push((resolved_scrut_ty.clone(), self.arising_at));
            Vec::new()
        } else {
            self.empty_case_witnesses(&resolved_scrut_ty)
        };
        if !missing.is_empty() {
            let fn_name = self.current_fn.clone().unwrap_or_else(|| "<expr>".into());
            let kind = DiagnosticKind::NonExhaustive(format!(
                "case expression in '{}': missing patterns for {}",
                fn_name, missing.join(", ")
            ));
            let ctx = format!("definition of '{}'", fn_name);
            // At the `case`: the marked expression being inferred (for a
            // case the compiler wrote, the construct it stands for — a
            // lambda over a pattern is marked at its backslash).
            match self.arising_at {
                Some(at) => self.push_error_span(kind, ctx, at),
                None => self.push_error_ctx(kind, ctx),
            }
        } else {
            let fn_name = self.current_fn.clone().unwrap_or_else(|| "<expr>".into());
            let warn_rows: Vec<Vec<PatCell<'_>>> = case_patterns.iter()
                .map(|p| vec![PatCell::P(p)])
                .collect();
            self.warn_literal_fallthrough(
                &format!("the case expression in '{}'", fn_name), &fn_name,
                &warn_rows, &[Some(resolved_scrut_ty.clone())], self.arising_at);
        }

        // Every case that leaves the checker is total (the invariant
        // `lower_match_failures` states): one that is not proven so gets
        // the alternative that fails. A rejected case needs none, and a
        // case without alternatives gets its own (`lower_match_failures`).
        if missing.is_empty()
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
    /// yields a result? The `Prove` posture of the coverage matrix over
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
        let rows: Vec<Vec<PatCell<'_>>> = patterns.iter().zip(tbranches)
            .filter(|(_, b)| b.guards.is_empty() || b.guards.iter().any(|g| guard_always_holds(&g.condition)))
            .map(|(p, _)| vec![PatCell::P(p)])
            .collect();
        self.missing_witnesses(&rows, &[Some(scrut_ty.clone())], 1, Posture::Prove).is_empty()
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
        let s = self.unify(&ret.apply_subst(&body_subst), &body_ty)
            .inspect_err(|_| {
                self.blame(body.fault());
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
                let s_arg = self.unify(&arg_ty, &skolem_body)
                    .inspect_err(|_| self.blame(arg.fault()))?;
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
                self.unify(&func_ty, &Ty::arrow_m(arg_ty, ret_ty.clone(), app_mult))
                    .inspect_err(|_| self.blame(arg.fault()))?
            }
        } else {
            // Not (yet) a function type: the application as a whole is
            // blamed, by `infer_expr`.
            self.unify(&func_ty, &Ty::arrow_m(arg_ty, ret_ty.clone(), app_mult))?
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
        let s2 = self.unify(&head_ty.apply_subst(&s1), &wanted)
            .inspect_err(|_| self.blame(source.fault()))?;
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
        let outer = self.arising_at;
        let inner = self.enter_marked(expr);
        let r = if self.expr_depth >= crate::MAX_NESTING_DEPTH {
            Err(Self::expr_too_deep())
        } else {
            self.expr_depth += 1;
            let r = self.check_expr_typed_inner(inner, expected, env);
            self.expr_depth -= 1;
            r
        };
        self.arising_at = outer;
        // As in `infer_expr`: an expression that does not have the expected
        // type is where the error is.
        if r.is_err() {
            self.blame(expr.start());
        }
        r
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
                let sb = self.unify(&cond_ty, &Ty::Con("Bool".into()))
                    .inspect_err(|_| self.blame(cond.fault()))?;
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
                        env_acc.insert(join.name.clone(), Scheme::mono(ret.apply_subst(&s)));
                        tgroups.push(vec![TLocalDef { name: join.name.clone(), patterns: Vec::new(), body: te }]);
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
                Ok((TExpr { kind: resolved_te.kind, ty: final_ty }, full_subst))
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
        let mut current = ty;
        // Skip forall
        if let Type::Forall { inner, .. } = current {
            current = inner;
        }
        // Walk arrow parameters
        while let Type::Arrow(param, ret, _) = current {
            self.check_callback_param(name, param);
            current = ret;
        }
    }

    /// If a parameter is a function type, check its return type ends in LuaIO/ScopedLuaIO.
    pub(super) fn check_callback_param(&mut self, export_name: &str, param: &Type) {
        // Unwrap parens
        let p = match param {
            Type::Paren(inner) => inner.as_ref(),
            _ => param,
        };
        // Check if this parameter is a function type
        if let Type::Arrow(..) = p {
            // Find the ultimate return type of this callback
            let mut ret = p;
            while let Type::Arrow(_, r, _) = ret {
                ret = r;
            }
            // Unwrap parens on return type
            let ret = match ret {
                Type::Paren(inner) => inner.as_ref(),
                _ => ret,
            };
            // Must be ScopedLuaIO or an IO-like type
            let is_lua_io = match ret {
                Type::ScopedLuaIO { .. } => true,
                Type::App(outer, _) => {
                    if let Type::App(con, _) = outer.as_ref() {
                        matches!(con.as_ref(), Type::Con(c) if c == "LuaIO")
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if !is_lua_io {
                self.errors.push(Diagnostic::in_context(
                    DiagnosticKind::Other(format!(
                        "Export '{}': callback parameter must return LuaIO s a. \
                         Lua functions are untrusted and assumed effectful.",
                        export_name
                    )),
                    format!("export declaration of '{}'", export_name),
                ));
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
            self.errors.push(Diagnostic::in_context(DiagnosticKind::Other(msg), ctx()));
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

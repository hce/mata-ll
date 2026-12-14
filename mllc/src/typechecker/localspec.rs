//! One copy of a class-polymorphic local binding per type it is used at.
//!
//! A `where`/`let` binding may be polymorphic in a type variable with a
//! class constraint — `g x = show x`, generalized to `Show a => a ->
//! String`, or a binding whose signature has a context
//! (`close_local_unit`, `local_sig_scheme`). Every use owes the
//! constraint at its own type, and the binding's body uses the class at a
//! type only the use knows. A top-level function in that position is
//! compiled once per type it is used at (the monomorphizer's
//! specializations); this pass does the same for a local binding, inside
//! the definition it belongs to, before the definition leaves the type
//! checker:
//!
//!   * each use of such a binding is at an instance of the binding's
//!     type; what the instance binds the constrained variables to
//!     (`LocalScheme::vars`) is the use's KEY;
//!   * the binding is replaced, where it stands in its group, by one copy
//!     per distinct key — its equations with the key substituted — and
//!     each use is rewritten to the copy of its key. A copy's body is
//!     scanned like any other code, so a use inside it (the binding's own
//!     recursion, a sibling, a binding of an enclosing group) takes the
//!     copy of ITS key;
//!   * a binding used at one key only keeps its name — it is the single
//!     monomorphic binding it always compiled to; one used at several has
//!     its copies named `name·1`, `name·2`, … in order of first use (a
//!     spelling no source name has); one never used is dropped (it is a
//!     function of its dictionaries, nothing evaluates it).
//!
//! After the pass no binding carries a scheme, and every type in a copy
//! is a type of the enclosing definition: a type variable of the
//! definition's own signature where the use is at one (the monomorphizer
//! then treats the copy like the rest of the body — specialized with it,
//! or reading the definition's dictionaries), a concrete type otherwise.
//!
//! Two uses cannot be served this way, and are compile errors:
//!
//!   * polymorphic recursion — a binding with a signature that uses
//!     itself at a larger type each time (`go :: Show a => Int -> a ->
//!     String; go n x = go (n - 1) [x]`) needs a copy per level. A
//!     top-level function falls back to dictionary passing there; a local
//!     binding has no dictionary form;
//!   * a use at the hidden type of an existential or a GADT match, by a
//!     binding that stands OUTSIDE that match: the class evidence at such
//!     a type is the dictionary the matched constructor carries, which
//!     only code inside the match can reach. (A binding inside the match
//!     — the `where` of an equation whose pattern unpacks the value —
//!     is served: its copy stands where the dictionary is in scope.)
//!
//! Both are documented in HASKDIFF.md; binding at the top level serves
//! them.

use super::*;
use std::collections::VecDeque;

/// As many copies as the monomorphizer keeps specializations of one
/// top-level function before it changes strategy (`mono::SPEC_LIMIT`).
const COPY_LIMIT: usize = 17;

struct PolyBinding {
    name: String,
    scheme: LocalScheme,
    /// The binding's equations, as checked (the scheme taken off).
    equations: Vec<TLocalDef>,
    /// Where the binding's first equation stood in its group.
    position: usize,
    /// The keys demanded so far, in order of first use, each with the
    /// provisional name its uses carry until the group is finished.
    copies: Vec<(Vec<Ty>, String)>,
}

/// One binding group being rewritten.
struct Frame {
    uid: usize,
    polys: Vec<PolyBinding>,
    /// (binding, copy) pairs demanded and not yet made.
    queue: VecDeque<(usize, usize)>,
    /// The copies made: (binding, copy, equations).
    made: Vec<(usize, usize, Vec<TLocalDef>)>,
    /// How much of `LocalSpec::skolems` was in scope where the group
    /// stands.
    skolem_mark: usize,
}

struct LocalSpec<'c> {
    ck: &'c Checker,
    frames: Vec<Frame>,
    /// The value binders in force, innermost last: a name, and — when it
    /// is a class-polymorphic binding of a group being rewritten — which
    /// one (frame, binding). A lookup takes the innermost binder of the
    /// name, so a parameter or an inner binding hides an outer one.
    scope: Vec<(String, Option<(usize, usize)>)>,
    /// The rigid type variables the patterns in force mention, innermost
    /// last: the hidden types of the matches around the current point.
    skolems: Vec<u32>,
    next_uid: usize,
    next_skolem: u32,
    errors: Vec<(DiagnosticKind, Option<Span>, Vec<String>)>,
}

impl Checker {
    /// Rewrite the class-polymorphic local bindings of a checked function
    /// into one copy per type they are used at (see the module comment).
    pub(super) fn specialize_locals(&mut self, name: &str, clauses: &mut [TClause]) {
        let mut pass = LocalSpec {
            ck: self,
            frames: Vec::new(),
            scope: Vec::new(),
            skolems: Vec::new(),
            next_uid: 0,
            next_skolem: self.next_var,
            errors: Vec::new(),
        };
        for clause in clauses.iter_mut() {
            let binds = std::mem::take(&mut clause.where_binds);
            let mut rest: Vec<&mut TExpr> = Vec::new();
            for g in clause.guards.iter_mut() {
                rest.push(&mut g.condition);
                rest.push(&mut g.body);
            }
            if let Some(b) = clause.body.as_mut() {
                rest.push(b);
            }
            let mark = pass.scope.len();
            for p in &clause.patterns {
                p.for_each_var(&mut |v| pass.scope.push((v.to_string(), None)));
                pattern_skolems(p, &mut pass.skolems);
            }
            clause.where_binds = pass.group(binds, &mut rest);
            pass.scope.truncate(mark);
            pass.skolems.clear();
        }
        let LocalSpec { next_skolem, errors, .. } = pass;
        self.next_var = next_skolem;
        for (kind, at, notes) in errors {
            let before = self.errors.len();
            let at = at.or_else(|| clauses.first().and_then(|c| c.span)).unwrap_or_default();
            self.push_error_span(kind, self.def_context(name), at);
            if self.errors.len() > before && let Some(diag) = self.errors.last_mut() {
                diag.notes.extend(notes);
            }
        }
    }
}

impl LocalSpec<'_> {
    /// Rewrite one binding group and everything in its scope: `binds`,
    /// and `rest` — the body of a `let`, the guards and body of an
    /// equation with a `where`. Returns the group's bindings.
    fn group(&mut self, binds: Vec<TLocalDef>, rest: &mut [&mut TExpr]) -> Vec<TLocalDef> {
        let fi = self.frames.len();
        let uid = self.next_uid;
        self.next_uid += 1;
        let mut polys: Vec<PolyBinding> = Vec::new();
        let mut plain: Vec<(usize, TLocalDef)> = Vec::new();
        let mark = self.scope.len();
        for (position, mut b) in binds.into_iter().enumerate() {
            match b.scheme.take() {
                Some(scheme) => match polys.iter_mut().find(|p| p.name == b.name) {
                    Some(p) => p.equations.push(b),
                    None => {
                        self.scope.push((b.name.clone(), Some((fi, polys.len()))));
                        polys.push(PolyBinding {
                            name: b.name.clone(),
                            scheme: *scheme,
                            equations: vec![b],
                            position,
                            copies: Vec::new(),
                        });
                    }
                },
                None => {
                    // (An equation of a class-polymorphic binding always
                    // carries the scheme; a plain binding of a name seen
                    // before is a further equation of that plain binding.)
                    if !plain.iter().any(|(_, p)| p.name == b.name) {
                        self.scope.push((b.name.clone(), None));
                    }
                    plain.push((position, b));
                }
            }
        }
        let any = !polys.is_empty();
        self.frames.push(Frame {
            uid,
            polys,
            queue: VecDeque::new(),
            made: Vec::new(),
            skolem_mark: self.skolems.len(),
        });
        for (_, b) in plain.iter_mut() {
            self.def(b);
        }
        for e in rest.iter_mut() {
            self.scan(e);
        }
        // Make the copies demanded, each of which may demand more — of
        // this group or of an enclosing one.
        while let Some((pi, ci)) = self.frames[fi].queue.pop_front() {
            let ck = self.ck;
            let poly = &self.frames[fi].polys[pi];
            let map: HashMap<TyVar, Ty> = poly.scheme.vars.iter().cloned()
                .zip(poly.copies[ci].0.iter().cloned())
                .collect();
            let subst = Subst::from_map(map);
            let name = poly.copies[ci].1.clone();
            let fams = &ck.ty_families;
            let at_key = |t: &Ty| {
                let t = t.apply_subst(&subst);
                if fams.is_empty() || !crate::types::mentions_type_family(&t, fams) {
                    return t;
                }
                crate::types::reduce_type_families(&t, fams).unwrap_or(t)
            };
            let mut equations = poly.equations.clone();
            for eq in equations.iter_mut() {
                eq.name = name.clone();
                for p in eq.patterns.iter_mut() {
                    p.map_types(&at_key);
                }
                eq.body.map_types(&at_key);
            }
            for eq in equations.iter_mut() {
                self.def(eq);
            }
            self.frames[fi].made.push((pi, ci, equations));
        }
        self.scope.truncate(mark);
        let frame = self.frames.pop().expect("the frame pushed above");
        if !any {
            return plain.into_iter().map(|(_, b)| b).collect();
        }
        // The final names, and the group in the order the program wrote
        // it: each binding's copies where the binding stood, in order of
        // first use.
        let mut rename: HashMap<String, String> = HashMap::new();
        for p in &frame.polys {
            for (ci, (_, provisional)) in p.copies.iter().enumerate() {
                let name = if p.copies.len() == 1 {
                    p.name.clone()
                } else {
                    crate::ast::minted(&p.name, &(ci + 1).to_string())
                };
                rename.insert(provisional.clone(), name);
            }
        }
        let mut placed: Vec<(usize, usize, TLocalDef)> = plain.into_iter()
            .map(|(position, b)| (position, 0, b))
            .collect();
        let mut made = frame.made;
        made.sort_by_key(|(pi, ci, _)| (*pi, *ci));
        for (pi, ci, equations) in made {
            for eq in equations {
                placed.push((frame.polys[pi].position, ci, eq));
            }
        }
        placed.sort_by_key(|(position, ci, _)| (*position, *ci));
        let mut out: Vec<TLocalDef> = placed.into_iter().map(|(_, _, b)| b).collect();
        for b in out.iter_mut() {
            if let Some(name) = rename.get(&b.name) {
                b.name = name.clone();
            }
            Self::rename(&mut b.body, &rename);
        }
        for e in rest.iter_mut() {
            Self::rename(e, &rename);
        }
        out
    }

    /// One equation of a binding: its parameters bind over its body.
    fn def(&mut self, b: &mut TLocalDef) {
        let mark = self.scope.len();
        let skolem_mark = self.skolems.len();
        for p in &b.patterns {
            p.for_each_var(&mut |v| self.scope.push((v.to_string(), None)));
            pattern_skolems(p, &mut self.skolems);
        }
        self.scan(&mut b.body);
        self.scope.truncate(mark);
        self.skolems.truncate(skolem_mark);
    }

    fn scan(&mut self, e: &mut TExpr) {
        match &mut e.kind {
            TExprKind::Var(n) | TExprKind::OpFunc(n) => {
                let hit = self.scope.iter().rev().find(|(name, _)| name == n).and_then(|(_, p)| *p);
                if let Some((fi, pi)) = hit
                    && let Some(provisional) = self.demand(fi, pi, &e.ty, e.span)
                {
                    *n = provisional;
                }
            }
            // An infix use names its operator on the node: the operator's
            // type is the node's, read back from the operands and the
            // result.
            TExprKind::InfixApp { op, lhs, rhs } => {
                let hit = self.scope.iter().rev().find(|(name, _)| name == op).and_then(|(_, p)| *p);
                if let Some((fi, pi)) = hit {
                    let op_ty = Ty::arrow(lhs.ty.clone(), Ty::arrow(rhs.ty.clone(), e.ty.clone()));
                    if let Some(provisional) = self.demand(fi, pi, &op_ty, e.span) {
                        *op = provisional;
                    }
                }
                self.scan(lhs);
                self.scan(rhs);
            }
            TExprKind::Lambda { params, body } => {
                let mark = self.scope.len();
                let skolem_mark = self.skolems.len();
                for (p, ty) in params.iter() {
                    self.scope.push((p.clone(), None));
                    type_skolems(ty, &mut self.skolems);
                }
                self.scan(body);
                self.scope.truncate(mark);
                self.skolems.truncate(skolem_mark);
            }
            TExprKind::Case { scrutinee, branches } => {
                self.scan(scrutinee);
                for b in branches.iter_mut() {
                    let mark = self.scope.len();
                    let skolem_mark = self.skolems.len();
                    b.pattern.for_each_var(&mut |v| self.scope.push((v.to_string(), None)));
                    pattern_skolems(&b.pattern, &mut self.skolems);
                    for g in b.guards.iter_mut() {
                        self.scan(&mut g.condition);
                        self.scan(&mut g.body);
                    }
                    if let Some(body) = b.body.as_mut() {
                        self.scan(body);
                    }
                    self.scope.truncate(mark);
                    self.skolems.truncate(skolem_mark);
                }
            }
            TExprKind::Let { binds, body } => {
                let taken = std::mem::take(binds);
                *binds = self.group(taken, &mut [body.as_mut()]);
            }
            _ => e.visit_children_mut(&mut |c| self.scan(c)),
        }
    }

    /// A use of the class-polymorphic binding `pi` of frame `fi` at type
    /// `use_ty`: the provisional name of the copy it takes, demanding the
    /// copy if this is the first use at its key. `None` when the use
    /// cannot be served (reported).
    fn demand(&mut self, fi: usize, pi: usize, use_ty: &Ty, at: Option<Span>) -> Option<String> {
        let poly = &self.frames[fi].polys[pi];
        // The use's type with its own variables rigid, so matching binds
        // the binding's variables and never the other way round.
        let mut rigid: HashMap<TyVar, Ty> = HashMap::new();
        let mut back: HashMap<u32, Ty> = HashMap::new();
        for v in use_ty.free_vars() {
            let id = self.next_skolem;
            self.next_skolem += 1;
            rigid.insert(v.clone(), Ty::Skolem(v.name.clone(), id));
            back.insert(id, Ty::Var(v));
        }
        let rigid_use = use_ty.apply_subst(&Subst::from_map(rigid));
        let matched = crate::types::unify_deferring(
            &poly.scheme.ty, &rigid_use, &self.ck.ty_families, &mut Vec::new());
        let key: Vec<Ty> = match matched {
            Ok(us) => poly.scheme.vars.iter()
                .map(|v| Ty::Var(v.clone()).apply_subst(&us).demote_skolems(&back))
                .collect(),
            Err(_) => {
                // Every use was instantiated from the binding's scheme, so
                // this cannot happen; said aloud rather than compiled into
                // a reference to a binding that is not there.
                self.errors.push((
                    DiagnosticKind::Other(format!(
                        "compiler bug: the use of the local binding '{}' at type '{}' is not an \
                         instance of the binding's type '{}'",
                        crate::ast::shown(&poly.name), use_ty, poly.scheme.ty,
                    )),
                    at,
                    Vec::new(),
                ));
                return None;
            }
        };
        if let Some((_, name)) = poly.copies.iter().find(|(k, _)| *k == key) {
            return Some(name.clone());
        }
        let shown = crate::ast::shown(&poly.name).into_owned();
        // A rigid type in the key is a hidden type: served only if the
        // match that hides it encloses the binding's group.
        let in_scope = &self.skolems[..self.frames[fi].skolem_mark];
        let mut hidden: Vec<(String, u32)> = Vec::new();
        for t in &key {
            t.collect_skolems(&mut hidden);
        }
        if hidden.iter().any(|(_, id)| !in_scope.contains(id)) {
            if !self.errors.iter().any(|(_, a, _)| *a == at) {
                self.errors.push((
                    DiagnosticKind::Other(format!(
                        "the local binding '{shown}' is used at a type that is hidden inside a \
                         pattern match ('{}'): its class constraint there is met by the dictionary \
                         the matched constructor carries, which '{shown}', bound outside the match, \
                         cannot reach — move '{shown}' to the top level, or into the alternative \
                         that uses it (a 'where' of the equation whose pattern unpacks the value is \
                         inside the match)",
                        key.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(", "),
                    )),
                    at,
                    vec![
                        "GHC passes the dictionary to the local binding as an argument; mata-ll \
                         compiles a class-polymorphic local binding once per type it is used at \
                         (HASKDIFF.md, \"Class-polymorphic local bindings\")".to_string(),
                    ],
                ));
            }
            return None;
        }
        if poly.copies.len() >= COPY_LIMIT {
            if !self.errors.iter().any(|(k, _, _)| matches!(k, DiagnosticKind::Other(m) if m.contains(&format!("'{shown}' is used at more than")))) {
                self.errors.push((
                    DiagnosticKind::Other(format!(
                        "the local binding '{shown}' is used at more than {COPY_LIMIT} distinct \
                         types: a class-polymorphic local binding is compiled once per type it is \
                         used at, and a binding that uses itself at a larger type at every level \
                         (polymorphic recursion) would need a copy per level — move '{shown}' to \
                         the top level, where such a function is compiled with dictionary passing",
                    )),
                    at,
                    vec![
                        "GHC passes the dictionary to the local binding as an argument, so the \
                         recursion needs no copies (HASKDIFF.md, \"Class-polymorphic local \
                         bindings\")".to_string(),
                    ],
                ));
            }
            return None;
        }
        let uid = self.frames[fi].uid;
        let poly = &mut self.frames[fi].polys[pi];
        let provisional = format!("{}\u{1}{}\u{1}{}", poly.name, uid, poly.copies.len());
        poly.copies.push((key, provisional.clone()));
        let ci = poly.copies.len() - 1;
        self.frames[fi].queue.push_back((pi, ci));
        Some(provisional)
    }

    /// Give every use its copy's final name. A provisional name is unique
    /// in the program, so no scope has to be followed.
    fn rename(e: &mut TExpr, names: &HashMap<String, String>) {
        match &mut e.kind {
            TExprKind::Var(n) | TExprKind::OpFunc(n) | TExprKind::InfixApp { op: n, .. } => {
                if n.contains('\u{1}') && let Some(name) = names.get(n.as_str()) {
                    *n = name.clone();
                }
            }
            _ => {}
        }
        e.visit_children_mut(&mut |c| Self::rename(c, names));
    }
}

/// The rigid type variables the types of `p` mention.
fn pattern_skolems(p: &TPattern, out: &mut Vec<u32>) {
    match p {
        TPattern::Var(_, ty) | TPattern::LitPat(_, ty) => type_skolems(ty, out),
        TPattern::Constructor { args, givens, .. } => {
            for (_, t) in &givens.vars {
                type_skolems(t, out);
            }
            for (l, r) in &givens.eqs {
                type_skolems(l, out);
                type_skolems(r, out);
            }
            for a in args {
                pattern_skolems(a, out);
            }
        }
        TPattern::Tuple(ps) => {
            for a in ps {
                pattern_skolems(a, out);
            }
        }
        TPattern::Paren(inner) | TPattern::As(_, inner) | TPattern::Bang(inner) => pattern_skolems(inner, out),
        TPattern::LitEq { value, .. } => type_skolems(&value.ty, out),
        TPattern::Wildcard => {}
    }
}

fn type_skolems(ty: &Ty, out: &mut Vec<u32>) {
    if !ty.mentions_skolem() {
        return;
    }
    let mut found: Vec<(String, u32)> = Vec::new();
    ty.collect_skolems(&mut found);
    out.extend(found.into_iter().map(|(_, id)| id));
}

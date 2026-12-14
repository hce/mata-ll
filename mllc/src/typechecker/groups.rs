//! Dependency analysis of a local declaration group (`let`, do-`let`,
//! `where`): Haskell 2010 §4.5.1. The bindings of a group are checked in
//! dependency order, one strongly connected component of the "uses"
//! relation at a time, and each component is generalized before the
//! components that use it are checked — so a binding is polymorphic for
//! every binding that depends on it and not the other way round, wherever
//! the two stand in the source (`let { h = (g 1, g True); g = \x -> x }`).
//!
//! The components are computed by `kind::dependency_groups`, the Tarjan
//! walk the top level uses for its type declarations. (Top-level VALUE
//! bindings need no analysis: every one has a signature, and a use of a
//! binding with a signature is not a dependency — §4.5.2.)
//!
//! GHC does this in two steps, and both are reproduced because they
//! decide different things:
//!
//!   * the components of the full relation (`outer`) are the units whose
//!     free variables decide whether a binding may be generalized at all
//!     (`Binder`, MonoLocalBinds: the group must be closed);
//!   * inside one, the relation without the uses of bindings that have a
//!     signature gives the units that are inferred together (`units`): a
//!     binding with a signature is polymorphic for the others even inside
//!     its own cycle, and is checked on its own.

use super::*;
use std::collections::HashMap;

/// One typing unit: the bindings inferred together and generalized
/// together.
pub(super) struct Unit {
    /// The bindings of the unit, as indices into `Groups::names`,
    /// ascending (source order).
    pub(super) slots: Vec<usize>,
    /// The component of the full relation the unit belongs to
    /// (`Groups::outer`).
    pub(super) outer: usize,
}

/// A local group split for checking. A binding is a NAME: a function of
/// several equations is one binding.
pub(super) struct Groups {
    /// The bound names, in source order of their first equation.
    pub(super) names: Vec<String>,
    /// For each name, the variables its equations mention free, in order
    /// of first occurrence (its own name and its siblings' included).
    pub(super) fvs: Vec<Vec<String>>,
    /// The components of the full "uses" relation, in dependency order.
    pub(super) outer: Vec<Vec<usize>>,
    /// The typing units, in dependency order.
    pub(super) units: Vec<Unit>,
}

impl Groups {
    /// Split `binds`; `signed(name)` says whether the binding has a type
    /// signature the checker could read.
    pub(super) fn of(binds: &[LocalDef], signed: impl Fn(&str) -> bool) -> Groups {
        let mut names: Vec<String> = Vec::new();
        let mut slot_of: HashMap<&str, usize> = HashMap::new();
        let mut fvs: Vec<Vec<String>> = Vec::new();
        for ld in binds {
            let slot = *slot_of.entry(ld.name.as_str()).or_insert_with(|| {
                names.push(ld.name.clone());
                fvs.push(Vec::new());
                names.len() - 1
            });
            for v in free_vars(ld) {
                if !fvs[slot].contains(&v) {
                    fvs[slot].push(v);
                }
            }
        }
        let deps: Vec<Vec<usize>> = fvs.iter()
            .map(|vs| vs.iter().filter_map(|v| slot_of.get(v.as_str()).copied()).collect())
            .collect();
        let outer = kind::dependency_groups(&deps);
        let mut units = Vec::new();
        for (oi, members) in outer.iter().enumerate() {
            if members.len() == 1 {
                units.push(Unit { slots: members.clone(), outer: oi });
                continue;
            }
            // Inside a cycle: the same relation without the uses of the
            // members that have a signature.
            let local: HashMap<usize, usize> = members.iter().enumerate().map(|(i, s)| (*s, i)).collect();
            let inner_deps: Vec<Vec<usize>> = members.iter()
                .map(|s| deps[*s].iter()
                    .filter(|d| !signed(&names[**d]))
                    .filter_map(|d| local.get(d).copied())
                    .collect())
                .collect();
            for unit in kind::dependency_groups(&inner_deps) {
                units.push(Unit { slots: unit.into_iter().map(|i| members[i]).collect(), outer: oi });
            }
        }
        Groups { names, fvs, outer, units }
    }
}

/// The variables one equation of a local binding mentions free, in order
/// of first occurrence: every name its right-hand side refers to that
/// neither its own parameter patterns nor a binder inside it binds.
///
/// An explicit work list instead of recursion — a right-hand side nests
/// as deep as the program wrote it. `bound` counts the binders in force
/// for each name; a scope is entered by a `Bind` item and left by the
/// `Unbind` item pushed beneath what it scopes over.
fn free_vars(ld: &LocalDef) -> Vec<String> {
    enum Item<'a> {
        Expr(&'a Expr),
        Def(&'a LocalDef),
        Bind(Vec<String>),
        Unbind(Vec<String>),
    }
    fn pattern_vars(p: &Pattern, out: &mut Vec<String>) {
        p.for_each_var(&mut |v| out.push(v.to_string()));
    }
    let mut out: Vec<String> = Vec::new();
    let mut bound: HashMap<String, usize> = HashMap::new();
    let mut work: Vec<Item> = vec![Item::Def(ld)];
    while let Some(item) = work.pop() {
        match item {
            Item::Bind(names) => {
                for n in names { *bound.entry(n).or_insert(0) += 1; }
            }
            Item::Unbind(names) => {
                for n in names {
                    if let Some(c) = bound.get_mut(&n) { *c = c.saturating_sub(1); }
                }
            }
            Item::Def(ld) => {
                let mut vars = Vec::new();
                for p in &ld.patterns { pattern_vars(p, &mut vars); }
                work.push(Item::Unbind(vars.clone()));
                work.push(Item::Expr(&ld.body));
                work.push(Item::Bind(vars));
            }
            Item::Expr(e) => {
                let name = |n: &str, out: &mut Vec<String>| {
                    if bound.get(n).copied().unwrap_or(0) == 0 && !out.iter().any(|o| o == n) {
                        out.push(n.to_string());
                    }
                };
                match e {
                    Expr::Var(n) | Expr::OpFunc(n) => name(n, &mut out),
                    Expr::Lambda { params, body } => {
                        let vars: Vec<String> = params.clone();
                        work.push(Item::Unbind(vars.clone()));
                        work.push(Item::Expr(body));
                        work.push(Item::Bind(vars));
                    }
                    Expr::Case { scrutinee, branches } => {
                        for br in branches.iter().rev() {
                            let mut vars = Vec::new();
                            pattern_vars(&br.pattern, &mut vars);
                            work.push(Item::Unbind(vars.clone()));
                            if let Some(b) = &br.body { work.push(Item::Expr(b)); }
                            for g in br.guards.iter().rev() {
                                work.push(Item::Expr(&g.body));
                                work.push(Item::Expr(&g.condition));
                            }
                            work.push(Item::Bind(vars));
                        }
                        work.push(Item::Expr(scrutinee));
                    }
                    Expr::Let { binds, body } => {
                        let vars: Vec<String> = binds.iter().map(|b| b.name.clone()).collect();
                        work.push(Item::Unbind(vars.clone()));
                        work.push(Item::Expr(body));
                        for b in binds.iter().rev() { work.push(Item::Def(b)); }
                        work.push(Item::Bind(vars));
                    }
                    Expr::Do(stmts) => {
                        // A statement's binders scope over the statements
                        // after it (a `let` statement's over its own
                        // right-hand sides too).
                        let mut all: Vec<String> = Vec::new();
                        let mut seq: Vec<Item> = Vec::new();
                        for s in stmts {
                            match s {
                                DoStmt::Expr(x) => seq.push(Item::Expr(x)),
                                DoStmt::Bind { name, expr } => {
                                    seq.push(Item::Expr(expr));
                                    seq.push(Item::Bind(vec![name.clone()]));
                                    all.push(name.clone());
                                }
                                DoStmt::PatternBind { pattern, expr, .. } => {
                                    let mut vars = Vec::new();
                                    pattern_vars(pattern, &mut vars);
                                    seq.push(Item::Expr(expr));
                                    all.extend(vars.iter().cloned());
                                    seq.push(Item::Bind(vars));
                                }
                                DoStmt::DoLet { binds } => {
                                    let vars: Vec<String> = binds.iter().map(|b| b.name.clone()).collect();
                                    all.extend(vars.iter().cloned());
                                    seq.push(Item::Bind(vars));
                                    for b in binds { seq.push(Item::Def(b)); }
                                }
                            }
                        }
                        work.push(Item::Unbind(all));
                        work.extend(seq.into_iter().rev());
                    }
                    // Every other form binds nothing: its operator, if
                    // it has one, is a reference, and its children are
                    // walked in source order (pushed in reverse). The
                    // match is exhaustive on purpose — a form added to
                    // `Expr` has to say here what it binds.
                    Expr::Con(_) | Expr::Lit(_) => {}
                    Expr::App(f, a) => {
                        work.push(Item::Expr(a));
                        work.push(Item::Expr(f));
                    }
                    Expr::InfixApp { op, lhs, rhs, .. } => {
                        name(op, &mut out);
                        work.push(Item::Expr(rhs));
                        work.push(Item::Expr(lhs));
                    }
                    Expr::OpChain(chain) => {
                        for (op, operand) in chain.rest.iter().rev() {
                            name(&op.name, &mut out);
                            work.push(Item::Expr(&operand.expr));
                        }
                        work.push(Item::Expr(&chain.first.expr));
                    }
                    Expr::Section { op, operand, .. } => {
                        name(&op.name, &mut out);
                        work.push(Item::Expr(operand));
                    }
                    Expr::If { cond, then_branch, else_branch } => {
                        work.push(Item::Expr(else_branch));
                        work.push(Item::Expr(then_branch));
                        work.push(Item::Expr(cond));
                    }
                    Expr::RecordCon { fields, .. } => {
                        for (_, x) in fields.iter().rev() { work.push(Item::Expr(x)); }
                    }
                    Expr::RecordUpdate { expr, updates } => {
                        for (_, x) in updates.iter().rev() { work.push(Item::Expr(x)); }
                        work.push(Item::Expr(expr));
                    }
                    Expr::Tuple(xs) => {
                        for x in xs.iter().rev() { work.push(Item::Expr(x)); }
                    }
                    Expr::Negate(x) | Expr::Ascription(x, _) | Expr::Paren(x) | Expr::Spanned(_, x) => {
                        work.push(Item::Expr(x));
                    }
                }
            }
        }
    }
    out
}

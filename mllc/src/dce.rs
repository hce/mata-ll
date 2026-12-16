//! Dead-code elimination over the monomorphized function set.
//!
//! Every program is compiled together with the mata-ll auto-prelude
//! (`map`/`filter`/`foldr`/… from `lib/Prelude.mll`), plus the monomorphized
//! specializations and derived instance methods produced by `mono`. Most
//! programs use a small fraction of these, yet all of them used to reach
//! codegen — so a one-line program carried the whole prelude as `__mll_fn`
//! slots.
//!
//! This pass keeps only the functions reachable from the program's entry
//! points — `main` and the exported functions — and drops the rest before
//! codegen. Reachability is the closure over the call graph: a function's
//! out-edges are the names it references in its clauses (Var/Con/OpFunc/
//! SpecCall/DictCall/DictAccess/operators) plus every constructor name its
//! patterns match. By construction no *kept* function can reference a
//! *dropped* one, so the emitted code stays well-formed; the integration
//! suite (which runs every output) is the backstop.
//!
//! Constructor-level DCE piggybacks on the same edge sets: a constructor is
//! live iff some kept function constructs it (a `Con`/`Var` reference) or
//! matches it in a pattern. A `data` definition none of whose constructors is
//! live moves from `data_defs` to `dropped_data_defs` — whole-definition
//! granularity, so tag numbering inside a kept definition never shifts.
//! Dropped definitions are NOT discarded: codegen still registers their
//! metadata (constructor tags, LuaDict string tags and field keys, FFI field
//! types) but emits no constructor functions for them. The metadata must
//! survive because a value of a dropped type can still flow through kept
//! code without being constructed or matched there — a LuaDict record built
//! by the Lua host and read only through field accessors needs its keyed
//! layout; only the constructor *functions* (`__mll_fn` slots) are dead
//! weight. This is what stops the four Prelude datatypes (`ExitValue`,
//! `Any`, `Either`, `Ordering` — 12 slots) from shipping in every file.
//!
//! A newtype constructor is dropped the same way: its function (a forcing
//! identity, for a first-class use) is emitted only when a kept function
//! names it, so the Prelude's and the library's newtypes cost a program
//! that does not pass their constructors around nothing.

use std::collections::{HashMap, HashSet};
use crate::tir::*;

/// Drop functions and instance methods not reachable from `main`/exports.
pub fn eliminate(mut module: TModule) -> TModule {
    // Pass-order witness: DCE's reachability walk must see the final call
    // graph, after fold and split.
    debug_assert_eq!(
        module.passes_run.last(),
        Some(&"split"),
        "dce must run on the split module"
    );
    module.passes_run.push("dce");
    // Out-edges for every function in the universe (functions + instance_fns).
    let mut edges: HashMap<String, HashSet<String>> = HashMap::new();
    for f in module.functions.iter().chain(module.instance_fns.iter()) {
        let mut refs = HashSet::new();
        for c in &f.clauses {
            collect_clause(c, &mut refs);
        }
        edges.insert(f.name.clone(), refs);
    }
    // Only names defined here can be kept or dropped; everything else (runtime
    // prelude, constructors, builtins) is out of scope for this pass.
    let defined: HashSet<&str> = edges.keys().map(String::as_str).collect();

    // Roots: main (when present) and every export.
    let mut reachable: HashSet<String> = HashSet::new();
    let mut work: Vec<String> = Vec::new();
    if module.has_main && defined.contains("main") {
        reachable.insert("main".to_string());
        work.push("main".to_string());
    }
    for e in &module.exports {
        if defined.contains(e.as_str()) && reachable.insert(e.clone()) {
            work.push(e.clone());
        }
    }
    // Transitive closure over the call graph.
    while let Some(name) = work.pop() {
        if let Some(refs) = edges.get(&name) {
            for r in refs {
                if defined.contains(r.as_str()) && reachable.insert(r.clone()) {
                    work.push(r.clone());
                }
            }
        }
    }

    module.functions.retain(|f| reachable.contains(&f.name));
    module.instance_fns.retain(|f| reachable.contains(&f.name));

    // Constructor liveness: the union of every kept function's references.
    // `collect_clause` gathered both expression names (Var/Con) and pattern
    // constructor names into the same set, so this is exactly "constructed or
    // matched by live code". Set-union order does not matter — membership is
    // deterministic — and `data_defs` keeps its source order, so emission
    // stays deterministic.
    let mut used: HashSet<&str> = HashSet::new();
    for name in &reachable {
        if let Some(refs) = edges.get(name) {
            used.extend(refs.iter().map(String::as_str));
        }
    }
    // Whole-definition granularity: a `data` stays emitted if ANY of its
    // constructors is live (tags are positional indices within the
    // definition, so partial emission would buy little and cost clarity).
    // Dead definitions are kept aside for metadata-only registration.
    let (kept, dropped): (Vec<_>, Vec<_>) = module
        .data_defs
        .drain(..)
        .partition(|d| d.constructors.iter().any(|c| used.contains(c.name.as_str())));
    module.data_defs = kept;
    module.dropped_data_defs.extend(dropped);
    // A newtype constructor's function serves its first-class uses only
    // (`map N xs`; a saturated `N e` is `e` since newtype_erase): one no
    // kept function names is not emitted. The name stays a newtype
    // constructor to codegen (`dropped_newtypes`).
    let (kept, dropped): (Vec<_>, Vec<_>) = module
        .newtypes
        .drain(..)
        .partition(|n| used.contains(n.as_str()));
    module.newtypes = kept;
    module.dropped_newtypes.extend(dropped);
    module
}

/// The names in scope as LOCAL binders at the point being walked: pattern
/// variables, lambda parameters, and the names of `let`/`where` bindings.
/// A `Var`, an operator or an `OpFunc` spelled like one of them is that
/// local, not the top-level function of the same name — a clause that
/// binds `all` in a pattern must not keep the Prelude's `all` (and
/// everything it calls) in the output. A stack, because scopes nest and
/// end; a name may be on it more than once.
type Scope = Vec<String>;

fn is_local(scope: &Scope, name: &str) -> bool {
    scope.iter().any(|b| b == name)
}

fn bind_pattern(p: &TPattern, scope: &mut Scope) {
    p.for_each_var(&mut |v| scope.push(v.to_string()));
}

/// A function clause, or one equation of a local binding: the patterns'
/// variables and the `where` bindings' names are in scope in the guards,
/// the body and every `where` binding (a `where` group is recursive).
fn collect_clause(clause: &TClause, refs: &mut HashSet<String>) {
    let mut scope = Scope::new();
    collect_equation(&clause.patterns, &clause.guards, clause.body.as_ref(), &clause.where_binds, &mut scope, refs);
}

fn collect_equation(
    patterns: &[TPattern],
    guards: &[TGuard],
    body: Option<&TExpr>,
    where_binds: &[TLocalDef],
    scope: &mut Scope,
    refs: &mut HashSet<String>,
) {
    let mark = scope.len();
    for p in patterns {
        collect_pattern(p, scope, refs);
        bind_pattern(p, scope);
    }
    for wb in where_binds {
        scope.push(wb.name.clone());
    }
    for g in guards {
        collect_expr(&g.condition, scope, refs);
        collect_expr(&g.body, scope, refs);
    }
    if let Some(b) = body { collect_expr(b, scope, refs); }
    for wb in where_binds {
        collect_equation(&wb.patterns, &[], Some(&wb.body), &[], scope, refs);
    }
    scope.truncate(mark);
}

/// Collect every constructor name a pattern matches. Function-level DCE never
/// needed patterns (matching a constructor calls no function), but
/// constructor-level DCE must count a match as a use: the matched type's
/// definition has to stay registered, and its constructors may be referenced
/// as values elsewhere in the same program.
fn collect_pattern(p: &TPattern, scope: &mut Scope, refs: &mut HashSet<String>) {
    match p {
        TPattern::Constructor { name, args, .. } => {
            refs.insert(name.clone());
            for a in args {
                collect_pattern(a, scope, refs);
            }
        }
        TPattern::Paren(inner) => collect_pattern(inner, scope, refs),
        TPattern::As(_, inner) | TPattern::Bang(inner) => collect_pattern(inner, scope, refs),
        TPattern::Tuple(elems) => {
            for e in elems {
                collect_pattern(e, scope, refs);
            }
        }
        // A resolved literal pattern references its type's `==` and the
        // converted literal's constant (see `TPattern::LitEq`): both are
        // uses, exactly as a guard `v == fromInteger k` would be.
        TPattern::LitEq { eq, value } => {
            collect_expr(eq, scope, refs);
            collect_expr(value, scope, refs);
        }
        TPattern::Var(_, _) | TPattern::Wildcard | TPattern::LitPat(..) => {}
    }
}

/// Collect every top-level name an expression might reference. A name a
/// local binder in scope spells is that local and no reference (`Scope`).
/// Beyond that, over-collection is safe: names that aren't defined
/// functions are filtered out by the caller.
fn collect_expr(e: &TExpr, scope: &mut Scope, refs: &mut HashSet<String>) {
    // The names THIS node references, and the nodes that bind: those walk
    // their own children under the binders and return. Every other node's
    // children are walked below — `for_each_child` is the one enumeration
    // of them.
    match &e.kind {
        TExprKind::Var(n) | TExprKind::OpFunc(n) => {
            if !is_local(scope, n) {
                refs.insert(n.clone());
            }
        }
        TExprKind::Con(n) => {
            refs.insert(n.clone());
        }
        TExprKind::DictAccess { method_name, .. } | TExprKind::DictMethod { method_name, .. } => {
            refs.insert(method_name.clone());
        }
        TExprKind::InfixApp { op, .. } => {
            if !is_local(scope, op) {
                refs.insert(op.clone());
            }
        }
        TExprKind::Lambda { params, body } => {
            let mark = scope.len();
            scope.extend(params.iter().map(|(p, _)| p.clone()));
            collect_expr(body, scope, refs);
            scope.truncate(mark);
            return;
        }
        TExprKind::Case { scrutinee, branches } => {
            collect_expr(scrutinee, scope, refs);
            for b in branches {
                collect_equation(std::slice::from_ref(&b.pattern), &b.guards, b.body.as_ref(), &[], scope, refs);
            }
            return;
        }
        TExprKind::Let { binds, body } => {
            // A `let` group is recursive: every binding's name is in scope
            // in every binding and in the body.
            let mark = scope.len();
            scope.extend(binds.iter().map(|b| b.name.clone()));
            for b in binds {
                collect_equation(&b.patterns, &[], Some(&b.body), &[], scope, refs);
            }
            collect_expr(body, scope, refs);
            scope.truncate(mark);
            return;
        }
        TExprKind::SpecCall { specialized, .. } => {
            // `original` is NOT a reference: no emitter reads it (emission
            // comes entirely from `specialized`), so it keeps nothing
            // live.  Rooting it used to be invisible — a SpecCall only
            // occurred inside its own wrapper's body, where `original` is
            // that same wrapper — but the fold pass now splices FFI
            // wrapper bodies to call sites, and the spliced SpecCall must
            // not retain the dead wrapper it came from.
            // The variants that thread mata-ll functions keep them live;
            // the FFI kinds carry Lua host names — nothing to keep live.
            match specialized {
                SpecKind::Dict { methods, .. } => {
                    for (_, impl_name) in methods {
                        refs.insert(impl_name.clone());
                    }
                }
                SpecKind::DictCtor { methods, .. } => {
                    for (_, impl_name, _) in methods {
                        refs.insert(impl_name.clone());
                    }
                }
                SpecKind::ListEq(name)
                | SpecKind::MaybeEq(name)
                | SpecKind::NotEq(name)
                | SpecKind::ShowList(name)
                | SpecKind::ShowMaybe(name)
                | SpecKind::ShowsPrecOf(name)
                | SpecKind::ListCmp(name)
                | SpecKind::MaybeCmp(name)
                | SpecKind::MaybeLt(name)
                | SpecKind::OrdFromCmp { cmp: name, .. }
                | SpecKind::OrdFromLt { lt: name, .. }
                | SpecKind::KeyEncList(name)
                | SpecKind::KeyEncMaybe(name) => {
                    refs.insert(name.clone());
                }
                SpecKind::TupleEq(names) | SpecKind::TupleCmp(names) | SpecKind::KeyEncTuple(names) => {
                    for name in names {
                        refs.insert(name.clone());
                    }
                }
                SpecKind::TupleLt { cmps, lt } => {
                    for name in cmps {
                        refs.insert(name.clone());
                    }
                    refs.insert(lt.clone());
                }
                SpecKind::HmOp { enc, cmp, .. } => {
                    for name in enc.iter().chain(cmp.iter()) {
                        refs.insert(name.clone());
                    }
                }
                SpecKind::Host(_)
                | SpecKind::Io(_)
                | SpecKind::Iter(_)
                | SpecKind::Try(_)
                | SpecKind::Pcall(_)
                | SpecKind::IoPcall(_)
                | SpecKind::Const(_)
                | SpecKind::TupGet(_)
                | SpecKind::ConTag { .. } => {}
                // Decided and replaced before mono returns (verify.rs
                // refuses a module where one survived).
                SpecKind::DictDemand { class, ty } => unreachable!(
                    "undecided '{class}' dictionary demand for '{ty}' reached dce"),
            }
        }
        TExprKind::DictCall { func_name, .. } => {
            refs.insert(func_name.clone());
        }
        TExprKind::Lit(_)
        | TExprKind::App(..)
        | TExprKind::Negate(_)
        | TExprKind::Paren(_)
        | TExprKind::If { .. }
        | TExprKind::Tuple(_)
        | TExprKind::RecordUpdate { .. }
        | TExprKind::OutgoingCallback { .. }
        | TExprKind::FfiMaybeArg { .. } => {}
    }
    e.for_each_child(&mut |c| collect_expr(c, scope, refs));
}

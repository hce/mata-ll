//! FFI boundary validation: the checker's half of the boundary.
//!
//! What crosses how is decided in ONE place, `crate::boundary`: a type has a
//! boundary form or it has none. This module asks that question for every
//! position of every `export` and FFI import and turns a missing form into
//! the diagnostic — the binder, the position, the type, the direction, and
//! a `note:` with what to write instead. Codegen asks the same function for
//! the same positions and converts by the form it gets, so a signature
//! accepted here is converted, at every depth, by what accepted it.
//!
//! A polymorphic import is checked twice: its declaration here (its
//! variables stand for types its uses choose), and every use once
//! monomorphization has fixed those types (`check_boundary_uses`).

use super::*;
use crate::boundary::{self, CallForm, Cx, Dir, Fault, ImportSig, Sub, TypeDef, Why};

/// Which side of the FFI boundary a signature describes. Fixes the crossing
/// direction of every position and the diagnostic phrasing.
#[derive(Clone, Copy)]
pub(super) enum BoundaryKind {
    /// An `export`ed mata-ll function the host calls: arguments arrive from
    /// Lua, the result goes out.
    Export,
    /// An FFI import mata-ll calls into Lua: arguments go out to the host,
    /// the result comes back in.
    FfiImport,
}

impl BoundaryKind {
    /// How the failing crossing is described in the diagnostic.
    fn dir_phrase(self, dir: Dir) -> &'static str {
        match (self, dir) {
            (BoundaryKind::Export, Dir::In) =>
                "cross into mata-ll from Lua (argument direction)",
            (BoundaryKind::Export, Dir::Out) =>
                "cross out to Lua from mata-ll (result direction)",
            (BoundaryKind::FfiImport, Dir::In) =>
                "cross into mata-ll from Lua (the host's return value)",
            (BoundaryKind::FfiImport, Dir::Out) =>
                "cross out to Lua from mata-ll (an argument to the host)",
        }
    }

    /// The diagnostic's subject prefix ("Export 'f'…" / "FFI import 'f'…").
    fn subject(self) -> &'static str {
        match self {
            BoundaryKind::Export => "Export",
            BoundaryKind::FfiImport => "FFI import",
        }
    }

    /// The diagnostic's context line.
    fn context(self) -> &'static str {
        match self {
            BoundaryKind::Export => "export declaration of",
            BoundaryKind::FfiImport => "FFI declaration of",
        }
    }
}

/// Peel `App(App(Con(H), a), b)` into `(Some("H"), [a, b])`, so `HashMap k
/// v` → `("HashMap", [k, v])` and `Tree a` → `("Tree", [a])`. A non-`Con`
/// head yields `None`.
pub(super) fn decompose_ty_app(ty: &Ty) -> (Option<&str>, Vec<&Ty>) {
    boundary::decompose(ty)
}

/// Rename EVERY free type variable in the given types to friendly single
/// letters (`a`, `b`, …), sharing one map so the same variable reads the same
/// on every side of the message. Unlike the diagnostic renderer's
/// `pretty_var_subst` — which preserves user-written names — this renames a
/// freshened user var (`a890`) too, because an export error's variables have no
/// meaningful source name to keep (the export is being rejected *for* being
/// polymorphic) and a leaked internal spelling is noise.
fn friendly_export_tys(tys: &[&Ty]) -> Vec<Ty> {
    let mut vars: Vec<TyVar> = Vec::new();
    for t in tys {
        for v in t.free_vars() {
            if !vars.contains(&v) { vars.push(v); }
        }
    }
    let mut map: HashMap<TyVar, Ty> = HashMap::new();
    for (i, v) in vars.iter().enumerate() {
        map.insert(v.clone(), Ty::Var(TyVar { name: crate::types::pretty_var_name(i), id: v.id }));
    }
    let sub = Subst::from_map(map);
    tys.iter().map(|t| t.apply_subst(&sub)).collect()
}

/// The `note:` line explaining why `culprit` has no form in direction
/// `dir`, and what to write instead.
fn export_ffi_note(culprit: &Ty, dir: Dir, why: Why) -> String {
    let (head, _) = decompose_ty_app(culprit);
    match why {
        Why::Polymorphic =>
            "Lua has no representation for a polymorphic value; give the export a \
             concrete type.".to_string(),
        Why::Action if dir == Dir::In =>
            "a Lua caller cannot supply an IO/LuaIO action; only a callback (a \
             function returning LuaIO) may cross inward.".to_string(),
        Why::Action =>
            "an action is not a value a Lua host can hold: handed over, it would be \
             the closure mata-ll runs it by, which the host cannot run. The one \
             action that crosses outward is the RESULT of an export (the export \
             performs it when the host calls it) or of a callback. Perform the \
             action and pass its result, or export it as an action of its own."
                .to_string(),
        Why::Function =>
            "a callback is only marshalled as a DIRECT top-level argument of the \
             export (returning LuaIO); a function nested in a container/result, or \
             a callback that itself takes a callback, is not.".to_string(),
        Why::MapKey =>
            "a HashMap crosses as a Lua table indexed by its keys, so the key type \
             must be a scalar the host can index by: Int, Number, String, \
             ByteString or Bool (or a newtype over one).".to_string(),
        Why::Endless =>
            "this type has no finite description at the boundary: a newtype that is \
             its own field has no values, and a type that instantiates itself at a \
             larger type at every level of its recursion never repeats. A recursive \
             LuaDict record or newtype whose recursion returns to the same type \
             (a tree with a list of subtrees) crosses at every depth.".to_string(),
        Why::CallbackNotLuaIO =>
            "a callback handed to an export is a Lua function: untrusted and assumed \
             effectful, so the function type the newtype wraps must return \
             `LuaIO s a`.".to_string(),
        Why::Undetermined =>
            "this use does not fix the type the import's variable stands for, so \
             the compiler cannot tell how its values cross to Lua; give the function \
             that makes the call a signature at a concrete type.".to_string(),
        Why::NilMapValue =>
            "a value's Lua form is nil for `Nothing`, `()` and `AnyNull` (and for a \
             newtype over one of these, or the threaded state of a fold, which may be \
             any of them), and assigning nil to a key of a Lua table removes the key: \
             the host would receive the map without that entry. Declare a type whose \
             values are never nil for Lua: a list of pairs (`[(k, Maybe a)]` — a list \
             keeps a nil element, it carries its length in the field `n`), a map to a \
             `LuaDict` record that has the optional value as a field, a map to a list, \
             or — when an absent entry and a `Nothing` entry mean the same — `HashMap \
             k a` with those entries left out. For a set, use `HashMap k Bool` or the \
             list of keys. The same type IS accepted where its values only arrive \
             from Lua (the result of an import, an argument of an export, what the \
             host passes to a callback): a host table has no nil entry, so every \
             entry it has is read as a present value and nothing is lost in that \
             direction.".to_string(),
        Why::NilPayload =>
            "`Maybe a` crosses to Lua as nil for `Nothing` and as the bare payload for \
             `Just`, so an absent optional and a present one whose payload is nil \
             (`Just Nothing`, `Just ()`, `Just AnyNull`, a newtype over one of these, \
             or the threaded state of a fold, which may be any of them) are the same \
             Lua value and the host could not tell them apart. Flatten the type to one \
             level (`Maybe a` for `Maybe (Maybe a)`; `Any` already carries nil as \
             `AnyNull`; `Bool` for `Maybe ()`), supply a default instead of the inner \
             absence, or give the payload a form that is never nil: a `LuaDict` record \
             with an explicit tag or a `Maybe` field, or a list. The same type IS \
             accepted where its values only arrive from Lua (the result of an import, \
             an argument of an export, what the host passes to a callback): a host \
             nil is read as `Nothing` and any other value as `Just`, so nothing is \
             confused in that direction — the host simply can never send the inner \
             absence.".to_string(),
        Why::NoShape => match head {
            Some("ST") | Some("STArray") | Some("STRef") =>
                "an ST handle is region-scoped (it must not outlive its runST) and has \
                 no Lua representation.".to_string(),
            Some("IORef") =>
                "an IORef is a mutable cell holding a mata-ll value (possibly an \
                 unevaluated thunk) — it has no Lua representation and cannot cross \
                 the FFI boundary. Read the value with readIORef and pass that."
                    .to_string(),
            // A plain user/prelude `data` type (Either/Ordering/ExitValue or a
            // user ADT) reached here has real constructors but no designed FFI
            // shape — it would cross only as its internal `{tag, fields…}` table,
            // which the host cannot interpret. Say so and point at the fixes.
            Some(_) =>
                "this type has real constructors but no FFI representation: it would \
                 cross only as mata-ll's internal `{tag, ...}` tagged table, which has \
                 no meaning to a Lua host. To carry structured data, use a `LuaDict` \
                 record (a name-keyed table); for a dynamic scalar, use `Any`; or \
                 encode the value as a scalar or a list. A newtype over a marshallable \
                 type crosses transparently; a plain `data` type does not."
                    .to_string(),
            None =>
                "only scalars, (), lists, tuples, Maybe, HashMap, LuaDict records, \
                 newtypes over marshallable types, Any, and a top-level callback may \
                 cross the FFI boundary. Either crosses only as a LuaTry/LuaIOCatch \
                 result.".to_string(),
        },
    }
}

/// The type of what ONE host call hands back for an import of `ffi_kind`
/// whose resolved result (the arrows peeled) is `res` — see
/// `boundary::call_payload`, the one statement of it (codegen peels the
/// type of a use by the same function).
pub(super) fn ffi_call_payload(ffi_kind: FfiKind, res: &Ty) -> &Ty {
    boundary::call_payload(ffi_kind.call_form(), res)
}

impl FfiKind {
    pub(super) fn call_form(self) -> CallForm {
        match self {
            FfiKind::Pure | FfiKind::IO => CallForm::Plain,
            FfiKind::Try | FfiKind::Catch | FfiKind::IOCatch => CallForm::Guarded,
            FfiKind::Iterator => CallForm::Iterator,
        }
    }
}

pub(crate) use crate::boundary::callback_value_vars;

/// The boundary diagnostic for one position without a form: the message
/// naming the binder, the position (argument N / the result), the whole
/// position type and the offending sub-type, and the crossing direction —
/// and the `note:` explaining WHY the culprit cannot cross.
fn boundary_fault_text(kind: BoundaryKind, name: &str, position: &str, fault: &Fault) -> (String, String) {
    let position = match fault.sub {
        Sub::Whole => position.to_string(),
        Sub::CallbackArg => format!("{} (a callback argument)", position),
        Sub::CallbackResult => format!("{} (the callback result)", position),
    };
    // Rename internal/freshened type variables (e.g. `a890`, `_r7`) to
    // friendly letters, sharing one map so `whole` and `culprit` agree.
    let (whole, culprit) = {
        let pair = friendly_export_tys(&[&fault.whole, &fault.reject.culprit]);
        (pair[0].clone(), pair[1].clone())
    };
    let nested = if whole == culprit {
        String::new()
    } else {
        format!(" (inside '{}')", whole)
    };
    let dir = fault.reject.dir;
    // What is wrong with the culprit. A type that puts a nil-formed value
    // where a nil cannot stand is a container (the culprit) AND the type in
    // its slot: the message names both, since the slot's type is what the
    // program has to change.
    let slot = decompose_ty_app(&culprit).1.last().map(|t| t.to_string()).unwrap_or_default();
    let fault_phrase = match fault.reject.why {
        Why::NilMapValue => format!(
            "the map type '{}'{} has values of type '{}', whose Lua form can be nil, and a Lua \
             table cannot hold nil as a value: an entry with such a value would be lost.",
            culprit, nested, slot),
        Why::NilPayload => format!(
            "the type '{}'{} has a payload of type '{}', whose Lua form can be nil, and `Just` of \
             such a payload would reach Lua as nil, the value `Nothing` is.",
            culprit, nested, slot),
        _ => format!("the type '{}'{} has no FFI marshalling.", culprit, nested),
    };
    (
        format!(
            "{} '{}': {} has type '{}', which cannot {} — {}",
            kind.subject(), name, position, whole, kind.dir_phrase(dir), fault_phrase
        ),
        export_ffi_note(&culprit, dir, fault.reject.why),
    )
}

impl Checker {
    /// The named types as the boundary reads them (`boundary::BoundaryTypes`):
    /// each newtype with the type it wraps, each `LuaDict` record with the
    /// Lua key and the type of every field, each `LuaDict` string enum.
    pub(super) fn boundary_types(&self) -> boundary::BoundaryTypes {
        let mut defs: HashMap<String, TypeDef> = HashMap::new();
        let con_of = |name: &str| {
            self.type_cons.get(name)
                .and_then(|cs| cs.first())
                .and_then(|c| self.constructors.get(c))
        };
        for name in &self.newtype_types {
            if let Some(con) = con_of(name)
                && let Some(field) = con.field_types.first()
            {
                defs.insert(name.clone(), TypeDef::Newtype {
                    vars: con.type_vars.clone(),
                    field: field.clone(),
                });
            }
        }
        for name in &self.luadict_types {
            match self.luadict_record_keys.get(name) {
                Some(keys) => {
                    if let Some(con) = con_of(name) {
                        defs.insert(name.clone(), TypeDef::Record {
                            vars: con.type_vars.clone(),
                            fields: keys.iter().cloned().zip(con.field_types.iter().cloned()).collect(),
                        });
                    }
                }
                None => {
                    defs.insert(name.clone(), TypeDef::Enum);
                }
            }
        }
        boundary::BoundaryTypes { defs }
    }

    /// Reject exports whose declared type names something that has no
    /// boundary form. Runs on each export's FINAL resolved type — the type
    /// the code generator asks `boundary` about again — so what is accepted
    /// here is exactly what is converted there.
    pub(super) fn validate_export_types(&mut self, exports: &[String], functions: &[TFunction], constrained: &[String]) {
        let tys: HashMap<&str, &Ty> = functions.iter()
            .filter(|f| exports.contains(&f.name))
            .map(|f| (f.name.as_str(), &f.ty))
            .collect();
        let env = self.boundary.clone();
        let cx = Cx::closed(&env);
        // Deterministic diagnostics: follow the source export order.
        for name in exports {
            // Already rejected for a class constraint — its type variable would
            // be reported a second time here.
            if constrained.contains(name) { continue; }
            let Some(&ty) = tys.get(name.as_str()) else { continue };
            // An export's result may be an action the export performs: the
            // one outward position an action stands in, peeled here.
            let (arg_tys, payload, _) = boundary::export_positions(ty);
            for (i, a) in arg_tys.iter().enumerate() {
                if let Err(fault) = cx.export_arg(a) {
                    self.at_signature_of(name, |ck| {
                        ck.push_boundary_fault(BoundaryKind::Export, name, &format!("argument {}", i + 1), &fault)
                    });
                }
            }
            if let Err(mut fault) = cx.export_result(payload) {
                // The message names the result as declared, action and all.
                let mut t = ty;
                while let Ty::Forall(_, inner) = t { t = inner; }
                fault.whole = t.peel_arrows().1.clone();
                self.at_signature_of(name, |ck| {
                    ck.push_boundary_fault(BoundaryKind::Export, name, "the result", &fault)
                });
            }
        }
    }

    /// Validate the declaration of an FFI IMPORT — a `LuaPure`/`LuaIO`/
    /// `LuaTry`/`LuaCatch`/`LuaIOCatch`/`LuaIterator` signature mata-ll calls
    /// INTO Lua with. `res` is the resolved result (the arrows peeled). An
    /// iterator's result is validated as the list it is: the element's form
    /// is the list form's own child.
    pub(super) fn validate_ffi_import_types(&mut self, name: &str, ffi_kind: FfiKind, sig: &ImportSig, res: &Ty) {
        let env = self.boundary.clone();
        let cx = Cx::declaration(&env, sig);
        let none = Subst::empty();
        for (i, a) in sig.args.iter().enumerate() {
            if let Err(fault) = cx.import_arg(a, &none, sig.method && i == 0) {
                self.push_boundary_fault(BoundaryKind::FfiImport, name, &format!("argument {}", i + 1), &fault);
            }
        }
        let payload = match ffi_kind {
            FfiKind::Iterator => boundary::call_payload(CallForm::Plain, res),
            _ => &sig.payload,
        };
        if let Err(fault) = cx.import_result(payload, &none) {
            self.push_boundary_fault(BoundaryKind::FfiImport, name, "the result", &fault);
        }
    }

    fn push_boundary_fault(&mut self, kind: BoundaryKind, name: &str, position: &str, fault: &Fault) {
        let (msg, note) = boundary_fault_text(kind, name, position, fault);
        self.push_error_ctx(
            DiagnosticKind::Other(msg),
            format!("{} '{}'", kind.context(), name),
        );
        if let Some(diag) = self.errors.last_mut() {
            diag.notes.push(note);
        }
    }
}

/// Every USE of a polymorphic FFI import, validated at the types
/// monomorphization gave it.
///
/// An import that threads a state may mention another type variable in its
/// callbacks (`forEach :: Db -> (row -> acc -> acc) -> acc -> LuaPure
/// ":fold" acc`): `row` stands for the type each use picks, and the value
/// crosses by THAT type's form. The
/// declaration cannot know the type, so the declaration check accepts the
/// variable and this pass asks `boundary` again for every host call that
/// survived to code generation, with the import's declared positions
/// instantiated at the call's types. A use at a type without a form — a
/// function, a plain `data` type, an action — is the error the declaration
/// would have been, reported against the function the call was compiled
/// into. The code generator asks the same question a third time to render
/// the conversions, and can then rely on the answer.
pub fn check_boundary_uses(
    module: &TModule,
    fn_files: &HashMap<String, String>,
    spec_sites: &HashMap<String, (Option<crate::ast::Span>, Option<String>)>,
) -> Vec<Diagnostic> {
    type Fault = (String, String, String, Option<crate::ast::Span>);
    fn head_span(e: &TExpr) -> Option<crate::ast::Span> {
        e.span
    }
    fn walk(e: &TExpr, env: &boundary::BoundaryTypes, faults: &mut Vec<Fault>) {
        if let TExprKind::SpecCall { specialized, args, .. } = &e.kind {
            let host = match specialized {
                SpecKind::Host(h) | SpecKind::Io(h) => Some((h, CallForm::Plain)),
                SpecKind::Try(h) | SpecKind::Pcall(h) | SpecKind::IoPcall(h) => Some((h, CallForm::Guarded)),
                SpecKind::Iter(h) => Some((h, CallForm::Iterator)),
                _ => None,
            };
            if let Some((host, form)) = host {
                let sig = &host.sig;
                for (i, a) in args.iter().enumerate().take(sig.args.len()) {
                    if let Err(fault) = sig.arg_at_use(env, i, &a.ty) {
                        let (msg, note) = boundary_fault_text(
                            BoundaryKind::FfiImport, &sig.name, &format!("argument {}", i + 1), &fault);
                        faults.push((sig.name.clone(), msg, note, head_span(e)));
                    }
                }
                if let Err(fault) = sig.result_at_use(env, boundary::call_payload(form, &e.ty)) {
                    let (msg, note) = boundary_fault_text(
                        BoundaryKind::FfiImport, &sig.name, "the result", &fault);
                    faults.push((sig.name.clone(), msg, note, head_span(e)));
                }
            }
        }
        e.for_each_child(&mut |c| walk(c, env, faults));
    }
    let mut out: Vec<Diagnostic> = Vec::new();
    for f in module.functions.iter().chain(&module.instance_fns) {
        let mut faults = Vec::new();
        for clause in &f.clauses {
            for g in &clause.guards {
                walk(&g.condition, &module.boundary, &mut faults);
                walk(&g.body, &module.boundary, &mut faults);
            }
            if let Some(body) = &clause.body {
                walk(body, &module.boundary, &mut faults);
            }
            for w in &clause.where_binds {
                walk(&w.body, &module.boundary, &mut faults);
            }
        }
        // The host call sits in the import's own function, copied for
        // the types of a use: the use that asked for the copy is where
        // the fault is (`Monomorphizer::spec_sites`). Failing that, the
        // definition `f` was compiled from (a specialization's name
        // begins with its original's).
        let site = spec_sites.get(&f.name);
        let file = site.and_then(|(_, file)| file.clone())
            .or_else(|| fn_files.get(&f.name).cloned())
            .or_else(|| fn_files.get(crate::ast::minted_parts(&f.name).0).cloned());
        let head = site.and_then(|(at, _)| *at)
            .or_else(|| f.clauses.first().and_then(|c| c.span));
        for (import, msg, note, at) in faults {
            // One report per message: every specialization of one generic
            // caller would repeat it.
            if out.iter().any(|d| matches!(&d.kind, DiagnosticKind::Other(m) if *m == msg)) {
                continue;
            }
            let mut d = Diagnostic::in_context(
                DiagnosticKind::Other(msg),
                format!("a use of the FFI import '{}'", import),
            );
            // At the call (`TExpr::span` of its head), or at the head of
            // the definition the call is in.
            d.span = at.or(head);
            d.file = file.clone();
            d.notes.push(note);
            d.notes.push(format!(
                "the declaration of '{}' leaves this type to its uses: a type variable of an \
                 FFI import stands for the type each call picks, and the value crosses by \
                 that type's FFI form — so every call must pick a type that has one.",
                import));
            out.push(d);
        }
    }
    out
}

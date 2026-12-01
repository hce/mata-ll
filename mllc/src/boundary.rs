//! The FFI boundary form of a type: the ONE description of how a value of a
//! type crosses between mata-ll and the Lua host.
//!
//! Two parties need to know what a type is at the boundary. The typechecker
//! must refuse a signature that names a type with no form, and the code
//! generator must emit the conversion of every type it was handed. They used
//! to be two traversals of the type (a whitelist in the checker, a shape
//! classification with descriptor builders in codegen), and every place
//! where the two disagreed was a signature that compiled and then crossed
//! wrongly: a newtype the checker saw through and codegen did not, a
//! recursive record the checker accepted and codegen marshalled one level
//! deep, an action the checker let out and codegen handed over as a closure.
//!
//! Here the question has one answer. [`Cx::form`] maps a type and a
//! crossing direction to its [`Form`], or to the [`Reject`] that says which
//! part of the type has none and why. The checker calls it on every
//! position of a declaration and reports the `Reject`; codegen calls the same
//! function on the same positions and renders the `Form` as the runtime
//! descriptors (`codegen/ffi.rs`), without looking at a type again. A type
//! is accepted exactly when it has a form, and it is converted by exactly
//! that form.
//!
//! The rules the function states (SPEC, "Boundaries between standard Lua
//! and MATA-LL" and "`nil` at the FFI boundary"):
//!
//!   * a scalar is itself; `()` is `nil`; `LuaUserData` and a `LuaDict`
//!     string enum cross untouched;
//!   * a list is a Lua array, a tuple a positional table, a `LuaDict`
//!     record a keyed table, a `HashMap` a keyed table, `Maybe a` is `nil`
//!     or the form of `a`, `Any` is a bare scalar or `nil`;
//!   * a NEWTYPE is its field, at every depth and in both directions: the
//!     runtime value of a newtype is the wrapped value, so no other form
//!     could be right;
//!   * a RECURSIVE named type is a knot: its form refers back to itself
//!     ([`Kind::Knot`] / [`Kind::Back`]), so it is converted at every depth;
//!   * the threaded state of a fold-style import is opaque
//!     ([`Kind::State`]): the host holds it and hands it back, and nothing
//!     about the type it is instantiated at reaches the boundary;
//!   * a value whose host form is `nil` keeps its place as a list element
//!     in both directions, the array carrying its length in the field `n`
//!     (`packed`); in a tuple slot and a record field it is the absent slot
//!     or key, which the decoder — who knows the arity and the field names
//!     from the type — reads back as the same value;
//!   * a MAP VALUE and a `Maybe` PAYLOAD are the two positions that cannot
//!     hold a `nil`: a Lua table has no entry for a key assigned `nil`, and
//!     `Just` of a value that is `nil` for the host is `Nothing`'s `nil`. A
//!     type that puts a value whose host form can be `nil` there has NO
//!     FORM going OUT ([`Why::NilMapValue`], [`Why::NilPayload`]): the
//!     conversion would lose an entry or turn one value into another, and
//!     which values do so is not known before run time. Coming IN the same
//!     type has a form: the conversion is a function of the host value, a
//!     host table has no `nil` entry to lose, and a host `nil` is `Nothing`
//!     — the type merely has values (`Just Nothing`, a `Nothing` entry) the
//!     host can never send. So the question is asked per direction, and
//!     every value of an accepted type that crosses comes back as itself;
//!   * an action, a function anywhere but a direct argument, a type
//!     variable that is not the state, a plain `data` type and a handle
//!     without a Lua representation have no form.

use crate::types::{Subst, Ty, TyVar};
use std::collections::HashMap;

/// What the boundary needs to know of a named type. Built once by the
/// typechecker from the program's declarations and carried on the module,
/// so the checker and the code generator read the same table.
#[derive(Debug, Clone)]
pub enum TypeDef {
    /// `newtype N a… = C field`: the type is its field.
    Newtype { vars: Vec<TyVar>, field: Ty },
    /// A `LuaDict` record: the Lua key and the type of each field, in
    /// declaration order.
    Record { vars: Vec<TyVar>, fields: Vec<(String, Ty)> },
    /// A `LuaDict` type whose constructors are all nullary: each value is a
    /// Lua string at run time, inside mata-ll as at the host.
    Enum,
}

#[derive(Debug, Clone, Default)]
pub struct BoundaryTypes {
    pub defs: HashMap<String, TypeDef>,
}

/// The direction a value crosses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// Lua → mata-ll: decoded.
    In,
    /// mata-ll → Lua: marshalled.
    Out,
}

impl Dir {
    pub fn flip(self) -> Dir {
        match self {
            Dir::In => Dir::Out,
            Dir::Out => Dir::In,
        }
    }
}

/// A scalar that is the same value on both sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scalar {
    Int,
    Number,
    String,
    ByteString,
    Bool,
}

impl Scalar {
    pub fn of_name(n: &str) -> Option<Scalar> {
        Some(match n {
            "Int" => Scalar::Int,
            "Number" => Scalar::Number,
            "String" => Scalar::String,
            "ByteString" => Scalar::ByteString,
            "Bool" => Scalar::Bool,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Scalar::Int => "Int",
            Scalar::Number => "Number",
            Scalar::String => "String",
            Scalar::ByteString => "ByteString",
            Scalar::Bool => "Bool",
        }
    }

    /// The Lua type a host value of this scalar has.
    pub fn lua_type(self) -> &'static str {
        match self {
            Scalar::Int | Scalar::Number => "number",
            Scalar::String | Scalar::ByteString => "string",
            Scalar::Bool => "boolean",
        }
    }
}

/// The boundary form of one type in one position. `ty` is the type as the
/// position declares it (a newtype by its own name), which is what a decode
/// error names.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub ty: Ty,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Scalar(Scalar),
    /// `()`: `nil` on the host side.
    Unit,
    /// A value that crosses untouched: `LuaUserData`, a `LuaDict` enum.
    Raw,
    /// The threaded state of a fold-style import: untouched, and possibly
    /// any mata-ll value at all (so possibly one represented by `nil`).
    State,
    /// A Lua array. `packed`: the element's host form can be `nil`, so the
    /// array carries its length in `n` instead of relying on `#`.
    List { elem: Box<Form>, packed: bool },
    Tuple(Vec<Form>),
    /// `nil`, or the payload's form. Going out, the payload's host form is
    /// never `nil` (`Why::NilPayload`), so `nil` is `Nothing` and nothing
    /// else.
    Maybe { payload: Box<Form> },
    /// A keyed table. Going out, the value's host form is never `nil`
    /// (`Why::NilMapValue`), so every entry has its key in the table.
    Map { key: Scalar, value: Box<Form> },
    Record { name: String, fields: Vec<(String, Form)> },
    Any,
    /// A recursive named type (a record, or a newtype, that contains
    /// itself): `body` is its form, in which `Back` stands for this node.
    /// `self.ty` identifies it.
    Knot(Box<Form>),
    /// The enclosing `Knot` of the same `ty`.
    Back,
    /// A type variable of an import that each use instantiates: accepted
    /// at the declaration, and given its form — or refused — at every use
    /// (`check_uses`). Never reaches the code generator.
    Deferred,
}

/// Why a type has no form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A type variable (or skolem) that is not the threaded state.
    Polymorphic,
    /// An `IO`/`LuaIO` action.
    Action,
    /// A function that is not a direct argument.
    Function,
    /// A named type without a designed form: a plain `data` type, a handle.
    NoShape,
    /// A `HashMap` whose key is not a scalar.
    MapKey,
    /// A type whose expansion does not end (a newtype that is its own
    /// field, a type that grows at every level of its recursion).
    Endless,
    /// A host callback handed to an export whose result is not `LuaIO s a`.
    CallbackNotLuaIO,
    /// A type variable of an import that a use left undetermined.
    Undetermined,
    /// Going out: a `HashMap` (the culprit) whose value type can be `nil`
    /// for the host. A Lua table cannot hold `nil` as a value, so an entry
    /// with such a value would be missing from the host's table.
    NilMapValue,
    /// Going out: a `Maybe` (the culprit) whose payload type can be `nil`
    /// for the host. `Just` of such a payload would be `nil`, the host
    /// value `Nothing` is.
    NilPayload,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reject {
    /// The part of the type that has no form.
    pub culprit: Ty,
    /// The direction it was reached in.
    pub dir: Dir,
    pub why: Why,
}

/// Which part of a position a [`Reject`] was found in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    Whole,
    CallbackArg,
    CallbackResult,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub sub: Sub,
    /// The whole type of the position (the argument, the callback).
    pub whole: Ty,
    pub reject: Reject,
}

/// A callback: a function crossing as a direct argument. `args` cross
/// against the callback's own direction and `ret` with it.
#[derive(Debug, Clone, PartialEq)]
pub struct CallbackForm {
    pub args: Vec<Form>,
    pub ret: Form,
    /// The callback's result is an action that is run for its value.
    pub run_io: bool,
    /// The DECLARED result is a top-level n-tuple (for a host callback:
    /// the call's first n return values).
    pub ret_tuple: Option<usize>,
}

/// The form of one direct argument of an import or an export.
#[derive(Debug, Clone, PartialEq)]
pub enum ArgForm {
    Value(Form),
    /// An import argument declared `Maybe a`: an optional Lua parameter,
    /// `Nothing` leaving it out. The form is the whole `Maybe`'s (always a
    /// `Kind::Maybe`).
    Optional(Form),
    Callback(CallbackForm),
}

/// The declared signature of an FFI import, as its uses need it: carried on
/// every host call node (`tir::HostFn`), so the form of each position is
/// computed from the DECLARATION — which says where the state stands and
/// which argument is a callback or an optional parameter — instantiated at
/// the types of the use.
#[derive(Debug, Clone)]
pub struct ImportSig {
    /// The import's mata-ll name, for diagnostics.
    pub name: String,
    pub args: Vec<Ty>,
    /// What one host call hands back: the declared result with its form's
    /// wrappers peeled (`IO`, the `Either String _` of a guarded form, the
    /// list of an iterator).
    pub payload: Ty,
    /// The threaded state variable, when the import has one.
    pub state: Option<TyVar>,
    /// The other type variables a callback mentions: each use instantiates
    /// them.
    pub deferred: Vec<TyVar>,
    /// The host name is `:method`: argument 0 is the receiver.
    pub method: bool,
}

/// How deep a chain of distinct named-type instances may nest before the
/// type is taken to expand without end (`data T a = T { next :: Maybe (T
/// [a]) }` is a new instance at every level).
const MAX_NAMED_DEPTH: usize = 48;

/// Peel `App(App(Con(H), a), b)` into `(Some("H"), [a, b])`.
pub fn decompose(ty: &Ty) -> (Option<&str>, Vec<&Ty>) {
    let mut args: Vec<&Ty> = Vec::new();
    let mut head = ty;
    while let Ty::App(f, a) = head {
        args.push(a.as_ref());
        head = f.as_ref();
    }
    args.reverse();
    match head {
        Ty::Con(n) => (Some(n.as_str()), args),
        _ => (None, args),
    }
}

fn instantiate(vars: &[TyVar], args: &[&Ty], ty: &Ty) -> Ty {
    if vars.is_empty() {
        return ty.clone();
    }
    let mut map: HashMap<TyVar, Ty> = HashMap::new();
    for (v, a) in vars.iter().zip(args.iter()) {
        map.insert(v.clone(), (*a).clone());
    }
    ty.apply_subst(&Subst::from_map(map))
}

/// The type variables a callback carries through its argument and result
/// values, excluding the phantom `LuaIO s` scope variable.
pub fn callback_value_vars(cb_ty: &Ty) -> Vec<TyVar> {
    let (args, ret) = cb_ty.peel_arrows();
    let mut vars = Vec::new();
    for a in &args {
        for v in a.free_vars() {
            if !vars.contains(&v) {
                vars.push(v);
            }
        }
    }
    let produced = match ret {
        Ty::IO(inner) | Ty::LuaIO(_, inner) => inner.as_ref(),
        other => other,
    };
    for v in produced.free_vars() {
        if !vars.contains(&v) {
            vars.push(v);
        }
    }
    vars
}

/// The context `form` is computed in: the named types of the program and
/// the variables of the signature at hand.
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    pub env: &'a BoundaryTypes,
    pub state: Option<&'a TyVar>,
    pub deferred: &'a [TyVar],
}

impl<'a> Cx<'a> {
    /// A closed signature: an export, a constant.
    pub fn closed(env: &'a BoundaryTypes) -> Cx<'a> {
        Cx { env, state: None, deferred: &[] }
    }

    /// The declaration of `sig`: its deferred variables are accepted.
    pub fn declaration(env: &'a BoundaryTypes, sig: &'a ImportSig) -> Cx<'a> {
        Cx { env, state: sig.state.as_ref(), deferred: &sig.deferred }
    }

    /// One use of `sig`: every variable but the state must have been
    /// instantiated.
    pub fn at_use(env: &'a BoundaryTypes, sig: &'a ImportSig) -> Cx<'a> {
        Cx { env, state: sig.state.as_ref(), deferred: &[] }
    }

    /// The form of `ty` crossing in direction `dir`.
    pub fn form(&self, ty: &Ty, dir: Dir) -> Result<Form, Reject> {
        self.go(ty, dir, &mut Vec::new())
    }

    fn go(&self, ty: &Ty, dir: Dir, stack: &mut Vec<(Ty, bool)>) -> Result<Form, Reject> {
        let mk = |kind: Kind| Form { ty: ty.clone(), kind };
        let no = |why: Why| Reject { culprit: ty.clone(), dir, why };
        match ty {
            Ty::Forall(_, inner) => self.go(inner, dir, stack),
            Ty::Unit => Ok(mk(Kind::Unit)),
            Ty::Var(v) if self.state == Some(v) => Ok(mk(Kind::State)),
            Ty::Var(v) if self.deferred.contains(v) => Ok(mk(Kind::Deferred)),
            Ty::Var(_) | Ty::Skolem(..) | Ty::Promoted(_) => Err(no(Why::Polymorphic)),
            Ty::List(a) => {
                let elem = self.go(a, dir, stack)?;
                Ok(mk(Kind::List { elem: Box::new(elem), packed: self.nil_form(a) }))
            }
            Ty::Tuple(es) => {
                let mut fs = Vec::with_capacity(es.len());
                for e in es {
                    fs.push(self.go(e, dir, stack)?);
                }
                Ok(mk(Kind::Tuple(fs)))
            }
            // An action is not a value a host can hold: the one action that
            // crosses is the result of an export or of a callback, which the
            // position peels before asking here.
            Ty::IO(_) | Ty::LuaIO(..) => Err(no(Why::Action)),
            // A function is converted only as a direct argument, which the
            // position recognizes before asking here.
            Ty::Arrow(..) => Err(no(Why::Function)),
            Ty::App(..) | Ty::Con(_) => {
                let (head, args) = decompose(ty);
                let Some(name) = head else { return Err(no(Why::NoShape)) };
                if args.is_empty() {
                    if let Some(s) = Scalar::of_name(name) {
                        return Ok(mk(Kind::Scalar(s)));
                    }
                    if name == "LuaUserData" {
                        return Ok(mk(Kind::Raw));
                    }
                }
                match name {
                    "HashMap" if args.len() == 2 => {
                        // A key is a Lua table key: a scalar, or a newtype
                        // over one (which is that scalar).
                        let key = self.peel(args[0]);
                        let key = match &key {
                            Ty::Con(n) => Scalar::of_name(n),
                            _ => None,
                        };
                        let Some(key) = key else { return Err(no(Why::MapKey)) };
                        let value = self.go(args[1], dir, stack)?;
                        // The value's own faults first (the innermost
                        // position is the one to rewrite), then the slot.
                        if dir == Dir::Out && self.nil_form(args[1]) {
                            return Err(no(Why::NilMapValue));
                        }
                        Ok(mk(Kind::Map { key, value: Box::new(value) }))
                    }
                    "Maybe" if args.len() == 1 => {
                        let payload = self.go(args[0], dir, stack)?;
                        if dir == Dir::Out && self.nil_form(args[0]) {
                            return Err(no(Why::NilPayload));
                        }
                        Ok(mk(Kind::Maybe { payload: Box::new(payload) }))
                    }
                    "Any" => Ok(mk(Kind::Any)),
                    _ => match self.env.defs.get(name) {
                        None => Err(no(Why::NoShape)),
                        Some(TypeDef::Enum) => Ok(mk(Kind::Raw)),
                        Some(def) => {
                            // A named type met again inside itself is the
                            // knot of a recursive type.
                            if let Some(pos) = stack.iter().position(|(t, _)| t == ty) {
                                stack[pos].1 = true;
                                return Ok(mk(Kind::Back));
                            }
                            if stack.len() >= MAX_NAMED_DEPTH {
                                // Name the type the expansion started
                                // from, not the instance it gave up at.
                                return Err(Reject { culprit: stack[0].0.clone(), dir, why: Why::Endless });
                            }
                            stack.push((ty.clone(), false));
                            let body = match def {
                                TypeDef::Newtype { vars, field } => {
                                    self.go(&instantiate(vars, &args, field), dir, stack)
                                }
                                TypeDef::Record { vars, fields } => {
                                    let mut fs = Vec::with_capacity(fields.len());
                                    let mut failed = None;
                                    for (key, fty) in fields {
                                        match self.go(&instantiate(vars, &args, fty), dir, stack) {
                                            Ok(f) => fs.push((key.clone(), f)),
                                            Err(e) => {
                                                failed = Some(e);
                                                break;
                                            }
                                        }
                                    }
                                    match failed {
                                        Some(e) => Err(e),
                                        None => Ok(mk(Kind::Record {
                                            name: name.to_string(),
                                            fields: fs,
                                        })),
                                    }
                                }
                                TypeDef::Enum => unreachable!(),
                            };
                            let (_, recursive) = stack.pop().expect("pushed above");
                            let mut body = body?;
                            if recursive {
                                // `newtype A = A A` has no values and no
                                // form: its knot would be its own body.
                                if body.kind == Kind::Back {
                                    return Err(no(Why::Endless));
                                }
                                Ok(mk(Kind::Knot(Box::new(body))))
                            } else {
                                // A newtype's form is its field's, under
                                // the newtype's own name.
                                body.ty = ty.clone();
                                Ok(body)
                            }
                        }
                    },
                }
            }
        }
    }

    /// Whether a value of `ty` can be `nil` on the host side: `()`, a
    /// `Maybe`, an `Any`, the threaded state (which may be any of them), and
    /// a newtype over one of these. Every other type's host form is a
    /// string, a number, a boolean, a table or a host object. A variable
    /// that each use instantiates answers no here and is asked again, as
    /// the type it stands for, at every use.
    ///
    /// The answer decides the three container positions where a `nil`
    /// matters: a list element (the array then carries its length, `packed`)
    /// and, going out, a map value and a `Maybe` payload (no form:
    /// `Why::NilMapValue`, `Why::NilPayload`). A tuple slot and a record
    /// field need no answer: their decoder reads slot i of n and the key of
    /// a declared field, so an absent one is unambiguously the `nil` value
    /// of that position's type.
    pub fn nil_form(&self, ty: &Ty) -> bool {
        self.nil_form_at(ty, 0)
    }

    fn nil_form_at(&self, ty: &Ty, depth: usize) -> bool {
        match ty {
            Ty::Unit => true,
            Ty::Var(v) => self.state == Some(v),
            Ty::Forall(_, inner) => self.nil_form_at(inner, depth),
            Ty::App(..) | Ty::Con(_) => {
                let (head, args) = decompose(ty);
                match head {
                    Some("Maybe") if args.len() == 1 => true,
                    Some("Any") => true,
                    Some(name) => match self.env.defs.get(name) {
                        Some(TypeDef::Newtype { vars, field }) if depth < MAX_NAMED_DEPTH => {
                            self.nil_form_at(&instantiate(vars, &args, field), depth + 1)
                        }
                        _ => false,
                    },
                    None => false,
                }
            }
            _ => false,
        }
    }

    /// `ty` with the newtypes (and quantifiers) at its top taken off: the
    /// type whose shape decides what a direct argument IS — a callback, an
    /// optional parameter, a value.
    pub fn peel(&self, ty: &Ty) -> Ty {
        let mut cur = ty.clone();
        for _ in 0..MAX_NAMED_DEPTH {
            let next = match &cur {
                Ty::Forall(_, inner) => (**inner).clone(),
                Ty::App(..) | Ty::Con(_) => {
                    let (head, args) = decompose(&cur);
                    match head.and_then(|n| self.env.defs.get(n)) {
                        Some(TypeDef::Newtype { vars, field }) => instantiate(vars, &args, field),
                        _ => return cur,
                    }
                }
                _ => return cur,
            };
            cur = next;
        }
        cur
    }

    /// A callback: `shape` is the DECLARED function type (so the host's
    /// arity is the declaration's, whatever a use instantiates the result
    /// at), each piece instantiated by `s`.
    fn callback(&self, shape: &Ty, s: &Subst, args_dir: Dir, whole: &Ty) -> Result<CallbackForm, Fault> {
        let (cb_args, cb_ret) = shape.peel_arrows();
        let mut args = Vec::with_capacity(cb_args.len());
        for a in cb_args {
            let f = self
                .form(&a.apply_subst(s), args_dir)
                .map_err(|reject| Fault { sub: Sub::CallbackArg, whole: whole.clone(), reject })?;
            args.push(f);
        }
        let (run_io, produced) = match cb_ret {
            Ty::IO(a) | Ty::LuaIO(_, a) => (true, a.as_ref()),
            other => (false, other),
        };
        let ret = self
            .form(&produced.apply_subst(s), args_dir.flip())
            .map_err(|reject| Fault { sub: Sub::CallbackResult, whole: whole.clone(), reject })?;
        Ok(CallbackForm { args, ret, run_io, ret_tuple: tuple_arity(produced) })
    }

    /// The form of a direct argument of an import, declared `decl` and
    /// instantiated by `s` (empty at the declaration). `receiver`: the
    /// argument is the receiver of a `:method` call, which is never
    /// optional.
    pub fn import_arg(&self, decl: &Ty, s: &Subst, receiver: bool) -> Result<ArgForm, Fault> {
        let whole = decl.apply_subst(s);
        let fault = |reject: Reject| Fault { sub: Sub::Whole, whole: whole.clone(), reject };
        let shape = self.peel(decl);
        if matches!(shape, Ty::Arrow(..)) {
            return self.callback(&shape, s, Dir::In, &whole).map(ArgForm::Callback);
        }
        if !receiver
            && let (Some("Maybe"), args) = decompose(&shape)
            && args.len() == 1
        {
            // The form of the `Maybe` itself, from the peeled shape (the
            // declared type may be a newtype over it).
            return self.form(&shape.apply_subst(s), Dir::Out).map(ArgForm::Optional).map_err(fault);
        }
        self.form(&whole, Dir::Out).map(ArgForm::Value).map_err(fault)
    }

    /// The form of what one host call of an import hands back.
    pub fn import_result(&self, payload: &Ty, s: &Subst) -> Result<Form, Fault> {
        let whole = payload.apply_subst(s);
        self.form(&whole, Dir::In)
            .map_err(|reject| Fault { sub: Sub::Whole, whole: whole.clone(), reject })
    }

    /// The form of a direct argument of an export.
    pub fn export_arg(&self, ty: &Ty) -> Result<ArgForm, Fault> {
        let shape = self.peel(ty);
        if matches!(shape, Ty::Arrow(..)) {
            // A callback written as a function type has its result checked
            // where its syntax is at hand (`check_export_callbacks`); one
            // that is a newtype over a function is checked here.
            if !matches!(ty, Ty::Arrow(..)) && !matches!(shape.peel_arrows().1, Ty::LuaIO(..)) {
                return Err(Fault {
                    sub: Sub::CallbackResult,
                    whole: ty.clone(),
                    reject: Reject { culprit: shape.clone(), dir: Dir::In, why: Why::CallbackNotLuaIO },
                });
            }
            return self.callback(&shape, &Subst::empty(), Dir::Out, ty).map(ArgForm::Callback);
        }
        self.form(ty, Dir::In)
            .map(ArgForm::Value)
            .map_err(|reject| Fault { sub: Sub::Whole, whole: ty.clone(), reject })
    }

    /// The form of an export's result: `payload` is the result with the
    /// action it may be peeled (`export_payload`).
    pub fn export_result(&self, payload: &Ty) -> Result<Form, Fault> {
        self.form(payload, Dir::Out)
            .map_err(|reject| Fault { sub: Sub::Whole, whole: payload.clone(), reject })
    }
}

/// How many return values of one host call a declared result consumes when
/// it is a top-level tuple; `None` for a result that is one value. THE
/// result-count rule of the boundary, asked with the DECLARED type of what
/// the call hands back: a declared type variable that a use instantiates
/// at a tuple is one value.
pub fn tuple_arity(payload: &Ty) -> Option<usize> {
    match payload {
        Ty::Tuple(elems) => Some(elems.len()),
        _ => None,
    }
}

/// An export's type with its quantifiers peeled, as (arguments, result
/// payload, the result is an action the export performs).
pub fn export_positions(ty: &Ty) -> (Vec<&Ty>, &Ty, bool) {
    let mut t = ty;
    while let Ty::Forall(_, inner) = t {
        t = inner;
    }
    let (args, res) = t.peel_arrows();
    match res {
        Ty::IO(a) | Ty::LuaIO(_, a) => (args, a.as_ref(), true),
        other => (args, other, false),
    }
}

impl ImportSig {
    /// The signature of the import `name`, declared with the arguments
    /// `args` and handing back `payload` per call; `value_ret` is its
    /// result under its effect wrapper only (the type the state rule reads).
    ///
    /// The threaded state is the variable the import RETURNS, when a
    /// callback of the import mentions a variable at all (the fold
    /// pattern; `validate_ffi_callbacks` checks that the variable is
    /// threaded soundly). Every other variable a callback mentions is
    /// deferred to the uses.
    pub fn declare(name: &str, host_name: &str, env: &BoundaryTypes, args: &[Ty], value_ret: &Ty, payload: &Ty) -> ImportSig {
        let cx = Cx::closed(env);
        let mut cb_vars: Vec<TyVar> = Vec::new();
        for a in args {
            let shape = cx.peel(a);
            if matches!(shape, Ty::Arrow(..)) {
                for v in callback_value_vars(&shape) {
                    if !cb_vars.contains(&v) {
                        cb_vars.push(v);
                    }
                }
            }
        }
        let state = match value_ret {
            Ty::Var(v) if !cb_vars.is_empty() => Some(v.clone()),
            _ => None,
        };
        let deferred = cb_vars.into_iter().filter(|v| Some(v) != state.as_ref()).collect();
        ImportSig {
            name: name.to_string(),
            args: args.to_vec(),
            payload: payload.clone(),
            state,
            deferred,
            method: host_name.starts_with(':'),
        }
    }

    /// What a use instantiates the declared type `decl` at, given the type
    /// `actual` the use has in that position: the substitution of every
    /// variable of `decl` but the state. `Err` names a variable the use
    /// leaves undetermined (it is still a variable in `actual`).
    pub fn instantiation(&self, decl: &Ty, actual: &Ty) -> Result<Subst, Reject> {
        let mut map: HashMap<TyVar, Ty> = HashMap::new();
        bind(decl, actual, &mut map);
        if let Some(s) = &self.state {
            map.remove(s);
        }
        for (v, t) in &map {
            if !t.free_vars().is_empty() || contains_skolem(t) {
                return Err(Reject {
                    culprit: Ty::Var(v.clone()),
                    dir: Dir::Out,
                    why: Why::Undetermined,
                });
            }
        }
        Ok(Subst::from_map(map))
    }
}

fn contains_skolem(t: &Ty) -> bool {
    match t {
        Ty::Skolem(..) => true,
        Ty::Con(_) | Ty::Var(_) | Ty::Unit | Ty::Promoted(_) => false,
        Ty::Arrow(a, b, _) | Ty::App(a, b) => contains_skolem(a) || contains_skolem(b),
        Ty::List(a) | Ty::IO(a) | Ty::LuaIO(_, a) | Ty::Forall(_, a) => contains_skolem(a),
        Ty::Tuple(es) => es.iter().any(contains_skolem),
    }
}

/// Read off what each variable of `decl` stands for in `actual`, which is
/// `decl` under some substitution. Where the two do not line up nothing is
/// bound, and the variable is then reported as undetermined or refused by
/// `form`.
fn bind(decl: &Ty, actual: &Ty, out: &mut HashMap<TyVar, Ty>) {
    match (decl, actual) {
        (Ty::Var(v), t) => {
            out.entry(v.clone()).or_insert_with(|| t.clone());
        }
        (Ty::Arrow(a1, b1, _), Ty::Arrow(a2, b2, _)) | (Ty::App(a1, b1), Ty::App(a2, b2)) => {
            bind(a1, a2, out);
            bind(b1, b2, out);
        }
        (Ty::List(a), Ty::List(b)) | (Ty::IO(a), Ty::IO(b)) | (Ty::LuaIO(_, a), Ty::LuaIO(_, b)) => {
            bind(a, b, out)
        }
        (Ty::Forall(_, a), Ty::Forall(_, b)) => bind(a, b, out),
        (Ty::Forall(_, a), b) => bind(a, b, out),
        (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => {
            for (x, y) in xs.iter().zip(ys) {
                bind(x, y, out);
            }
        }
        _ => {}
    }
}

/// The conventions a host call's result is received under: what one call
/// hands back, read off the import's result type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallForm {
    /// `LuaPure` / `LuaIO`: the result itself, under its `IO`.
    Plain,
    /// `LuaTry` / `LuaCatch` / `LuaIOCatch`: the success payload — the `a`
    /// of `Either String a`, under its `IO`. The wrapper builds the
    /// `Left`/`Right` tags, so only `a` crosses. A result that is not the
    /// expected `Either` shape is returned whole, so validation still sees
    /// it.
    Guarded,
    /// `LuaIterator`: one step's element — the `a` of the result list.
    Iterator,
}

/// The type of what ONE host call hands back for a result type `res` (the
/// arrows peeled) received under `form`: the type the result's boundary
/// form is computed from, at the declaration and at every use alike.
pub fn call_payload(form: CallForm, res: &Ty) -> &Ty {
    let inner = match res {
        Ty::IO(a) | Ty::LuaIO(_, a) => a.as_ref(),
        other => other,
    };
    match form {
        CallForm::Plain => inner,
        CallForm::Guarded => {
            let (head, args) = decompose(inner);
            match head {
                Some("Either") if args.len() == 2 => args[1],
                _ => inner,
            }
        }
        CallForm::Iterator => match inner {
            Ty::List(elem) => elem.as_ref(),
            other => other,
        },
    }
}

impl ImportSig {
    /// The form of argument `i` at a use whose expression there has the
    /// type `actual`.
    pub fn arg_at_use(&self, env: &BoundaryTypes, i: usize, actual: &Ty) -> Result<ArgForm, Fault> {
        let decl = &self.args[i];
        let s = self.instantiation(decl, actual).map_err(|reject| Fault {
            sub: Sub::Whole,
            whole: actual.clone(),
            reject,
        })?;
        Cx::at_use(env, self).import_arg(decl, &s, self.method && i == 0)
    }

    /// The form of the result at a use where one call hands back a value
    /// of type `actual`.
    pub fn result_at_use(&self, env: &BoundaryTypes, actual: &Ty) -> Result<Form, Fault> {
        let s = self.instantiation(&self.payload, actual).map_err(|reject| Fault {
            sub: Sub::Whole,
            whole: actual.clone(),
            reject,
        })?;
        Cx::at_use(env, self).import_result(&self.payload, &s)
    }
}

//! FFI boundary marshalling: calls into host Lua and the conversion of
//! every value that crosses, rendered from its boundary form.
//!
//! WHAT crosses HOW is not decided here. `crate::boundary` maps a declared
//! type to its `Form` (or refuses it — the typechecker reports that); this
//! module asks it for the form of each position of each import use, export
//! and callback, and renders the form as the text of a runtime descriptor:
//! `marshal_desc` for a value going out (read by `__mll_arg_marshal`),
//! `decode_desc` for one coming in (read by `__mll_ffi_decode`). Neither
//! renderer looks at a type: the two directions descend into the same
//! structure because they are two printings of one `Form`.
//!
//! Every host value crossing IN as a result goes through ONE decision,
//! `CodeGen::ffi_result`: how many of a call's return values the declared
//! result consumes (a top-level tuple is Lua's multiple return values,
//! packed by arity; anything else is one value) and the decode descriptor of
//! that one value (`None` when the raw host value already is the mata-ll
//! representation, so no wrapper is emitted). Every call form asks there —
//! `LuaPure`, `LuaIO`, their `:method` forms, `LuaTry`, `LuaCatch`,
//! `LuaIOCatch`, a `LuaIterator` step, a constant read, a host callback
//! handed to an exported function — and renders the answer one of two ways:
//! inline, where the compiled code holds the host value itself
//! (`ffi_result_ast`), or as the `n, desc, root` arguments of the runtime
//! helper that makes the call (`ffi_result_args`, read by `__mll_ffi_ret`).
//! Descriptor text is carried as `lua::Expr::Raw` leaves (the descriptor
//! mini-language stays textual); the call shapes around it are built as AST.
//! The descriptor of a RECURSIVE type cannot be written inline — it
//! contains itself — so it is registered once in the module's descriptor
//! table (`__mll_fd`, emitted between the prelude and the body) and
//! referred to by index (`{k="ref",i=N}`), from outside and from within.
//! LuaCatch / LuaIOCatch calls go through `pcall` wrappers
//! (`pcall_call_ast`) that build the `Either` tags.

use crate::boundary::{ArgForm, CallForm, CallbackForm, Cx, Dir, Form, Kind, Scalar};
use crate::tir::*;
use crate::types::Ty;
use super::CodeGen;
use super::lua::{Expr, FuncBody, Item, Stmt};
use super::names::{lua_quoted_string};

/// A host function's name as an FFI declaration spells it.
pub(super) enum HostName<'a> {
    /// A bare or dotted path (`string.rep`): the function is read there.
    Path(&'a str),
    /// `:method`: a method of the call's first argument.
    Method(&'a str),
    /// `path:method` (`io.stdout:write`): a method of the object read at
    /// `path`.
    PathMethod { recv: &'a str, method: &'a str },
}

impl<'a> HostName<'a> {
    /// The one reading of a host name, for every call form: a spelling
    /// means the same call under all of them.
    pub(super) fn parse(name: &'a str) -> HostName<'a> {
        if let Some(method) = name.strip_prefix(':') {
            HostName::Method(method)
        } else if let Some(i) = name.rfind(':') {
            HostName::PathMethod { recv: &name[..i], method: &name[i + 1..] }
        } else {
            HostName::Path(name)
        }
    }
}

/// How a host result becomes one mata-ll value — the answer of
/// `CodeGen::ffi_result`, the one place the question is decided.
pub(super) struct FfiResult {
    /// `Some(n)`: the declared result is a top-level n-tuple, received as
    /// the call's first n return values packed into one tuple table.
    /// `None`: one value — a call's first, a read's only one.
    tuple: Option<usize>,
    /// The decode descriptor of that one value (the packed tuple
    /// included); `None` when the host's value already is the mata-ll
    /// representation.
    desc: Option<String>,
    /// The one value is a bare `Number` (`desc` is then its `num` leaf):
    /// where the compiled code holds the value itself the normalization is
    /// an inline multiply instead of a decoder call.
    number: bool,
    /// The location phrase a decode error names ("in the result of …").
    root: String,
}

impl FfiResult {
    /// The decision as Lua argument text for a runtime helper that makes
    /// the host call itself: `n` (`false` = one value), `desc` (`false` =
    /// no decoding), `root` — read by `__mll_ffi_ret`.
    pub(super) fn runtime_args(&self) -> [String; 3] {
        [
            self.tuple.map_or_else(|| "false".to_string(), |n| n.to_string()),
            self.desc.clone().unwrap_or_else(|| "false".to_string()),
            self.root_literal(),
        ]
    }

    /// `root` as a Lua string literal.
    fn root_literal(&self) -> String {
        format!("{:?}", self.root)
    }
}

/// A host value as the compiled code holds it, for the inline rendering
/// of a result: a CALL may return any number of values (so a single-value
/// result truncates it and a tuple result counts its values), a READ of a
/// host name has exactly one.
pub(super) enum HostValue {
    Call(Expr),
    Read(Expr),
}

impl HostValue {
    /// The value in a position that may take several values (an operand,
    /// a `return`): a call is truncated to its first value by the paren.
    fn single(self) -> Expr {
        match self {
            HostValue::Call(call) => Expr::paren(call),
            HostValue::Read(name) => name,
        }
    }

    /// The value as a non-final argument of a call, a position Lua itself
    /// truncates to one value.
    fn as_argument(self) -> Expr {
        match self {
            HostValue::Call(e) | HostValue::Read(e) => e,
        }
    }
}

impl CodeGen {
    /// THE result-shape decision of the FFI boundary: how the host's answer
    /// becomes the one mata-ll value its declared type names. Every form
    /// that receives a host result asks here and nowhere else, so a result
    /// type means the same thing under all of them.
    ///
    /// `payload` is the boundary form of what ONE host call (or read)
    /// hands back, its call form's wrappers already peeled
    /// (`boundary::call_payload`).
    /// `tuple` is the DECLARED result count (`HostFn::tuple`): `Some(n)`
    /// packs the call's first n return values into one tuple table — a
    /// top-level tuple is Lua's multiple return values — and `None` takes
    /// one value. `root` is the location phrase a decode error names.
    ///
    /// The value (the packed tuple, or the one value) is then decoded by
    /// its descriptor: a list becomes a cons list, a `Maybe` its tagged
    /// form, a record/tuple/map is rebuilt or validated, a `Number` is
    /// normalized to a double; a scalar or opaque value has no descriptor
    /// and passes as it is.
    pub(super) fn ffi_result(&self, payload: &Form, tuple: Option<usize>, root: String) -> FfiResult {
        FfiResult {
            tuple,
            desc: self.decode_desc(payload, None).map(|d| d.0),
            number: tuple.is_none() && payload.kind == Kind::Scalar(Scalar::Number),
            root,
        }
    }

    /// The boundary form of what one call of `host` hands back at this use,
    /// whose expression has the type `ty` (`boundary::call_payload` peels
    /// it by the call form). The use was validated before code generation
    /// (`check_boundary_uses`), so a missing form here is a compiler error.
    pub(super) fn import_result_form(&mut self, host: &HostFn, form: CallForm, ty: &Ty) -> Form {
        let env = self.boundary.clone();
        match host.sig.result_at_use(&env, crate::boundary::call_payload(form, ty)) {
            Ok(f) => f,
            Err(fault) => self.boundary_ice(&host.sig.name, &fault.whole),
        }
    }

    /// The boundary form of argument `i` of `host` at this use.
    pub(super) fn import_arg_form(&mut self, host: &HostFn, i: usize, actual: &Ty) -> ArgForm {
        let env = self.boundary.clone();
        match host.sig.arg_at_use(&env, i, actual) {
            Ok(f) => f,
            Err(fault) => ArgForm::Value(self.boundary_ice(&host.sig.name, &fault.whole)),
        }
    }

    /// The boundary form of a closed type crossing in `dir` (an export's
    /// position, a constant).
    pub(super) fn closed_form(&mut self, what: &str, ty: &Ty, dir: Dir) -> Form {
        let env = self.boundary.clone();
        match Cx::closed(&env).form(ty, dir) {
            Ok(f) => f,
            Err(_) => self.boundary_ice(what, ty),
        }
    }

    /// A position reached code generation without a boundary form: the
    /// typechecker's declaration check and the use check ask the same
    /// function and must have refused it. Recorded as an internal error
    /// (the compile fails); the placeholder form keeps emission going.
    pub(super) fn boundary_ice(&mut self, what: &str, ty: &Ty) -> Form {
        if self.internal_error.is_none() {
            self.internal_error = Some(format!(
                "internal compiler error: the FFI boundary of '{}' reached code generation with                  the type '{}', which has no boundary form — the typechecker's boundary check                  should have rejected it",
                what, ty
            ));
        }
        Form { ty: ty.clone(), kind: Kind::Raw }
    }

    /// A host result where the compiled code itself holds the host value,
    /// as `(statements to run first, the decoded value)`:
    ///
    ///   * a top-level tuple binds the call's first n return values to n
    ///     locals and packs them (a missing value is a nil slot the
    ///     decoder reports; extra values are dropped), then decodes the
    ///     tuple like any other;
    ///   * a bare `Number` is `(value) * 1.0` — one float multiply instead
    ///     of a decoder call per scalar result (`sqrt`). A Number is an
    ///     IEEE double on every host and a host returns numbers in
    ///     whatever subtype it has (`tonumber "5"` and `string.len` are
    ///     integers on Lua 5.3+); `* 1.0` keeps a -0.0's sign where
    ///     `+ 0.0` would not. A value Lua's arithmetic does not take
    ///     raises Lua's own error at the call;
    ///   * a value with a descriptor is `__mll_ffi_decode(desc, value,
    ///     root)`;
    ///   * every other value — a scalar, an opaque value — is the value
    ///     itself, with no call around it: scalar FFI (bit ops) is the hot
    ///     path, and a check would tax every call (inside structures
    ///     scalars ARE checked, see `decode_child`).
    ///
    /// A call that yields ONE value is truncated to it (`(call)`, or its
    /// position as a middle argument of the decoder), so extra return
    /// values cannot spread into whatever position the result lands in —
    /// which is also what makes compiled-function references provably
    /// single-return for the paren-normalization pass (opt.rs).
    pub(super) fn ffi_result_inline(res: &FfiResult, value: HostValue) -> (Vec<Stmt>, Expr) {
        let decode = |desc: &str, v: Expr| Expr::call_named(
            "__mll_ffi_decode",
            vec![Expr::raw(desc), v, Expr::lit(res.root_literal())],
        );
        match (res.tuple, value) {
            (Some(arity), HostValue::Call(call)) => {
                let vars: Vec<String> = (0..arity).map(|i| format!("_r{}", i)).collect();
                let tuple = Expr::Table(
                    vars.iter().map(|v| Item::Pos(Expr::name(v.clone()))).collect(),
                );
                let value = match &res.desc {
                    Some(desc) => decode(desc, tuple),
                    None => tuple,
                };
                (vec![Stmt::Local(vars, Some(call))], value)
            }
            (Some(_), HostValue::Read(_)) => unreachable!(
                "a constant read has one value; only a call's result is counted"),
            (None, value) => {
                let value = if res.number {
                    Expr::paren(Expr::binop("*", value.single(), Expr::lit("1.0")))
                } else if let Some(desc) = &res.desc {
                    decode(desc, value.as_argument())
                } else {
                    value.single()
                };
                (Vec::new(), value)
            }
        }
    }

    /// `ffi_result_inline` as one expression: the value itself, or — when
    /// statements must run first (the tuple's locals) — a function called
    /// on the spot.
    pub(super) fn ffi_result_ast(res: &FfiResult, value: HostValue) -> Expr {
        let (mut stmts, value) = Self::ffi_result_inline(res, value);
        if stmts.is_empty() {
            return value;
        }
        stmts.push(Stmt::Return(value));
        Expr::call(Expr::paren(Expr::Func(vec![], FuncBody::Inline(stmts))), vec![])
    }

    /// `ffi_result_inline` as an action closure: the function that makes
    /// the host call and returns its decoded result each time it is run.
    pub(super) fn ffi_result_action_ast(res: &FfiResult, value: HostValue) -> Expr {
        let (mut stmts, value) = Self::ffi_result_inline(res, value);
        stmts.push(Stmt::Return(value));
        Expr::Func(vec![], FuncBody::Inline(stmts))
    }

    /// A host result where a RUNTIME helper makes the call (the `pcall` of
    /// LuaCatch/LuaIOCatch, LuaTry's `(value, err)` test, an iterator
    /// step, a host callback): the decision as the helper's leading
    /// `n, desc, root` arguments, which it hands to `__mll_ffi_ret` with
    /// the call's results — the same pack-by-arity and the same decoder
    /// the inline rendering emits. `false` stands for "one value" and for
    /// "no descriptor". A bare `Number` has its `num` descriptor here: the
    /// helper is a call already, and the decoder's check names the
    /// declared type where the inline multiply raises Lua's own error.
    ///
    /// The count, an absent descriptor and the location phrase are literal
    /// tokens and are built as such; only a descriptor — a table
    /// constructor in the textual descriptor language — is a `Raw` leaf. A
    /// suspended call with no descriptor therefore stays free of `Raw`
    /// fragments, which the thunk lifter requires of a body it lifts.
    pub(super) fn ffi_result_args(res: &FfiResult) -> Vec<Expr> {
        let [n, desc, root] = res.runtime_args();
        let desc = match res.desc {
            Some(_) => Expr::raw(desc),
            None => Expr::lit(desc),
        };
        vec![Expr::lit(n), desc, Expr::lit(root)]
    }

    /// The host call itself: `host(args…)` (a `path:method` name is that
    /// call as Lua spells it), or `receiver:method(args…)` for a `:method`
    /// name (the receiver is the first argument, forced — there is no call
    /// without one).
    pub(super) fn ffi_call_ast(&mut self, host: &HostFn, args: &[TExpr]) -> Expr {
        match HostName::parse(&host.name) {
            HostName::Method(method) => {
                let recv = self.forced_prefix_ast(&args[0]);
                let margs = self.ffi_args_ast(host, 1, &args[1..]);
                Expr::method(recv, method, margs)
            }
            HostName::Path(_) | HostName::PathMethod { .. } => {
                Expr::call_named(host.name.as_str(), self.ffi_args_ast(host, 0, args))
            }
        }
    }

    /// The host function of a call the RUNTIME makes (`pcall`, an iterator
    /// factory): the function value and the arguments to call it with, and
    /// the receiver binding that must precede them when the name is a
    /// method (`__recv.m(__recv, …)` ≡ `__recv:m(…)`, with the receiver
    /// evaluated once). A method name is not a Lua expression, so the
    /// plain call's spelling is not available here; this is the same call.
    fn host_callee_ast(&mut self, host: &HostFn, args: &[TExpr]) -> (Option<Stmt>, Expr, Vec<Expr>) {
        match HostName::parse(&host.name) {
            HostName::Path(path) => (None, Expr::name(path), self.ffi_args_ast(host, 0, args)),
            HostName::Method(method) => {
                let recv = self.forced_ast(&args[0]);
                let mut cargs = vec![Expr::name("__recv")];
                cargs.extend(self.ffi_args_ast(host, 1, &args[1..]));
                (
                    Some(Stmt::Local(vec!["__recv".into()], Some(recv))),
                    Expr::name(format!("__recv.{}", method)),
                    cargs,
                )
            }
            HostName::PathMethod { recv, method } => {
                let mut cargs = vec![Expr::name("__recv")];
                cargs.extend(self.ffi_args_ast(host, 0, args));
                (
                    Some(Stmt::Local(vec!["__recv".into()], Some(Expr::name(recv)))),
                    Expr::name(format!("__recv.{}", method)),
                    cargs,
                )
            }
        }
    }

    /// `helper(lead…, fn, args…)` for a call the runtime makes, under the
    /// receiver binding a method name needs.
    pub(super) fn runtime_host_call_ast(
        &mut self,
        helper: &str,
        host: &HostFn,
        args: &[TExpr],
        lead_before_fn: Vec<Expr>,
        lead_after_fn: Vec<Expr>,
    ) -> Expr {
        let (bind, callee, cargs) = self.host_callee_ast(host, args);
        let mut hargs = lead_before_fn;
        hargs.push(callee);
        hargs.extend(lead_after_fn);
        hargs.extend(cargs);
        let call = Expr::call_named(helper, hargs);
        match bind {
            None => call,
            Some(bind) => Expr::call(
                Expr::paren(Expr::Func(vec![], FuncBody::Inline(vec![bind, Stmt::Return(call)]))),
                vec![],
            ),
        }
    }

    /// A LuaPure/LuaIO host call with its result decoded, as the inline
    /// decision over the call (`ffi_result`): what the pure form evaluates
    /// to and what the IO form performs.
    pub(super) fn ffi_host_call(&mut self, host: &HostFn, args: &[TExpr], ty: &Ty) -> (FfiResult, HostValue) {
        let form = self.import_result_form(host, CallForm::Plain, ty);
        let res = self.ffi_result(&form, host.tuple, Self::ffi_root_name(&host.name));
        let call = self.ffi_call_ast(host, args);
        (res, HostValue::Call(call))
    }

    /// Build an FFI call's argument list (the expressions between the parens,
    /// after any receiver the caller placed first): `args` are the call's
    /// arguments from index `base` of the import's signature on. Each
    /// crosses by the boundary form of its declared position
    /// (`import_arg_form`):
    ///   - a VALUE with structure a Lua host reads (a list must be rebuilt
    ///     into a plain array, a tuple's/record's lazy fields forced, a
    ///     nested `Maybe` unwrapped) goes through `__mll_arg_marshal` with
    ///     its descriptor; any other value is forced — the host must see a
    ///     value, never a thunk. An FFI call is strict in its arguments, so
    ///     this forces nothing the call does not already demand;
    ///   - a CALLBACK is wrapped for positional calls from the host (the
    ///     `OutgoingCallback` node, which renders its own form);
    ///   - an OPTIONAL parameter (declared `Maybe`; SPEC "Optional
    ///     parameters"): the maximal *trailing* run of optionals is bundled
    ///     into one `__mll_opt_tail(...)` call in final argument position —
    ///     its multiple-return expands there, unwrapping each `Just` and
    ///     dropping the trailing nils, so the callee sees `Nothing` as a
    ///     genuinely omitted argument (`math.random(3)`, never
    ///     `math.random(3, nil)`, which arg-count-sensitive hosts reject);
    ///     an optional *before* another passed argument cannot be
    ///     positionally omitted in Lua, so it goes through `__mll_opt`:
    ///     `Just x` unwraps to `x` and `Nothing` becomes an explicit nil —
    ///     Lua's own idiom for a skipped middle optional (luaL_opt* treats
    ///     nil as "use default").
    pub(super) fn ffi_args_ast(&mut self, host: &HostFn, base: usize, args: &[TExpr]) -> Vec<Expr> {
        let mut out = Vec::new();
        // Start of the maximal trailing run of declared-optional arguments.
        let mut tail_start = args.len();
        while tail_start > 0 && matches!(args[tail_start - 1].kind, TExprKind::FfiMaybeArg { .. }) {
            tail_start -= 1;
        }
        for (i, a) in args[..tail_start].iter().enumerate() {
            match &a.kind {
                TExprKind::FfiMaybeArg { value } => {
                    let v = self.ffi_optional_value_ast(host, base + i, value);
                    out.push(Expr::call_named("__mll_opt", vec![v]));
                }
                TExprKind::OutgoingCallback { .. } => out.push(self.forced_ast(a)),
                _ => {
                    let desc = match self.import_arg_form(host, base + i, &a.ty) {
                        ArgForm::Value(form) => self.marshal_desc(&form),
                        // The declaration says callback or optional, and the
                        // node the typechecker built for it is neither.
                        ArgForm::Optional(_) | ArgForm::Callback(_) => {
                            self.boundary_ice(&host.sig.name, &a.ty);
                            None
                        }
                    };
                    match desc {
                        Some(desc) => {
                            let v = self.expr_ast(a);
                            out.push(Expr::call_named("__mll_arg_marshal", vec![v, Expr::raw(desc)]));
                        }
                        // Skip the wrapper when expr_ast's own emission
                        // already yields WHNF.
                        None => out.push(self.forced_ast(a)),
                    }
                }
            }
        }
        if tail_start < args.len() {
            let mut tail_args = Vec::new();
            for (i, a) in args[tail_start..].iter().enumerate() {
                match &a.kind {
                    TExprKind::FfiMaybeArg { value } => {
                        tail_args.push(self.ffi_optional_value_ast(host, base + tail_start + i, value));
                    }
                    _ => unreachable!("non-optional argument in trailing optional run"),
                }
            }
            out.push(Expr::call_named("__mll_opt_tail", tail_args));
        }
        out
    }

    /// Build an optional FFI argument's underlying `Maybe` value. `__mll_opt` /
    /// `__mll_opt_tail` unwrap the `Just`/`Nothing` wrapper AFTER this to decide
    /// whether the argument is present, so here the wrapper is KEPT and only the
    /// payload's structure is marshalled (a list inside a `Just` must still
    /// become an array, a tuple's fields forced, etc.). This is the `just`
    /// descriptor, distinct from the structural `maybe` descriptor that unwraps
    /// (a `Maybe` nested in a record/list/tuple). When the payload has no
    /// structure to marshal (a scalar or opaque payload), emit it directly —
    /// `__mll_opt` forces it.
    fn ffi_optional_value_ast(&mut self, host: &HostFn, index: usize, value: &TExpr) -> Expr {
        let (payload, nil_payload, ty) = match self.import_arg_form(host, index, &value.ty) {
            ArgForm::Optional(Form { ty, kind: Kind::Maybe { payload, nil_payload } }) => {
                (*payload, nil_payload, ty)
            }
            _ => {
                let raw = self.boundary_ice(&host.sig.name, &value.ty);
                (raw, false, value.ty.clone())
            }
        };
        let pdesc = self.marshal_desc(&payload);
        if pdesc.is_none() && !nil_payload {
            return self.expr_ast(value);
        }
        // A payload that can be nil for the host: `Just` of such a value
        // would be the omitted argument `Nothing` is, so the marshaller
        // refuses it (`x` names the type in its error).
        let x = if nil_payload { format!(",x={:?}", self.shown_ty(&ty)) } else { String::new() };
        let v = self.expr_ast(value);
        Expr::call_named(
            "__mll_arg_marshal",
            vec![v, Expr::raw(format!(
                "{{k=\"just\",e={}{}}}", pdesc.unwrap_or_else(|| "false".into()), x))],
        )
    }

    /// An mata-ll function handed to the host as argument `index` of the
    /// import `sig`: `__mll_wrap_callback_out(f, n, arg descriptors, run_io,
    /// result descriptor)`. What the host passes for each argument crosses
    /// Lua→mata-ll by the decode descriptor of the callback's declared
    /// argument; the result crosses mata-ll→Lua by the marshal descriptor
    /// of its declared result (`true`: no structure, the value is forced).
    /// The threaded state has no descriptor on either edge, here as on the
    /// import's own argument and result: it crosses untouched.
    pub(super) fn outgoing_callback_ast(
        &mut self,
        callee: &TExpr,
        arity: usize,
        run_io: bool,
        sig: &std::rc::Rc<crate::boundary::ImportSig>,
        index: usize,
    ) -> Expr {
        let env = self.boundary.clone();
        let cb: CallbackForm = match sig.arg_at_use(&env, index, &callee.ty) {
            Ok(ArgForm::Callback(cb)) => cb,
            _ => {
                let raw = self.boundary_ice(&sig.name, &callee.ty);
                CallbackForm { args: Vec::new(), ret: raw, run_io, ret_tuple: None }
            }
        };
        let arg_descs: Vec<String> = (0..arity)
            .map(|i| {
                cb.args.get(i)
                    .and_then(|f| self.decode_desc(f, None))
                    .map(|d| d.0)
                    .unwrap_or_else(|| "false".into())
            })
            .collect();
        let ret_desc = self.marshal_desc(&cb.ret).unwrap_or_else(|| "true".to_string());
        // The wrapper calls the callback with the host's `arity`
        // arguments in one call. A declared result variable
        // instantiated at a function type (an accumulator of type
        // `Int -> Int`) gives the callback more parameters than
        // that, so it is adapted to the declared arity: the host's
        // call returns the function of the rest, as a compiled
        // partial application would.
        let callee_e = self.expr_ast(callee);
        let callee_e = if super::util::count_arrows(&callee.ty) > arity {
            Self::curry_adapter_ast(arity, callee_e)
        } else {
            callee_e
        };
        Expr::call_named(
            "__mll_wrap_callback_out",
            vec![
                callee_e,
                Expr::lit(arity.to_string()),
                Expr::raw(format!("{{{}}}", arg_descs.join(", "))),
                Expr::lit(run_io.to_string()),
                Expr::raw(ret_desc),
            ],
        )
    }

    /// The descriptor of `form` for a value crossing OUT (mata-ll → Lua),
    /// read at run time by `__mll_arg_marshal`; `None` when the value only
    /// needs forcing (a scalar, `()`, an opaque value, the threaded state —
    /// which therefore passes through untouched and is never mangled).
    ///
    /// A host reads:
    ///   - a **list** as a plain 1-based Lua array — a cons list (lazy spine,
    ///     metatable-tagged cells, head/tail at `[1]`/`[2]`) is walked and
    ///     rebuilt into an array with each element marshalled
    ///     (`{k="list",e=..}`); `h=true` when an element's host form can be
    ///     `nil`: the array then carries its length in `n`;
    ///   - a **tuple** as a positional array (`{k="tuple",n=N,es={..}}`);
    ///   - a **`LuaDict` record** as a name-keyed table (`{k="record",fs={..}}`);
    ///   - a **`HashMap`** as a keyed dict — each value marshalled by the value
    ///     type, keys kept (`{k="hashmap",v=..}`);
    ///   - a structural **`Maybe`** UNWRAPPED (`{k="maybe",e=..}`): `Just x` →
    ///     the bare marshalled `x`, `Nothing` → nil;
    ///   - an **`Any`** untagged (`{k="any"}`);
    ///   - a **recursive type** by reference to its registered descriptor
    ///     (`{k="ref",i=N}`).
    ///
    /// `__mll_arg_marshal` rebuilds each converted container into a FRESH Lua
    /// value rather than mutating the mata-ll value in place, so a value passed
    /// to a host and then reused in mata-ll code is not corrupted.
    pub(super) fn marshal_desc(&self, form: &Form) -> Option<String> {
        let child = |slf: &Self, f: &Form| slf.marshal_desc(f).unwrap_or_else(|| "false".into());
        match &form.kind {
            Kind::Scalar(_) | Kind::Unit | Kind::Raw | Kind::State | Kind::Deferred => None,
            Kind::List { elem, packed } => {
                let h = if *packed { ",h=true" } else { "" };
                Some(format!("{{k=\"list\",e={}{}}}", child(self, elem), h))
            }
            Kind::Tuple(elems) => {
                let es: Vec<String> = elems.iter().map(|e| child(self, e)).collect();
                Some(format!("{{k=\"tuple\",n={},es={{{}}}}}", elems.len(), es.join(",")))
            }
            // `x` (the type, for the error): the payload can be nil for
            // the host, and a `Just` of such a value is refused — it would
            // arrive as `Nothing`'s nil.
            Kind::Maybe { payload, nil_payload } => {
                let x = if *nil_payload { format!(",x={:?}", self.shown_ty(&form.ty)) } else { String::new() };
                Some(format!("{{k=\"maybe\",e={}{}}}", child(self, payload), x))
            }
            Kind::Record { fields, .. } => {
                let fs: Vec<String> = fields.iter().map(|(fname, f)| {
                    format!("{{n={},d={}}}", lua_quoted_string(fname.as_bytes()), child(self, f))
                }).collect();
                Some(format!("{{k=\"record\",fs={{{}}}}}", fs.join(",")))
            }
            // `x` (the type, for the error): a value can be nil for the
            // host, and an entry holding such a value is refused — a Lua
            // table has no place for it.
            Kind::Map { value, nil_value, .. } => {
                let x = if *nil_value { format!(",x={:?}", self.shown_ty(&form.ty)) } else { String::new() };
                Some(format!("{{k=\"hashmap\",v={}{}}}", child(self, value), x))
            }
            Kind::Any => Some("{k=\"any\"}".into()),
            Kind::Knot(body) => {
                let key = format!("m:{}", form.ty);
                let idx = match self.knot_index(&key) {
                    Some(idx) => idx,
                    None => {
                        let idx = self.knot_reserve(key);
                        let text = child(self, body);
                        self.knot_fill(idx, text);
                        idx
                    }
                };
                Some(format!("{{k=\"ref\",i={}}}", idx))
            }
            Kind::Back => {
                let idx = self.knot_index(&format!("m:{}", form.ty))
                    .expect("a Back form stands inside the Knot of its type");
                Some(format!("{{k=\"ref\",i={}}}", idx))
            }
        }
    }

    /// The index of the registered descriptor `key` in the module's
    /// descriptor table.
    fn knot_index(&self, key: &str) -> Option<usize> {
        self.ffi_knots.borrow().iter().position(|(k, _)| k == key).map(|i| i + 1)
    }

    /// Reserve the next index of the descriptor table for `key` BEFORE its
    /// descriptor is rendered: the rendering refers back to it.
    fn knot_reserve(&self, key: String) -> usize {
        let mut knots = self.ffi_knots.borrow_mut();
        knots.push((key, String::new()));
        knots.len()
    }

    fn knot_fill(&self, idx: usize, text: String) {
        self.ffi_knots.borrow_mut()[idx - 1].1 = text;
    }

    /// The module's descriptor table as Lua text: one assignment per
    /// registered descriptor of a recursive type, placed between the
    /// prelude and the body. A descriptor refers to another — or to itself —
    /// by index only (`{k="ref",i=N}`), resolved when a value is converted,
    /// so the assignments need no order.
    pub(super) fn ffi_desc_defs(&self) -> String {
        let mut out = String::new();
        for (i, (_, text)) in self.ffi_knots.borrow().iter().enumerate() {
            out.push_str(&format!("__mll_fd[{}] = {}\n", i + 1, text));
        }
        out
    }

    /// The location phrase an FFI decode error appends — "in the result of …"
    /// with the host function's own name, or a readable phrase for a
    /// `:method` call. A full phrase, because the decoder is also used for
    /// values crossing in the other direction (exported-function arguments),
    /// where "the result of" would be wrong.
    pub(super) fn ffi_root_name(lua_func: &str) -> String {
        match lua_func.strip_prefix(':') {
            Some(method) => format!("in the result of the :{} method call", method),
            None => format!("in the result of {}", lua_func),
        }
    }

    /// `ty` as an FFI decode error names it at runtime: with every type
    /// under the name its own module declares it by, not the canonical
    /// one import resolution gave it.
    fn shown_ty(&self, ty: &Ty) -> String {
        crate::types::spell_names(&ty.to_string(), &self.source_names)
    }

    /// The decode descriptor of a *nested* position (a record field,
    /// list/tuple element, hashmap value, Maybe payload): the descriptor
    /// text (or `"false"` for a value that passes through) plus whether
    /// decoding this position *converts* the value (rebuilds it) rather than
    /// merely checking it. A scalar leaf, which has no descriptor at the top
    /// of a result, gets a `chk` descriptor here, so a host value of the
    /// wrong Lua type — or a missing (nil) one — is reported with the
    /// declared type and its position (`w`). Bare scalar FFI *results*
    /// deliberately get no such check (see `decode_desc`): they would wrap
    /// every hot scalar FFI call.
    fn decode_child(&self, form: &Form, w: &str) -> (String, bool) {
        if let Some((d, converts)) = self.decode_desc(form, Some(w)) {
            (d, converts)
        } else if let Kind::Scalar(s) = &form.kind {
            (
                format!("{{k=\"chk\",t={:?},lt=\"{}\",w={:?}}}", self.shown_ty(&form.ty), s.lua_type(), w),
                false,
            )
        } else {
            ("false".into(), false)
        }
    }

    /// The descriptor of `form` for a value crossing IN (Lua → mata-ll),
    /// read at run time by `__mll_ffi_decode`, as `(descriptor, converts)`;
    /// `None` when the host's value already is the mata-ll representation.
    /// `converts` says the decoded value is a *rebuilt* structure (cons
    /// list, tagged Maybe, fresh table) rather than the host's own table.
    /// Records/tuples whose fields only need *checking* carry `rb=false` and
    /// are returned as the host's table itself after validation — rebuilding
    /// would strip metatables and undeclared fields the host may rely on
    /// when the value is later passed back out. `w` is a static "where"
    /// phrase (e.g. `field 'ip' of record Cert`) baked into the descriptor
    /// for error messages; None at the top level.
    pub(super) fn decode_desc(&self, form: &Form, w: Option<&str>) -> Option<(String, bool)> {
        let wlua = match w {
            Some(s) => format!(",w={:?}", s),
            None => String::new(),
        };
        let t = self.shown_ty(&form.ty);
        match &form.kind {
            // A `Number` leaf: checked like a `chk` scalar AND normalized to
            // the float subtype by the runtime (`num`), since a Number is an
            // IEEE double on every host and the host may hand over Lua's
            // integer subtype. Not a conversion of the container (`converts`
            // false): a validation-only record or tuple keeps the host's
            // table and the runtime writes the normalized field back into it.
            Kind::Scalar(Scalar::Number) => Some((format!("{{k=\"num\",t={:?}{}}}", t, wlua), false)),
            // Any other scalar, `()`, an opaque value, the threaded state:
            // the raw host value already is the mata-ll representation. Bare
            // scalar results are deliberately NOT wrapped in a `chk` — scalar
            // FFI (e.g. bit ops) is the hot path, and the check would tax
            // every call; inside structures scalars ARE checked
            // (`decode_child`).
            Kind::Scalar(_) | Kind::Unit | Kind::Raw | Kind::State | Kind::Deferred => None,
            // A list always needs converting: the host hands us a Lua array
            // (1-based, possibly empty) which must become a cons list. An
            // empty array MUST decode to the empty list (nil), never a bogus
            // element. `h=true` marks an element type whose host form can be
            // nil: such an array carries its length in `n` (or, from a host
            // that does not write one, ends at its largest index); every
            // other array is a sequence, and a hole in it is an error.
            Kind::List { elem, packed } => {
                let (e, _) = self.decode_child(elem, &format!("an element of the list declared {}", t));
                let holes = if *packed { ",h=true" } else { "" };
                Some((format!("{{k=\"list\",t={:?},e={}{}{}}}", t, e, holes, wlua), true))
            }
            // Tuples share mata-ll's positional-array layout with Lua, so only
            // rebuild when some element itself needs conversion; when elements
            // only need scalar checks the descriptor is validation-only
            // (rb=false) and the host array passes through unchanged.
            Kind::Tuple(elems) => {
                let mut converts = false;
                let mut any = false;
                let mut es = Vec::new();
                for (i, e) in elems.iter().enumerate() {
                    let (d, c) = self.decode_child(e, &format!("element {} of the tuple declared {}", i + 1, t));
                    converts |= c;
                    any |= d != "false";
                    es.push(d);
                }
                if !any {
                    return None;
                }
                Some((
                    format!("{{k=\"tuple\",t={:?},es={{{}}},rb={}{}}}", t, es.join(","), converts, wlua),
                    converts,
                ))
            }
            // Maybe: a host value crossing in must be wrapped as `Just`
            // (nil stays Nothing). Always emit the descriptor so the
            // wrapping happens; `e` decodes/checks the payload (false =
            // pass the payload through).
            Kind::Maybe { payload, .. } => {
                let (e, _) = self.decode_child(payload, &format!("the payload of the declared {}", t));
                Some((format!("{{k=\"maybe\",t={:?},e={}{}}}", t, e, wlua), true))
            }
            Kind::Record { name, fields } => {
                let mut converts = false;
                let mut any = false;
                let mut fs = Vec::new();
                for (fname, f) in fields {
                    let (d, c) = self.decode_child(
                        f,
                        &format!(
                            "field '{}' of record {}",
                            fname,
                            self.source_names.get(name).unwrap_or(name),
                        ),
                    );
                    converts |= c;
                    any |= d != "false";
                    fs.push(format!("{{n={},d={}}}", lua_quoted_string(fname.as_bytes()), d));
                }
                // If every field passes through there is nothing to convert
                // OR check — leave the host table untouched.
                if !any {
                    return None;
                }
                Some((
                    format!("{{k=\"record\",t={:?},fs={{{}}},rb={}{}}}", t, fs.join(","), converts, wlua),
                    converts,
                ))
            }
            // HashMap always decodes: it validates each key's Lua type
            // against the declared key type (catching a host array where
            // a String-keyed map was declared) and decodes each value.
            Kind::Map { key, value, .. } => {
                let (v, _) = self.decode_child(value, &format!("a value of the map declared {}", t));
                Some((
                    format!("{{k=\"hashmap\",t={:?},kt={:?},v={}{}}}", t, key.name(), v, wlua),
                    true,
                ))
            }
            // Any: a host scalar crossing in is TAGGED into the dynamic
            // ADT. Always emit the descriptor so the tagging happens; a
            // value that is neither a scalar nor nil fails at runtime,
            // localized by `w`, since `Any` models only scalar Lua values.
            Kind::Any => Some((format!("{{k=\"any\",t={:?}{}}}", t, wlua), true)),
            // A recursive type: its descriptor is registered once and every
            // occurrence — this one and the ones inside itself — refers to
            // it. The reference is also where the decoder tracks the host
            // tables it is inside of, so a host table that contains itself
            // is an error instead of an endless descent.
            Kind::Knot(body) => {
                let key = format!("d:{}", form.ty);
                let idx = match self.knot_index(&key) {
                    Some(idx) => idx,
                    None => {
                        let idx = self.knot_reserve(key);
                        let text = self.decode_desc(body, None).map(|d| d.0).unwrap_or_else(|| "false".into());
                        self.knot_fill(idx, text);
                        idx
                    }
                };
                Some((format!("{{k=\"ref\",i={},t={:?}{}}}", idx, t, wlua), true))
            }
            Kind::Back => {
                let idx = self.knot_index(&format!("d:{}", form.ty))
                    .expect("a Back form stands inside the Knot of its type");
                Some((format!("{{k=\"ref\",i={},t={:?}{}}}", idx, t, wlua), true))
            }
        }
    }

    /// Build `__mll_pcall(n, desc, root, fn, forced-args...)` for LuaCatch/
    /// LuaIOCatch — `n, desc, root` are the result decision for the success
    /// payload (`ffi_result_args`; `root` is the human-readable name of the
    /// host function, so a decode error on the *successful* result can say
    /// whose result it was). The forced arguments are evaluated *outside*
    /// the protected call, so only errors raised by the Lua function itself
    /// become `Left` — not errors from forcing our own thunks. The host
    /// name is read as every form reads it (`HostName`): a method's
    /// receiver is bound once and the method function called with it.
    pub(super) fn pcall_call_ast(&mut self, host: &HostFn, ty: &Ty, args: &[TExpr]) -> Expr {
        let form = self.import_result_form(host, CallForm::Guarded, ty);
        let res = self.ffi_result(&form, host.tuple, Self::ffi_root_name(&host.name));
        let lead = Self::ffi_result_args(&res);
        self.runtime_host_call_ast("__mll_pcall", host, args, lead, Vec::new())
    }
}

//! Kind inference and kind checking.
//!
//! Kinds classify types the way types classify values: a complete type
//! (`Int`, `Maybe String`) has kind `Type`, a type constructor that still
//! needs arguments has an arrow kind (`Maybe : Type -> Type`,
//! `Either : Type -> Type -> Type`), and a constructor can take a
//! higher-kinded argument (`data Wrap f = Wrap (f Int)` gives
//! `Wrap : (Type -> Type) -> Type`). mata-ll has no surface syntax for kinds
//! at all — every kind is inferred from use, and unconstrained kinds default
//! to `Type`, exactly GHC's Haskell-2010 kind defaulting.
//!
//! The machinery is a small unifier over `Kind` (which carries `Kind::Var`
//! for exactly this purpose), used in two modes:
//!
//! * INFERENCE (silent): `infer_declared_kinds` runs before pass 1 of
//!   `check_module` and computes the kind of every data type, newtype, type
//!   alias and type family in the merged module, solving all their
//!   constraints against one shared substitution (mutual recursion, and a
//!   parameter whose kind only another declaration's use determines) and
//!   walking them in dependency order (`dependency_groups`), so that where
//!   two declarations disagree the one that is used keeps its kind and the
//!   one that uses it is reported.
//!   `infer_class_kinds` (pass 1b) does the same for class declarations,
//!   superclasses first: a class variable's kind comes from how the
//!   variable is used in the method signatures (in
//!   `class Foldable t where foldr :: (a -> b -> b) -> b -> t a -> b`, the
//!   use `t a` at a complete-type position forces `t : Type -> Type` — no
//!   annotation needed) and from superclass agreement.
//!   Failures are NOT reported here; the checking walk below re-finds them
//!   with the final kinds and better context.
//!
//! * CHECKING (reporting): pass 2b and pass 3 of `check_module` walk every
//!   type the user wrote — data fields, newtype bodies, alias bodies, class
//!   method signatures, instance heads and contexts, type-family equations,
//!   function/export signatures, and expression ascriptions — and report a
//!   diagnostic wherever a type is used at a kind it does not have.
//!
//! An instance head must have the kind the class variable was inferred at:
//! `instance Foldable []` is well-formed because `[] : Type -> Type` matches
//! Foldable's `t : Type -> Type`, while `instance Foldable Int` and
//! `instance Show Maybe` are kind errors. Class kinds live in
//! `Checker::class_kinds` (builtin classes are seeded in `init_kinds`; user
//! classes are inferred by `infer_class_kinds`), parallel to the constructor
//! kind table `Checker::kinds`.
//!
//! PROMOTED KINDS (DataKinds): a parameterless, non-GADT data type promotes to
//! a real kind named after it — `data Nat = Z | S Nat` gives the kind `Nat`
//! (`Kind::Promoted("Nat")`), with `'Z :: Nat` and `'S :: Nat -> Nat`. Those
//! promoted constructor kinds are registered (`register_data_type` /
//! `promoted_constructor_kind`) BEFORE `infer_declared_kinds` runs, so an index
//! variable's kind is inferred from a promoted constructor in a GADT return
//! type: `n : Nat` from `VNil :: Vec 'Z a`. An index at the wrong promoted kind
//! (`Vec 'True`, `'True :: Bool`) is then a `Nat`-vs-`Bool` kind error, and a
//! natural-number type family is checked at `Nat -> … -> Nat`. Parameterised
//! and GADT data types keep the older `Type -> … -> Type` approximation for
//! their promoted constructors (promoting them precisely would need kind
//! polymorphism); and a non-GADT phantom parameter still defaults to `Type`
//! (no kind-signature syntax to say otherwise — pin the index with a GADT).

use super::*;

/// Kind-inference state for one declaration walk: the kinds assigned to the
/// declaration's type VARIABLES, and the kind-unification substitution the
/// walk accumulates. `report` selects between the two modes described in the
/// module header — a silent inference prepass, or a checking walk that pushes
/// diagnostics.
pub(super) struct KindCtx {
    /// Kind of each type variable in the scope currently being walked
    /// (a data declaration's parameters, one method signature's variables).
    /// A variable not yet seen gets a fresh kind variable on first use, so
    /// its kind is determined by how the signature uses it.
    vars: HashMap<String, Kind>,
    /// Kind-unification substitution: kind-variable id → kind.
    subst: HashMap<u32, Kind>,
    /// Next fresh kind-variable id.
    next: u32,
    /// When false, unification failures are silently ignored (inference-only
    /// prepass); when true, the walk pushes diagnostics for them.
    report: bool,
}

impl KindCtx {
    pub(super) fn new(report: bool) -> Self {
        KindCtx { vars: HashMap::new(), subst: HashMap::new(), next: 0, report }
    }

    fn fresh(&mut self) -> Kind {
        let id = self.next;
        self.next += 1;
        Kind::Var(id)
    }

    /// Start walking a new variable scope (one constructor's fields, one
    /// method signature), seeded with the variables whose kinds are already
    /// fixed (a data type's parameters, the class variable). The
    /// substitution is deliberately kept — kinds solved so far stay solved.
    fn begin_scope(&mut self, seed: HashMap<String, Kind>) {
        self.vars = seed;
    }

    /// The kind of type variable `name` in the current scope, assigning a
    /// fresh kind variable on first use.
    fn var_kind(&mut self, name: &str) -> Kind {
        if let Some(k) = self.vars.get(name) {
            return k.clone();
        }
        let k = self.fresh();
        self.vars.insert(name.to_string(), k.clone());
        k
    }

    /// Resolve a kind through the substitution, recursively.
    fn zonk(&self, k: &Kind) -> Kind {
        match k {
            Kind::Var(id) => match self.subst.get(id) {
                Some(bound) => self.zonk(bound),
                None => k.clone(),
            },
            Kind::Arrow(a, b) => Kind::arrow(self.zonk(a), self.zonk(b)),
            Kind::Type | Kind::Symbol | Kind::Promoted(_) => k.clone(),
        }
    }

    /// Does kind variable `id` occur in `k` (already zonked)? Guards against
    /// building the infinite kind `k = k -> …` from a type applied to itself.
    fn occurs(id: u32, k: &Kind) -> bool {
        match k {
            Kind::Var(other) => *other == id,
            Kind::Arrow(a, b) => Self::occurs(id, a) || Self::occurs(id, b),
            Kind::Type | Kind::Symbol | Kind::Promoted(_) => false,
        }
    }

    /// Unify two kinds, extending the substitution. Errors carry no payload:
    /// the caller re-zonks both sides for the diagnostic it builds.
    fn unify(&mut self, a: &Kind, b: &Kind) -> Result<(), ()> {
        let a = self.zonk(a);
        let b = self.zonk(b);
        match (a, b) {
            (Kind::Type, Kind::Type) | (Kind::Symbol, Kind::Symbol) => Ok(()),
            // Two promoted kinds unify only when they name the same data type:
            // `Nat` and `Bool` are distinct kinds (this is what rejects a
            // `Bool`-tagged index where a `Nat` one is required).
            (Kind::Promoted(x), Kind::Promoted(y)) if x == y => Ok(()),
            (Kind::Var(i), k) | (k, Kind::Var(i)) => {
                if k == Kind::Var(i) {
                    Ok(())
                } else if Self::occurs(i, &k) {
                    Err(())
                } else {
                    self.subst.insert(i, k);
                    Ok(())
                }
            }
            (Kind::Arrow(a1, b1), Kind::Arrow(a2, b2)) => {
                self.unify(&a1, &a2)?;
                self.unify(&b1, &b2)
            }
            _ => Err(()),
        }
    }

    /// Zonk `k`, then default every kind variable still free to `Type` —
    /// Haskell-2010 kind defaulting. This is the only way a kind leaves a
    /// `KindCtx`: registered kinds and diagnostics never contain `Var`.
    fn default(&self, k: &Kind) -> Kind {
        match self.zonk(k) {
            Kind::Var(_) => Kind::Type,
            Kind::Arrow(a, b) => Kind::arrow(self.default(&a), self.default(&b)),
            // Type, Symbol, Promoted are already ground.
            other => other,
        }
    }
}

/// The note of a kind error at a parameter whose kind was defaulted
/// (`Checker::defaulted_kind_params`): why it is `Type`, and that this is
/// where mata-ll and GHC part.
fn defaulted_kind_note(what: &str) -> String {
    format!(
        "no declaration of the program uses {} at a particular kind, so its kind is Type, \
         and a use outside the declarations (a signature, an instance head, an ascription) \
         does not change it. GHC accepts this program: with PolyKinds, which GHC2021 turns \
         on, it makes such a parameter kind-polymorphic, and mata-ll has no kind \
         polymorphism. Use the parameter at the kind you mean in a declaration — a field, a \
         method signature, a GADT constructor's result type, a type synonym — and every use \
         has that one kind.",
        what
    )
}

/// Peel parentheses (and position markers) off a type, for shape tests on
/// what the user wrote.
fn strip_paren(ty: &Type) -> &Type {
    ty.bare()
}

/// Render an AST type for a kind diagnostic, as the user wrote it (no alias
/// or type-family expansion — the message should show the offending source
/// text, not what it would have elaborated to).
pub(super) fn show_ast_type(ty: &Type) -> String {
    // An application or arrow nested in argument position needs parentheses.
    fn atom(t: &Type) -> String {
        // (Under the parentheses the source wrote: they are written again
        // exactly when the type inside needs them.)
        match t.bare() {
            Type::App(..) | Type::Arrow(..) | Type::Constrained { .. }
            | Type::Forall { .. } | Type::ScopedLuaIO { .. } | Type::IO(_) =>
                format!("({})", show_ast_type(t)),
            _ => show_ast_type(t),
        }
    }
    match ty {
        Type::Con(name) => name.clone(),
        Type::Var(name) => name.clone(),
        Type::App(f, a) => format!("{} {}", show_ast_type(f), atom(a)),
        Type::Arrow(a, b, m) => {
            let arrow = match m {
                MultAnn::Many => "->".to_string(),
                MultAnn::One => "%1 ->".to_string(),
                MultAnn::Var(v) => format!("%{v} ->"),
            };
            let side = |t: &Type, left: bool| match t.bare() {
                Type::Arrow(..) if left => format!("({})", show_ast_type(t)),
                Type::Forall { .. } | Type::Constrained { .. } => format!("({})", show_ast_type(t)),
                _ => show_ast_type(t),
            };
            format!("{} {} {}", side(a, true), arrow, side(b, false))
        }
        Type::List(a) => format!("[{}]", show_ast_type(a)),
        Type::IO(a) => format!("IO {}", atom(a)),
        Type::ScopedLuaIO { scope_var, inner } =>
            format!("LuaIO {} {}", scope_var, atom(inner)),
        Type::Forall { var, inner } => format!("forall {}. {}", var, show_ast_type(inner)),
        Type::Unit => "()".to_string(),
        Type::Paren(inner) | Type::Spanned(_, inner) => show_ast_type(inner),
        Type::Tuple(elems) => format!(
            "({})",
            elems.iter().map(show_ast_type).collect::<Vec<_>>().join(", ")
        ),
        Type::Constrained { ty, .. } => show_ast_type(ty),
        Type::Promoted(name) => format!("'{}", name),
        Type::OpChain { .. } => unreachable!("{}", crate::fixity::UNGROUPED),
        Type::LuaPure { lua_name, result } => format!("LuaPure \"{}\" {}", lua_name, atom(result)),
        Type::LuaIO { lua_name, result } => format!("LuaIO \"{}\" {}", lua_name, atom(result)),
        Type::LuaIterator { lua_name, result } => format!("LuaIterator \"{}\" {}", lua_name, atom(result)),
        Type::LuaTry { lua_name, result } => format!("LuaTry \"{}\" {}", lua_name, atom(result)),
        Type::LuaCatch { lua_name, result } => format!("LuaCatch \"{}\" {}", lua_name, atom(result)),
        Type::LuaIOCatch { lua_name, result } => format!("LuaIOCatch \"{}\" {}", lua_name, atom(result)),
    }
}

impl Checker {
    /// The kind a class's type variable was inferred at. Builtin classes are
    /// seeded in `init_kinds`, user classes in `register_class`; anything not
    /// in the table (an unknown class — reported elsewhere) defaults to
    /// `Type`, mirroring `kind_of`.
    pub(super) fn class_kind_of(&self, name: &str) -> Kind {
        self.class_kinds.get(name).cloned().unwrap_or(Kind::Type)
    }

    /// Infer the kind of a type expression, extending `kctx`'s substitution
    /// and reporting (in checking mode) every application that cannot be
    /// well-kinded. Returns the type's kind, which may still contain kind
    /// variables — callers default them before storing or displaying.
    fn infer_type_kind(&mut self, ty: &Type, kctx: &mut KindCtx, ctx: &str) -> Kind {
        match ty {
            // What is reported about a marked type is reported where the
            // type stands (`type_at`): an undefined name at the name.
            Type::Spanned(span, inner) => {
                let outer = self.type_at.replace(*span);
                let kind = self.infer_type_kind(inner, kctx, ctx);
                self.type_at = outer;
                kind
            }
            Type::Con(name) => {
                // Type-level string literals parse as `Con "\"…\""`; they are
                // the (opaque) Symbol kind, consumed only by FFI forms.
                if name.starts_with('"') {
                    return Kind::Symbol;
                }
                if kctx.report {
                    self.check_con_defined(name, ctx);
                }
                if let Some(kind) = self.kinds.get(name) {
                    kind.clone()
                } else {
                    // Undefined name — already reported by check_con_defined.
                    // A fresh kind variable lets the walk continue without a
                    // cascade of follow-on kind errors. (Every alias and
                    // family is in `kinds`: the checker runs once over the
                    // merged module, and infer_declared_kinds registers each
                    // declared name before any type is walked.)
                    debug_assert!(
                        !self.type_aliases.contains_key(name) && !self.type_families.contains_key(name),
                        "'{name}' is an alias/family without a registered kind"
                    );
                    kctx.fresh()
                }
            }
            Type::Var(name) => kctx.var_kind(name),
            Type::App(f, a) => {
                let kf = self.infer_type_kind(f, kctx, ctx);
                let kf = kctx.zonk(&kf);
                let ka = self.infer_type_kind(a, kctx, ctx);
                match kf {
                    Kind::Arrow(dom, res) => {
                        if kctx.unify(&ka, &dom).is_err() && kctx.report {
                            // At the argument that has the wrong kind.
                            self.push_error_part(
                                DiagnosticKind::KindArgMismatch {
                                    func: show_ast_type(f),
                                    arg: show_ast_type(a),
                                    expected: kctx.default(&dom),
                                    found: kctx.default(&ka),
                                },
                                ctx.to_string(),
                                a.start(),
                            );
                            // The argument's position in the spine of the
                            // type it is applied to.
                            let mut head = strip_paren(f);
                            let mut index = 0;
                            while let Type::App(inner, _) = head {
                                head = strip_paren(inner);
                                index += 1;
                            }
                            if let Type::Con(name) = head
                                && self.defaulted_kind_params.contains(&(name.clone(), index))
                                && let Some(diag) = self.errors.last_mut()
                            {
                                diag.notes.push(defaulted_kind_note(&format!("this parameter of '{}'", name)));
                            }
                        }
                        *res
                    }
                    Kind::Var(_) => {
                        // The head's kind is not yet known (a type variable,
                        // or an undefined constructor): applying it teaches
                        // us it takes ka to some fresh result kind.
                        let res = kctx.fresh();
                        if kctx.unify(&kf, &Kind::arrow(ka, res.clone())).is_err()
                            && kctx.report
                        {
                            // Occurs check: only a type applied to itself
                            // (`t t`) can get here — the infinite kind
                            // `k = k -> …` has no finite solution.
                            self.push_error_part(
                                DiagnosticKind::Other(format!(
                                    "Kind error: '{}' would need the infinite kind 'k = k -> …': the type is applied to itself, so its kind would have to contain itself",
                                    show_ast_type(ty)
                                )),
                                ctx.to_string(),
                                ty.start(),
                            );
                        }
                        res
                    }
                    Kind::Type | Kind::Symbol | Kind::Promoted(_) => {
                        if kctx.report {
                            // A VARIABLE head only reaches kind Type through
                            // another use in the same declaration — say so,
                            // rather than calling it a "complete type".
                            let is_var = matches!(strip_paren(f), Type::Var(_));
                            // At the application: where the complete type
                            // that takes no argument begins (GHC points at
                            // the application too).
                            self.push_error_part(
                                DiagnosticKind::KindSaturatedApp {
                                    ty: show_ast_type(f),
                                    arg: show_ast_type(a),
                                    is_var,
                                    kind: kctx.default(&kf),
                                },
                                ctx.to_string(),
                                f.start(),
                            );
                        }
                        // Recover with a fresh kind so one bad application
                        // doesn't invalidate the whole surrounding type.
                        kctx.fresh()
                    }
                }
            }
            Type::Arrow(a, b, _) => {
                self.expect_type_kind(a, &Kind::Type, kctx, ctx);
                self.expect_type_kind(b, &Kind::Type, kctx, ctx);
                Kind::Type
            }
            Type::List(a) | Type::IO(a) => {
                self.expect_type_kind(a, &Kind::Type, kctx, ctx);
                Kind::Type
            }
            Type::Tuple(elems) => {
                for e in elems {
                    self.expect_type_kind(e, &Kind::Type, kctx, ctx);
                }
                Kind::Type
            }
            Type::ScopedLuaIO { scope_var, inner } => {
                // The phantom scope variable is an ordinary type of kind Type.
                let sk = kctx.var_kind(scope_var);
                let _ = kctx.unify(&sk, &Kind::Type);
                self.expect_type_kind(inner, &Kind::Type, kctx, ctx);
                Kind::Type
            }
            Type::LuaPure { result, .. }
            | Type::LuaIO { result, .. }
            | Type::LuaIterator { result, .. }
            | Type::LuaTry { result, .. }
            | Type::LuaCatch { result, .. }
            | Type::LuaIOCatch { result, .. } => {
                // Every FFI form reduces to a complete type built from its
                // result type, so the result itself must be one.
                self.expect_type_kind(result, &Kind::Type, kctx, ctx);
                Kind::Type
            }
            Type::Paren(inner) => self.infer_type_kind(inner, kctx, ctx),
            Type::Forall { var, inner } => {
                // A binder says nothing about its variable's kind: like an
                // implicitly quantified variable, the variable has the kind
                // its uses in the body give it (`forall f a. Functor f =>
                // f a -> f a` makes `f : Type -> Type`), and `Type` only
                // when nothing there decides (the default every unsolved
                // kind gets). The binder does open a scope: its variable is
                // not the one an enclosing binder or the declaration's head
                // gives the same name, so it starts from a kind of its own
                // and the outer variable's is back in force behind it.
                let fresh = kctx.fresh();
                let outer = kctx.vars.insert(var.clone(), fresh);
                let kind = self.infer_type_kind(inner, kctx, ctx);
                match outer {
                    Some(k) => kctx.vars.insert(var.clone(), k),
                    None => kctx.vars.remove(var),
                };
                kind
            }
            Type::Constrained { constraints, ty } => {
                // Each constraint uses its argument at the class variable's
                // kind: `Foldable t => …` forces `t : Type -> Type` even
                // before the body of the signature is walked. Unknown classes
                // are skipped — they are reported by the constraint checks —
                // except a class name import resolution found nothing for in
                // its module's scope, which is reported here, where the
                // signature is.
                for c in constraints {
                    if self.classes.contains_key(&c.class_name) {
                        let ck = self.class_kind_of(&c.class_name);
                        self.expect_type_kind(&c.type_arg, &ck, kctx, ctx);
                    } else if kctx.report
                        && let Some(kind) = self.scope_error(&c.class_name)
                    {
                        self.push_error_part(kind, ctx.to_string(), c.span);
                    }
                }
                self.infer_type_kind(ty, kctx, ctx)
            }
            Type::OpChain { .. } => unreachable!("{}", crate::fixity::UNGROUPED),
            Type::Promoted(name) => {
                let key = format!("'{}", name);
                if let Some(kind) = self.kinds.get(&key).cloned() {
                    kind
                } else if kctx.report {
                    self.push_error_ctx(
                        DiagnosticKind::Other(format!("Unknown promoted constructor '{}'", name)),
                        ctx.to_string(),
                    );
                    Kind::Type
                } else {
                    // Silent prepass: promoted constructors of this module
                    // are registered later (pass 1); don't guess.
                    kctx.fresh()
                }
            }
            Type::Unit => Kind::Type,
        }
    }

    /// Infer `ty`'s kind and require it to be `expected`, reporting a
    /// mismatch (in checking mode) with the type rendered as written.
    fn expect_type_kind(&mut self, ty: &Type, expected: &Kind, kctx: &mut KindCtx, ctx: &str) {
        let found = self.infer_type_kind(ty, kctx, ctx);
        if kctx.unify(&found, expected).is_err() && kctx.report {
            // At the type whose kind does not fit its position.
            self.push_error_part(
                DiagnosticKind::KindMismatch {
                    ty: show_ast_type(ty),
                    expected: kctx.default(expected),
                    found: kctx.default(&found),
                },
                ctx.to_string(),
                ty.start(),
            );
        }
    }

    /// Kind-check a standalone type that must be a complete type (kind Type):
    /// a function/export signature, a newtype body, an ascription. Each call
    /// is its own variable scope — the same variable name in two different
    /// signatures is two different variables. Also rejects references to type
    /// names that were never defined (via `check_con_defined`).
    pub(super) fn check_type_kind(&mut self, ty: &Type, ctx: &str) {
        let mut kctx = KindCtx::new(true);
        self.expect_type_kind(ty, &Kind::Type, &mut kctx, ctx);
        self.check_family_saturation(ty, ctx);
        self.check_rank2_contexts(ty, ctx);
    }

    /// Reject a class context INSIDE a higher-rank argument type
    /// (`f :: (forall a. Num a => a -> a) -> Int`) with an honest
    /// unsupported-diagnostic. The lowering to `Ty` erases nested
    /// `Constrained` nodes (a top-level signature's context lives in
    /// FnContext instead), so the rank-2 skolem was minted with NO givens
    /// and a body use of the constrained operation failed with a note
    /// claiming the value "cannot demand any class instance" — a baffling
    /// rejection of a signature GHC accepts. Until `Ty::Forall` carries a
    /// context, rejecting at the signature is the honest behavior.
    pub(super) fn check_rank2_contexts(&mut self, ty: &Type, ctx: &str) {
        match strip_paren(ty) {
            Type::Arrow(a, b, _) => {
                let mut p = strip_paren(a);
                while let Type::Forall { inner, .. } = p {
                    p = strip_paren(inner);
                }
                if !std::ptr::eq(p, strip_paren(a)) // there was at least one forall
                    && matches!(p, Type::Constrained { .. })
                {
                    self.push_error_ctx_note(
                        DiagnosticKind::Other(
                            "A class context inside a higher-rank argument type \
                             is not supported yet"
                                .to_string(),
                        ),
                        ctx.to_string(),
                        "the declared constraint would have to be passed to the \
                         polymorphic argument as evidence, and mata-ll's rank-2 \
                         checking currently carries no such evidence — the \
                         context would be silently ignored, so it is rejected \
                         here instead; use an unconstrained polymorphic argument, \
                         or pass the class's operations explicitly",
                    );
                }
                self.check_rank2_contexts(a, ctx);
                self.check_rank2_contexts(b, ctx);
            }
            Type::Forall { inner, .. } | Type::Constrained { ty: inner, .. } => {
                self.check_rank2_contexts(inner, ctx);
            }
            Type::List(a) | Type::IO(a) => self.check_rank2_contexts(a, ctx),
            Type::ScopedLuaIO { inner, .. } => self.check_rank2_contexts(inner, ctx),
            Type::App(f, a) => {
                self.check_rank2_contexts(f, ctx);
                self.check_rank2_contexts(a, ctx);
            }
            Type::Tuple(elems) => {
                for e in elems {
                    self.check_rank2_contexts(e, ctx);
                }
            }
            _ => {}
        }
    }

    /// Reject UNSATURATED type-family applications anywhere in `ty`. A type
    /// family is not a first-class type constructor: it is a compile-time
    /// function over types, evaluable only when it has all its arguments, so
    /// it cannot be passed unapplied where a type constructor is expected
    /// (`data Wrap f = Wrap (f Integer)` with `Wrap SomeFamily`). GHC
    /// rejects partial family application for the same reason; silently
    /// accepting it left the application stuck forever and produced baffling
    /// downstream errors (or none at all).
    pub(super) fn check_family_saturation(&mut self, ty: &Type, ctx: &str) {
        // Walk the application spine to count how many arguments the head
        // receives, checking each argument subtree along the way.
        let mut head = strip_paren(ty);
        let mut nargs = 0usize;
        while let Type::App(f, a) = head {
            self.check_family_saturation(a, ctx);
            nargs += 1;
            head = strip_paren(f);
        }
        match head {
            Type::Con(name) => {
                if self.type_families.contains_key(name) {
                    let arity = self.type_family_arity.get(name).copied().unwrap_or(0);
                    if nargs < arity {
                        let name = name.clone();
                        self.push_error_ctx(
                            DiagnosticKind::Other(format!(
                                "Type family '{}' is applied to {} of its {} argument{} here. A type family is not a first-class type constructor — it is a compile-time function over types that can only be evaluated once fully applied — so it cannot be passed unapplied where a type constructor is expected. GHC rejects unsaturated type families for the same reason",
                                name, nargs, arity, if arity == 1 { "" } else { "s" }
                            )),
                            ctx.to_string(),
                        );
                    }
                } else if let Some((params, _)) = self.type_aliases.get(name) {
                    // A type alias is likewise a compile-time expansion, not
                    // a first-class constructor: applied to fewer arguments
                    // than its parameters it cannot expand, and it used to
                    // pass through as an OPAQUE Ty::Con — surfacing later
                    // as a baffling "Cannot unify 'Pair2 Int' with
                    // '(Int, Int)'" instead of an error at the source.
                    // (MORE arguments than parameters is fine: the
                    // expansion may itself be a constructor to apply,
                    // `type M = Maybe` then `M Int`.)
                    let arity = params.len();
                    if nargs < arity {
                        let name = name.clone();
                        self.push_error_ctx(
                            DiagnosticKind::Other(format!(
                                "Type alias '{}' is applied to {} of its {} argument{} here. An alias is expanded at compile time, so it needs all its arguments before it can stand for a type. GHC rejects partially applied type synonyms for the same reason",
                                name, nargs, arity, if arity == 1 { "" } else { "s" }
                            )),
                            ctx.to_string(),
                        );
                    }
                }
            }
            Type::Arrow(a, b, _) => {
                self.check_family_saturation(a, ctx);
                self.check_family_saturation(b, ctx);
            }
            Type::List(a) | Type::IO(a) => self.check_family_saturation(a, ctx),
            Type::ScopedLuaIO { inner, .. } => self.check_family_saturation(inner, ctx),
            Type::Forall { inner, .. } => self.check_family_saturation(inner, ctx),
            Type::Constrained { ty, .. } => self.check_family_saturation(ty, ctx),
            Type::Tuple(elems) => {
                for e in elems {
                    self.check_family_saturation(e, ctx);
                }
            }
            Type::LuaPure { result, .. }
            | Type::LuaIO { result, .. }
            | Type::LuaIterator { result, .. }
            | Type::LuaTry { result, .. }
            | Type::LuaCatch { result, .. }
            | Type::LuaIOCatch { result, .. } => self.check_family_saturation(result, ctx),
            _ => {}
        }
    }

    /// Kind-check the field types of one data constructor. All fields share
    /// one scope so the constructor's existential variables are used
    /// consistently across its fields; the data type's parameters come in
    /// pre-seeded with their inferred kinds.
    pub(super) fn check_constructor_kinds(
        &mut self,
        field_types: &[&Type],
        params: HashMap<String, Kind>,
        ctx: &str,
    ) {
        let mut kctx = KindCtx::new(true);
        kctx.begin_scope(params);
        for ft in field_types {
            self.expect_type_kind(ft, &Kind::Type, &mut kctx, ctx);
            self.check_family_saturation(ft, ctx);
        }
    }

    /// Kind-check one class method signature, with the class variable
    /// pre-seeded at the class's inferred kind — so a method that uses the
    /// variable inconsistently with its siblings (`t a` in one method, bare
    /// `t` in another) is reported at the deviating method.
    pub(super) fn check_class_method_kind(
        &mut self,
        class_name: &str,
        class_var: &str,
        method_ty: &Type,
        ctx: &str,
    ) {
        let mut kctx = KindCtx::new(true);
        let mut seed = HashMap::new();
        seed.insert(class_var.to_string(), self.class_kind_of(class_name));
        kctx.begin_scope(seed);
        self.expect_type_kind(method_ty, &Kind::Type, &mut kctx, ctx);
    }

    /// Kind-check an instance declaration: the head's kind must be exactly
    /// the class variable's kind (`instance Foldable []` needs
    /// `[] : Type -> Type`; `instance Show (Tree a)` needs the applied head
    /// at kind Type), and the context's constraints must use the head's
    /// variables at their class's kind.
    pub(super) fn check_instance_kind(
        &mut self,
        class_name: &str,
        target_type: &Type,
        context: &[Constraint],
    ) {
        let ctx = format!("the instance declaration 'instance {} {}'",
            class_name, show_ast_type(target_type));
        let mut kctx = KindCtx::new(true);
        let found = self.infer_type_kind(target_type, &mut kctx, &ctx);
        // Unknown class: reported by check_instance; no kind to check against.
        if let Some(class_info) = self.classes.get(class_name) {
            let class_var = class_info.type_var.clone();
            let expected = self.class_kind_of(class_name);
            if kctx.unify(&found, &expected).is_err() {
                // At the head's type (GHC: "In the first argument of 'C'").
                self.push_error_part(
                    DiagnosticKind::InstanceKindMismatch {
                        class: class_name.to_string(),
                        class_var,
                        target: show_ast_type(target_type),
                        expected: kctx.default(&expected),
                        found: kctx.default(&found),
                    },
                    ctx.clone(),
                    target_type.bare_start(),
                );
                if self.defaulted_class_kinds.contains(class_name)
                    && let Some(diag) = self.errors.last_mut()
                {
                    diag.notes.push(defaulted_kind_note(&format!(
                        "the type variable of class '{}'", class_name)));
                }
            }
        }
        // The context shares the head's variable scope: in
        // `instance (Show a) => C (T a)`, the `a` being constrained is the
        // head's `a`, at whatever kind the head fixed for it.
        for c in context {
            if self.classes.contains_key(&c.class_name) {
                let ck = self.class_kind_of(&c.class_name);
                self.expect_type_kind(&c.type_arg, &ck, &mut kctx, &ctx);
            }
        }
    }

    /// Kind-check a type alias declaration's body, with the parameters
    /// pre-seeded at the kinds `infer_declared_kinds` gave them.
    pub(super) fn check_alias_kinds(&mut self, name: &str, params: &[String], ty: &Type, ctx: &str) {
        let mut kctx = KindCtx::new(true);
        kctx.begin_scope(self.param_kind_seed(name, params));
        // No top-level expectation: an alias may abbreviate a constructor of
        // any kind (its own kind was inferred as params -> body kind).
        self.infer_type_kind(ty, &mut kctx, ctx);
        self.check_family_saturation(ty, ctx);
    }

    /// Kind-check a type family's equations AGAINST THE FAMILY'S OWN KIND
    /// (as inferred by the silent prepass — pinned by the first equation
    /// that constrains each position). Each equation is its own variable
    /// scope. Every pattern must sit at the family's argument kind and every
    /// result at its result kind, so an ill-kinded equation (`Mix 'Z = …;
    /// Mix 'True = …` mixing Nat and Bool patterns) is an error AT THE
    /// DEFINITION — even when the bad equation is never used. Merely walking
    /// the patterns (the old behavior) reported nothing until a USE site
    /// tripped over the family's inferred kind, blaming the user's code for
    /// the library's ill-formed definition.
    pub(super) fn check_family_kinds(&mut self, name: &str, equations: &[TypeFamilyEq], ctx: &str) {
        let family_kind = self.kinds.get(name).cloned().unwrap_or(Kind::Type);
        let arity = self.type_family_arity.get(name).copied().unwrap_or(0);
        for eq in equations {
            // An equation with the wrong number of patterns has no kind to
            // check against; `check_family_equations` reports it.
            if eq.args.len() != arity {
                continue;
            }
            let mut kctx = KindCtx::new(true);
            let mut kind = family_kind.clone();
            for arg in &eq.args {
                let ka = self.infer_type_kind(arg, &mut kctx, ctx);
                match kind {
                    Kind::Arrow(dom, rest) => {
                        if kctx.unify(&ka, &dom).is_err() {
                            self.push_error_ctx(
                                DiagnosticKind::KindArgMismatch {
                                    func: name.to_string(),
                                    arg: show_ast_type(arg),
                                    expected: kctx.default(&dom),
                                    found: kctx.default(&ka),
                                },
                                ctx.to_string(),
                            );
                        }
                        kind = *rest;
                    }
                    other => kind = other,
                }
            }
            self.check_family_saturation(&eq.result, ctx);
            let kr = self.infer_type_kind(&eq.result, &mut kctx, ctx);
            if kctx.unify(&kr, &kind).is_err() {
                self.push_error_ctx(
                    DiagnosticKind::Other(format!(
                        "Kind error: this equation's result '{}' has kind {}, but the type family '{}' returns kind {} (pinned by its other equations)",
                        show_ast_type(&eq.result),
                        kctx.default(&kr),
                        name,
                        kctx.default(&kind),
                    )),
                    ctx.to_string(),
                );
            }
        }
    }

    /// The first type-family application written in `ty` (as source text),
    /// if there is one. A family application is not a type of its own — it
    /// stands for whatever it reduces to — so the places that need a type
    /// with a fixed structure (an equation's pattern, an instance head)
    /// refuse one.
    pub(super) fn family_application_in(&self, ty: &Type) -> Option<String> {
        let mut head = strip_paren(ty);
        let mut args: Vec<&Type> = Vec::new();
        while let Type::App(f, a) = head {
            args.push(a);
            head = strip_paren(f);
        }
        if let Type::Con(name) = head
            && self.type_families.contains_key(name)
        {
            return Some(show_ast_type(ty));
        }
        if let Some(found) = args.iter().rev().find_map(|a| self.family_application_in(a)) {
            return Some(found);
        }
        match head {
            Type::Arrow(a, b, _) => self.family_application_in(a).or_else(|| self.family_application_in(b)),
            Type::List(a) | Type::IO(a) => self.family_application_in(a),
            Type::ScopedLuaIO { inner, .. } | Type::Forall { inner, .. } => self.family_application_in(inner),
            Type::Constrained { ty, .. } => self.family_application_in(ty),
            Type::Tuple(elems) => elems.iter().find_map(|e| self.family_application_in(e)),
            _ => None,
        }
    }

    /// Check the SHAPE of a type family's equations, at the declaration:
    /// what GHC checks there, so that an equation the matcher could never
    /// honour is an error where it is written and not a family application
    /// that silently stays unreduced at some use.
    ///
    ///   * every equation has exactly as many patterns as the family has
    ///     parameters (GHC: "Number of parameters must match family
    ///     declaration");
    ///   * a pattern is a monotype without a type-family application
    ///     (GHC: "Illegal type synonym family application") and without a
    ///     `forall` (GHC: "Illegal polymorphic type"): matching is
    ///     structural, and neither has a structure to match;
    ///   * every type variable of the result is bound by a pattern (GHC:
    ///     "Not in scope: type variable").
    pub(super) fn check_family_equations(&mut self, name: &str, equations: &[TypeFamilyEq], ctx: &str) {
        fn show_pattern(t: &Type) -> String {
            // A wildcard is a variable under a parser-made name.
            fn unmint(s: String) -> String {
                let mut out = String::with_capacity(s.len());
                let mut chars = s.chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '_' && chars.peek() == Some(&crate::ast::MINT) {
                        out.push('_');
                        chars.next();
                        while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                            chars.next();
                        }
                    } else {
                        out.push(c);
                    }
                }
                out
            }
            let shown = show_ast_type(t);
            unmint(match strip_paren(t) {
                Type::App(..) | Type::Arrow(..) | Type::Forall { .. } | Type::IO(_)
                | Type::ScopedLuaIO { .. } | Type::Constrained { .. } => format!("({})", shown),
                _ => shown,
            })
        }
        fn pattern_vars(t: &Type, out: &mut HashSet<String>) {
            match t {
                Type::Var(v) => { out.insert(v.clone()); }
                // A multiplicity variable is recorded with its `%`.
                Type::Arrow(a, b, m) => {
                    if let MultAnn::Var(mult) = m {
                        out.insert(format!("%{}", mult));
                    }
                    pattern_vars(a, out);
                    pattern_vars(b, out);
                }
                Type::App(a, b) => { pattern_vars(a, out); pattern_vars(b, out); }
                Type::List(a) | Type::IO(a) | Type::Paren(a) | Type::Spanned(_, a) => pattern_vars(a, out),
                Type::ScopedLuaIO { scope_var, inner } => { out.insert(scope_var.clone()); pattern_vars(inner, out); }
                Type::Forall { inner, .. } | Type::Constrained { ty: inner, .. } => pattern_vars(inner, out),
                Type::Tuple(es) => es.iter().for_each(|e| pattern_vars(e, out)),
                _ => {}
            }
        }
        // The free type variables of a result, in order of appearance.
        fn result_vars(t: &Type, bound: &mut Vec<String>, out: &mut Vec<String>) {
            match t {
                Type::Var(v) => {
                    if !bound.contains(v) && !out.contains(v) {
                        out.push(v.clone());
                    }
                }
                Type::Arrow(a, b, m) => {
                    if let MultAnn::Var(mult) = m {
                        let key = format!("%{}", mult);
                        if !out.contains(&key) {
                            out.push(key);
                        }
                    }
                    result_vars(a, bound, out);
                    result_vars(b, bound, out);
                }
                Type::App(a, b) => { result_vars(a, bound, out); result_vars(b, bound, out); }
                Type::List(a) | Type::IO(a) | Type::Paren(a) | Type::Spanned(_, a) => result_vars(a, bound, out),
                Type::ScopedLuaIO { scope_var, inner } => {
                    result_vars(&Type::Var(scope_var.clone()), bound, out);
                    result_vars(inner, bound, out);
                }
                Type::Forall { var, inner } => {
                    bound.push(var.clone());
                    result_vars(inner, bound, out);
                    bound.pop();
                }
                Type::Constrained { ty, .. } => result_vars(ty, bound, out),
                Type::Tuple(es) => es.iter().for_each(|e| result_vars(e, bound, out)),
                Type::LuaPure { result, .. } | Type::LuaIO { result, .. } | Type::LuaIterator { result, .. }
                | Type::LuaTry { result, .. } | Type::LuaCatch { result, .. } | Type::LuaIOCatch { result, .. } =>
                    result_vars(result, bound, out),
                _ => {}
            }
        }
        // The first part of a pattern that is no pattern: (what, why).
        fn not_a_pattern(t: &Type) -> Option<(String, &'static str)> {
            match t {
                Type::Forall { .. } => Some((
                    show_ast_type(t),
                    "a quantified type has no structure for an argument to be matched against; \
                     GHC rejects this too (\"Illegal polymorphic type\")",
                )),
                Type::Constrained { .. } => Some((
                    show_ast_type(t),
                    "a class context is not part of a type's structure, so there is nothing \
                     for an argument to be matched against",
                )),
                Type::LuaPure { .. } | Type::LuaIO { .. } | Type::LuaIterator { .. }
                | Type::LuaTry { .. } | Type::LuaCatch { .. } | Type::LuaIOCatch { .. } => Some((
                    show_ast_type(t),
                    "an FFI form describes how a foreign value is called, not a type an \
                     argument can be matched against",
                )),
                Type::Arrow(a, b, _) => not_a_pattern(a).or_else(|| not_a_pattern(b)),
                Type::App(a, b) => not_a_pattern(a).or_else(|| not_a_pattern(b)),
                Type::List(a) | Type::IO(a) | Type::Paren(a) | Type::Spanned(_, a) => not_a_pattern(a),
                Type::ScopedLuaIO { inner, .. } => not_a_pattern(inner),
                Type::Tuple(es) => es.iter().find_map(not_a_pattern),
                _ => None,
            }
        }
        let arity = self.type_family_arity.get(name).copied().unwrap_or(0);
        let plural = |n: usize, word: &str| format!("{} {}{}", n, word, if n == 1 { "" } else { "s" });
        for eq in equations {
            let lhs = std::iter::once(name.to_string())
                .chain(eq.args.iter().map(show_pattern))
                .collect::<Vec<_>>()
                .join(" ");
            if eq.args.len() != arity {
                self.push_error_ctx_note(
                    DiagnosticKind::Other(format!(
                        "The equation '{} = …' has {}, but the type family '{}' takes {}",
                        lhs,
                        plural(eq.args.len(), "argument pattern"),
                        name,
                        plural(arity, "argument"),
                    )),
                    ctx.to_string(),
                    "a type family is a function of exactly the parameters its declaration \
                     names, and an application is reduced by matching ALL of its arguments \
                     against one equation — an equation with a different number of patterns \
                     could never be matched. GHC rejects this too (\"Number of parameters \
                     must match family declaration\")".to_string(),
                );
                continue;
            }
            for arg in &eq.args {
                if let Some(app) = self.family_application_in(arg) {
                    self.push_error_ctx_note(
                        DiagnosticKind::Other(format!(
                            "Illegal type family application '{}' in a pattern of the equation '{} = …'",
                            app, lhs
                        )),
                        ctx.to_string(),
                        "an equation's patterns are matched structurally against the argument \
                         types — constructor against constructor — and a type family \
                         application has no constructor of its own: it is whatever it reduces \
                         to. Write the pattern as a type variable, or as the type the \
                         application stands for. GHC rejects this too (\"Illegal type synonym \
                         family application\")".to_string(),
                    );
                }
                if let Some((what, why)) = not_a_pattern(arg) {
                    self.push_error_ctx_note(
                        DiagnosticKind::Other(format!(
                            "'{}' cannot be a pattern of the equation '{} = …'",
                            what, lhs
                        )),
                        ctx.to_string(),
                        why.to_string(),
                    );
                }
            }
            let mut bound: HashSet<String> = HashSet::new();
            for arg in &eq.args {
                pattern_vars(arg, &mut bound);
            }
            let mut free: Vec<String> = Vec::new();
            result_vars(&eq.result, &mut Vec::new(), &mut free);
            for v in free.into_iter().filter(|v| !bound.contains(v)) {
                self.push_error_ctx_note(
                    DiagnosticKind::Other(match v.strip_prefix('%') {
                        Some(mult) => format!(
                            "Not in scope: multiplicity variable '{}' in the result of the equation '{} = …'",
                            mult, lhs
                        ),
                        None => format!(
                            "Not in scope: type variable '{}' in the result of the equation '{} = …'",
                            v, lhs
                        ),
                    }),
                    ctx.to_string(),
                    "the result of an equation is built from what its patterns matched, so \
                     every variable in it must appear in a pattern on the left of '='; \
                     a variable that appears only on the right has nothing to stand for. GHC \
                     rejects this too (\"Not in scope: type variable\")".to_string(),
                );
            }
        }
    }

    /// The seed map for a data/newtype/alias declaration's parameters: each
    /// parameter name mapped to the kind the registered constructor kind
    /// gives it (the i-th arrow argument of `kinds[name]`). Falls back to
    /// Type if the registered kind is missing or shorter than the parameter
    /// list (both would be a compiler bug, not a user error).
    pub(super) fn param_kind_seed(&self, name: &str, params: &[String]) -> HashMap<String, Kind> {
        let mut seed = HashMap::new();
        let mut kind = self.kinds.get(name).cloned().unwrap_or(Kind::Type);
        for p in params {
            let (dom, rest) = match kind {
                Kind::Arrow(dom, rest) => (*dom, *rest),
                _ => (Kind::Type, Kind::Type),
            };
            seed.insert(p.clone(), dom);
            kind = rest;
        }
        seed
    }

    /// Infer the type-variable kind of EVERY class the module declares —
    /// BEFORE pass 2 registers them — against one substitution, walking
    /// the classes in dependency order (`dependency_groups`; a class
    /// depends on its superclasses).
    ///
    /// A class variable's kind is pinned by two things: how the variable is
    /// used in the method signatures (`foldr :: … -> t a -> b` forces
    /// `t : Type -> Type`), and its superclasses (`class Super t => Sub t`
    /// makes Sub's `t` share Super's kind — the constraint applies the same
    /// variable). Every class has a provisional kind variable and all are
    /// solved together, so a kind is found whichever way it flows: a
    /// subclass whose own methods never pin its variable takes the kind
    /// of a superclass declared later, and a method-less `class Mark t`
    /// takes the kind a subclass uses the variable at (GHC2021 accepts
    /// that program too, by making `Mark` kind-polymorphic; mata-ll gives
    /// it the one kind the module uses).
    ///
    /// The ORDER of the walk decides only who keeps its kind when two
    /// declarations disagree, i.e. where the error is. Superclasses first:
    /// a class is solved from its own methods and its superclasses before
    /// any class that builds on it, so `class Sup t where sup :: t -> Int`
    /// keeps `Type` and `class Sup t => Sub t where sub :: t Int -> Int`
    /// is the ill-kinded declaration — where GHC reports it — also when
    /// `Sub` stands first in the module. In source order `Sub` was walked
    /// first and the error surfaced at `sup`.
    ///
    /// Silent by design: a genuinely conflicting class declaration keeps its
    /// first-solved kind here, and the checking walk in pass 2b (seeded with
    /// this result) reports the deviating method where the user can see it.
    pub(super) fn infer_class_kinds(&mut self, decls: &[Decl]) {
        let nodes: Vec<&Decl> = decls.iter()
            .filter(|d| matches!(d, Decl::ClassDecl { .. }))
            .collect();
        let mut index_of: HashMap<&str, usize> = HashMap::new();
        for (i, decl) in nodes.iter().enumerate() {
            if let Decl::ClassDecl { name, .. } = decl {
                index_of.entry(name.as_str()).or_insert(i);
            }
        }
        let deps: Vec<Vec<usize>> = nodes.iter()
            .map(|decl| match decl {
                Decl::ClassDecl { superclasses, .. } => superclasses.iter()
                    .filter_map(|sup| index_of.get(sup.as_str()).copied())
                    .collect(),
                _ => Vec::new(),
            })
            .collect();

        let mut kctx = KindCtx::new(false);
        let mut class_kv: HashMap<String, Kind> = HashMap::new();
        for group in dependency_groups(&deps) {
            // Step 1: a provisional kind variable for every class of the
            // group, so the members (mutually recursive through their
            // superclass lists — an error reported elsewhere, but the
            // walk must not depend on it) resolve to one shared variable.
            for &i in &group {
                if let Decl::ClassDecl { name, .. } = nodes[i] {
                    let kv = kctx.fresh();
                    class_kv.insert(name.clone(), kv.clone());
                    self.class_kinds.insert(name.clone(), kv);
                }
            }

            // Step 2: walk the group's classes against one substitution.
            for &i in &group {
                if let Decl::ClassDecl { name, type_var, superclasses, methods, .. } = nodes[i] {
                    let kv = class_kv[name].clone();
                    // A superclass constrains the SAME variable, so their
                    // kinds must agree. Its kind is the provisional variable
                    // of a class of this module (this group's or an earlier
                    // one's), otherwise a builtin class's kind.
                    for sup in superclasses {
                        let sk = class_kv.get(sup)
                            .cloned()
                            .unwrap_or_else(|| self.class_kind_of(sup));
                        let _ = kctx.unify(&kv, &sk);
                    }
                    for method in methods {
                        // Each method signature is its own scope for ITS
                        // variables, but the class variable's kind is shared
                        // across all of them and across the superclasses.
                        let mut seed = HashMap::new();
                        seed.insert(type_var.to_string(), kv.clone());
                        kctx.begin_scope(seed);
                        let mk = self.infer_type_kind(&method.ty, &mut kctx, "");
                        let _ = kctx.unify(&mk, &Kind::Type);
                    }
                }
            }

        }

        // Step 3: default what no class of the module constrained and
        // finalize the table.
        for name in class_kv.keys() {
            if let Some(kind) = self.class_kinds.get(name).cloned() {
                if matches!(kctx.zonk(&kind), Kind::Var(_)) {
                    self.defaulted_class_kinds.insert(name.clone());
                }
                self.class_kinds.insert(name.clone(), kctx.default(&kind));
            }
        }
    }

    /// Infer the kinds of every data type, newtype, type alias and type
    /// family declared in the module — BEFORE pass 1 registers anything.
    ///
    /// Every declaration gets a provisional kind built from fresh kind
    /// variables (`data T f a` gets `k1 -> k2 -> Type`), registered in
    /// `self.kinds` so the walk can look up references; every
    /// field/body/equation is walked against ONE substitution, so a use
    /// in one declaration determines a parameter kind in another; and
    /// the kind variables no declaration constrained default to `Type`
    /// at the end. A parameter its own declaration leaves open is thus
    /// given the kind another declaration uses it at: `data P a = P` with
    /// `data Q = Q (P Maybe)` makes `P`'s parameter `Type -> Type`, and
    /// `data Tagged a = Tagged Int` with `type Warm = Tagged 'Red` makes
    /// it `Color`. GHC2021 accepts those programs through kind
    /// polymorphism; mata-ll has none, and accepts them as long as the
    /// declarations agree on one kind.
    ///
    /// The declarations are walked in DEPENDENCY order (`dependency_groups`:
    /// a declaration depends on every declared type it mentions; mutually
    /// dependent ones form a group and are walked together), not in source
    /// order. The order changes nothing where all uses agree. Where two
    /// disagree, the walk keeps the first-solved kind and the checking
    /// pass reports the other use — and a declaration's own body is a
    /// better witness of its kind than a declaration that uses it:
    /// `data Q = Q (P Maybe)` above `data P a = P a` used to make `P`'s
    /// parameter `Type -> Type` and report the error inside `P`; walked
    /// after `P`, `Q` is the ill-kinded declaration, which is where GHC
    /// reports it.
    ///
    /// Silent by design: an ill-kinded declaration keeps its first-solved
    /// kind here, and the checking walks in pass 2b (seeded with these final
    /// kinds) report the conflict where the user can see it.
    pub(super) fn infer_declared_kinds(&mut self, decls: &[Decl]) {
        let nodes: Vec<&Decl> = decls.iter()
            .filter(|d| matches!(
                d,
                Decl::DataDef { .. } | Decl::NewtypeDef { .. } | Decl::TypeAlias { .. } | Decl::TypeFamily { .. }
            ))
            .collect();
        let mut index_of: HashMap<&str, usize> = HashMap::new();
        for (i, decl) in nodes.iter().enumerate() {
            let (Decl::DataDef { name, .. }
            | Decl::NewtypeDef { name, .. }
            | Decl::TypeAlias { name, .. }
            | Decl::TypeFamily { name, .. }) = decl
            else { continue };
            index_of.entry(name.as_str()).or_insert(i);
        }
        let deps: Vec<Vec<usize>> = nodes.iter()
            .map(|decl| {
                let mut refs: Vec<&str> = Vec::new();
                declared_type_refs(decl, &mut refs);
                let mut out: Vec<usize> = refs.iter()
                    .filter_map(|name| index_of.get(name).copied())
                    .collect();
                out.sort_unstable();
                out.dedup();
                out
            })
            .collect();

        let mut kctx = KindCtx::new(false);
        let mut declared: Vec<String> = Vec::new();
        for group in dependency_groups(&deps) {
            for &i in &group {
                self.provisional_declared_kind(nodes[i], &mut kctx, &mut declared);
            }
            for &i in &group {
                self.constrain_declared_kind(nodes[i], &mut kctx);
            }
        }
        // A parameter no declaration of the module uses at a particular
        // kind (a phantom nothing indexes) defaults to `Type`, matching GHC
        // without a kind signature and without kind polymorphism — so a
        // promoted tag of a non-`Type` kind in a SIGNATURE cannot be an
        // index of such a parameter (pin the index in a declaration: a GADT
        // constructor return type, an alias, a field; see the note in
        // CAVEATS/HASKDIFF and the `datakinds.mll` pattern).
        for name in declared {
            if let Some(kind) = self.kinds.get(&name).cloned() {
                let mut rest = kctx.zonk(&kind);
                let mut index = 0;
                while let Kind::Arrow(dom, res) = rest {
                    if matches!(*dom, Kind::Var(_)) {
                        self.defaulted_kind_params.insert((name.clone(), index));
                    }
                    rest = *res;
                    index += 1;
                }
                self.kinds.insert(name, kctx.default(&kind));
            }
        }
    }

    /// Step 1 of `infer_declared_kinds` for one declaration: register its
    /// provisional kind.
    fn provisional_declared_kind(&mut self, decl: &Decl, kctx: &mut KindCtx, declared: &mut Vec<String>) {
        match decl {
            Decl::DataDef { name, type_vars, .. }
            | Decl::NewtypeDef { name, type_vars, .. } => {
                let mut kind = Kind::Type;
                for _ in 0..type_vars.len() {
                    kind = Kind::arrow(kctx.fresh(), kind);
                }
                self.kinds.insert(name.clone(), kind);
                declared.push(name.clone());
            }
            Decl::TypeAlias { name, params, .. } => {
                // params -> (body kind); the body kind is solved by the
                // constraint walk (an alias may abbreviate a constructor).
                let mut kind = kctx.fresh();
                for _ in 0..params.len() {
                    kind = Kind::arrow(kctx.fresh(), kind);
                }
                self.kinds.insert(name.clone(), kind);
                declared.push(name.clone());
            }
            Decl::TypeFamily { name, params, equations, .. } => {
                // Arity comes from the header parameters when present (so an
                // equation-less family still gets `k -> … -> Type`), else
                // from the first equation's pattern count.
                let arity = if !params.is_empty() {
                    params.len()
                } else {
                    equations.first().map(|eq| eq.args.len()).unwrap_or(0)
                };
                let mut kind = kctx.fresh();
                for _ in 0..arity {
                    kind = Kind::arrow(kctx.fresh(), kind);
                }
                self.kinds.insert(name.clone(), kind);
                declared.push(name.clone());
            }
            _ => {}
        }
    }

    /// Step 2 of `infer_declared_kinds` for one declaration: walk what it
    /// declares against the group's substitution.
    fn constrain_declared_kind(&mut self, decl: &Decl, kctx: &mut KindCtx) {
        match decl {
            Decl::DataDef { name, type_vars, constructors, .. } => {
                for con in constructors {
                    if let Some(gadt_ty) = &con.gadt_type {
                        // A GADT signature scopes its own variables (the
                        // header's parameter names are arity markers);
                        // the result type's application spine constrains
                        // the data type's parameter kinds through the
                        // provisional kind.
                        kctx.begin_scope(HashMap::new());
                        let kg = self.infer_type_kind(gadt_ty, kctx, "");
                        let _ = kctx.unify(&kg, &Kind::Type);
                        continue;
                    }
                    // Ordinary constructor: fields share one scope with
                    // the data parameters seeded to the provisional
                    // parameter kinds; existential variables get fresh
                    // kinds on first use.
                    kctx.begin_scope(self.param_kind_seed(name, type_vars));
                    let field_types: Vec<&Type> = match &con.fields {
                        ConstructorFields::Positional(tys) => tys.iter().collect(),
                        ConstructorFields::Named(fields) => fields.iter().map(|f| &f.ty).collect(),
                    };
                    for ft in field_types {
                        let kf = self.infer_type_kind(ft, kctx, "");
                        let _ = kctx.unify(&kf, &Kind::Type);
                    }
                }
            }
            Decl::NewtypeDef { name, type_vars, con_name, inner, .. } => {
                kctx.begin_scope(self.param_kind_seed(name, type_vars));
                let target = self.newtype_wrapped_type(con_name, inner);
                let ki = self.infer_type_kind(target, kctx, "");
                let _ = kctx.unify(&ki, &Kind::Type);
            }
            Decl::TypeAlias { name, params, ty, .. } => {
                kctx.begin_scope(self.param_kind_seed(name, params));
                let kb = self.infer_type_kind(ty, kctx, "");
                // The alias's registered result kind IS its body's kind.
                let mut result = self.kinds.get(name).cloned().unwrap_or(Kind::Type);
                for _ in 0..params.len() {
                    result = match result {
                        Kind::Arrow(_, rest) => *rest,
                        other => other,
                    };
                }
                let _ = kctx.unify(&kb, &result);
            }
            Decl::TypeFamily { name, equations, .. } => {
                // Each equation constrains the family's argument and
                // result kinds; pattern variables are scoped per equation.
                let family_kind = self.kinds.get(name).cloned().unwrap_or(Kind::Type);
                for eq in equations {
                    kctx.begin_scope(HashMap::new());
                    let mut kind = family_kind.clone();
                    for arg in &eq.args {
                        let ka = self.infer_type_kind(arg, kctx, "");
                        if let Kind::Arrow(dom, rest) = kind {
                            let _ = kctx.unify(&ka, &dom);
                            kind = *rest;
                        }
                    }
                    let kr = self.infer_type_kind(&eq.result, kctx, "");
                    let _ = kctx.unify(&kr, &kind);
                }
            }
            _ => {}
        }
    }

    /// The type a newtype declaration WRAPS. The freely named constructor
    /// form (`newtype Rad = MkRad Double`, con_name unsettled) parses as
    /// the application `MkRad Double`: the unknown one-argument head is
    /// the constructor, not a type, and the wrapped type is its argument.
    /// Mirrors resolve_newtype_shorthand, which runs after kind inference
    /// over the kind table it fills. (A head that IS a declared type is a
    /// dependency of the newtype — `declared_type_refs` — so its group has
    /// registered it before this is asked.)
    fn newtype_wrapped_type<'t>(&self, con_name: &Option<String>, inner: &'t Type) -> &'t Type {
        if con_name.is_none() {
            let mut head = inner.unspanned();
            let mut args: Vec<&Type> = Vec::new();
            while let Type::App(f, a) = head {
                args.push(a);
                head = f.unspanned();
            }
            if let Type::Con(h) = head
                && args.len() == 1
                && !self.kinds.contains_key(h)
                && !self.type_aliases.contains_key(h)
                && !self.type_families.contains_key(h)
            {
                return args[0];
            }
        }
        inner
    }
}

/// Every type-constructor name a type mentions, appended to `out` — the
/// same positions `Checker::infer_type_kind` looks a constructor up at.
fn type_refs<'a>(ty: &'a Type, out: &mut Vec<&'a str>) {
    match ty {
        Type::Con(name) => {
            if !name.starts_with('"') {
                out.push(name.as_str());
            }
        }
        Type::Var(_) | Type::Unit | Type::Promoted(_) => {}
        Type::App(a, b) | Type::Arrow(a, b, _) => {
            type_refs(a, out);
            type_refs(b, out);
        }
        Type::List(a) | Type::IO(a) | Type::Paren(a) | Type::Spanned(_, a) => type_refs(a, out),
        Type::Tuple(elems) => elems.iter().for_each(|e| type_refs(e, out)),
        Type::ScopedLuaIO { inner, .. } | Type::Forall { inner, .. } => type_refs(inner, out),
        Type::Constrained { constraints, ty } => {
            for c in constraints {
                type_refs(&c.type_arg, out);
            }
            type_refs(ty, out);
        }
        Type::LuaPure { result, .. }
        | Type::LuaIO { result, .. }
        | Type::LuaIterator { result, .. }
        | Type::LuaTry { result, .. }
        | Type::LuaCatch { result, .. }
        | Type::LuaIOCatch { result, .. } => type_refs(result, out),
        Type::OpChain { .. } => unreachable!("{}", crate::fixity::UNGROUPED),
    }
}

/// The type-constructor names a type-level declaration mentions in what
/// kind inference walks of it: a data type's field types and GADT
/// signatures, a newtype's body, an alias's body, a family's equations.
/// These are the declaration's dependencies for `dependency_groups`.
fn declared_type_refs<'a>(decl: &'a Decl, out: &mut Vec<&'a str>) {
    match decl {
        Decl::DataDef { constructors, .. } => {
            for con in constructors {
                if let Some(gadt_ty) = &con.gadt_type {
                    type_refs(gadt_ty, out);
                    continue;
                }
                match &con.fields {
                    ConstructorFields::Positional(tys) => tys.iter().for_each(|t| type_refs(t, out)),
                    ConstructorFields::Named(fields) => fields.iter().for_each(|f| type_refs(&f.ty, out)),
                }
            }
        }
        Decl::NewtypeDef { inner, .. } => type_refs(inner, out),
        Decl::TypeAlias { ty, .. } => type_refs(ty, out),
        Decl::TypeFamily { equations, .. } => {
            for eq in equations {
                eq.args.iter().for_each(|a| type_refs(a, out));
                type_refs(&eq.result, out);
            }
        }
        _ => {}
    }
}

/// The strongly connected components of a dependency graph — `deps[i]`
/// lists the nodes node `i` depends on — in DEPENDENCY ORDER: a component
/// comes after every component one of its nodes depends on, and the nodes
/// of a component are in ascending (source) order. These are Haskell 2010's
/// dependency groups (§4.6): the units kind inference solves and defaults
/// one at a time.
///
/// Tarjan's algorithm, with its own stack instead of recursion: a module's
/// declarations can form a dependency chain as long as the module.
pub(super) fn dependency_groups(deps: &[Vec<usize>]) -> Vec<Vec<usize>> {
    const UNVISITED: usize = usize::MAX;
    let n = deps.len();
    let mut index = vec![UNVISITED; n];
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut next = 0usize;
    for root in 0..n {
        if index[root] != UNVISITED {
            continue;
        }
        // (node, position of the next dependency to look at)
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&mut (v, ref mut at)) = work.last_mut() {
            if let Some(&w) = deps[v].get(*at) {
                *at += 1;
                if index[w] == UNVISITED {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    work.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut group = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    group.push(w);
                    if w == v {
                        break;
                    }
                }
                group.sort_unstable();
                groups.push(group);
            }
        }
    }
    groups
}

#[cfg(test)]
mod printer_tests {
    use super::*;
    use crate::types::{Mult, Ty, TyVar};

    /// A type's structure, written the same way from the checker's `Ty`
    /// and from the parser's `Type` — what the two printers must agree on.
    fn ty_shape(t: &Ty) -> String {
        match t {
            Ty::Con(n) => n.clone(),
            Ty::Promoted(n) => format!("'{n}"),
            Ty::Var(v) => v.name.clone(),
            Ty::Skolem(n, _) => n.clone(),
            Ty::Unit => "()".to_string(),
            Ty::Arrow(a, b, m) => format!(
                "(fn{} {} {})",
                if matches!(m, Mult::One) { "1" } else { "" },
                ty_shape(a), ty_shape(b)),
            Ty::App(f, a) => format!("(app {} {})", ty_shape(f), ty_shape(a)),
            Ty::List(a) => format!("(list {})", ty_shape(a)),
            Ty::IO(a) => format!("(io {})", ty_shape(a)),
            Ty::LuaIO(s, a) => format!("(luaio {} {})", s.name, ty_shape(a)),
            Ty::Forall(v, a) => format!("(forall {} {})", v.name, ty_shape(a)),
            Ty::Tuple(es) => format!("(tuple {})", es.iter().map(ty_shape).collect::<Vec<_>>().join(" ")),
        }
    }

    fn ast_shape(t: &Type) -> String {
        match t.bare() {
            Type::Con(n) | Type::Var(n) => n.clone(),
            Type::Promoted(n) => format!("'{n}"),
            Type::Unit => "()".to_string(),
            Type::Arrow(a, b, m) => format!(
                "(fn{} {} {})",
                if matches!(m, MultAnn::One) { "1" } else { "" },
                ast_shape(a), ast_shape(b)),
            Type::App(f, a) => format!("(app {} {})", ast_shape(f), ast_shape(a)),
            Type::List(a) => format!("(list {})", ast_shape(a)),
            Type::IO(a) => format!("(io {})", ast_shape(a)),
            Type::ScopedLuaIO { scope_var, inner } => format!("(luaio {} {})", scope_var, ast_shape(inner)),
            Type::Forall { var, inner } => format!("(forall {} {})", var, ast_shape(inner)),
            Type::Tuple(es) => format!("(tuple {})", es.iter().map(ast_shape).collect::<Vec<_>>().join(" ")),
            other => panic!("not a form of this test: {other:?}"),
        }
    }

    /// The type the parser reads from `text`.
    fn parsed(text: &str) -> Type {
        let tokens = crate::lexer::lex(&format!("x :: {text}\n"))
            .unwrap_or_else(|e| panic!("`{text}` does not lex: {e}"));
        let module = crate::parser::parse(tokens)
            .unwrap_or_else(|e| panic!("`{text}` does not parse: {}", e[0]));
        match module.decls.into_iter().next() {
            Some(Decl::TypeSig { ty, .. }) => ty,
            other => panic!("`{text}` is no signature: {other:?}"),
        }
    }

    /// Q132: a type is printed with the parentheses the parser requires —
    /// what a diagnostic shows parses back to the type it was printed
    /// from, for every form a type has, in every position one can stand
    /// in: an application, `IO` or a quantified type as an argument, as an
    /// arrow's left side and as a list's or tuple's component; a function
    /// as an argument and as an arrow's left side; linear arrows; promoted
    /// constructors; type-family applications (applications like any
    /// other). `IO (IO Int)` printed as `IO IO Int`, `Maybe (IO Int)` as
    /// `Maybe IO Int`, `(forall a. a -> a) -> Int` without its
    /// parentheses. The parser's own printer (`show_ast_type`, for types
    /// as written) is held to the same rule.
    #[test]
    fn a_printed_type_parses_back_to_itself() {
        let con = |n: &str| Ty::Con(n.to_string());
        let var = |n: &str| Ty::Var(TyVar { name: n.to_string(), id: u32::MAX });
        let int = || con("Int");
        // The parts every form is tried over, simple and compound.
        let parts: Vec<Ty> = vec![
            int(),
            var("a"),
            Ty::Unit,
            Ty::Promoted("True".into()),
            Ty::list(int()),
            Ty::Tuple(vec![int(), var("a")]),
            Ty::app(con("Maybe"), int()),
            Ty::app(Ty::app(con("Either"), int()), var("a")),
            Ty::app(con("Fam"), Ty::app(con("Maybe"), var("a"))),
            Ty::io(int()),
            Ty::io(Ty::io(int())),
            Ty::lua_io(TyVar { name: "s".into(), id: u32::MAX }, int()),
            Ty::arrow(int(), int()),
            Ty::arrow_m(int(), var("a"), Mult::One),
            Ty::Forall(TyVar { name: "b".into(), id: u32::MAX }, Box::new(Ty::arrow(var("b"), var("b")))),
        ];
        let mut cases: Vec<Ty> = parts.clone();
        for p in &parts {
            cases.push(Ty::app(con("Maybe"), p.clone()));
            cases.push(Ty::app(Ty::app(con("Either"), p.clone()), p.clone()));
            cases.push(Ty::app(var("f"), p.clone()));
            cases.push(Ty::io(p.clone()));
            cases.push(Ty::lua_io(TyVar { name: "s".into(), id: u32::MAX }, p.clone()));
            cases.push(Ty::list(p.clone()));
            cases.push(Ty::Tuple(vec![p.clone(), int()]));
            cases.push(Ty::arrow(p.clone(), int()));
            cases.push(Ty::arrow(int(), p.clone()));
            cases.push(Ty::arrow_m(p.clone(), p.clone(), Mult::One));
            cases.push(Ty::Forall(TyVar { name: "c".into(), id: u32::MAX }, Box::new(p.clone())));
            for q in &parts {
                cases.push(Ty::app(Ty::app(con("Either"), p.clone()), q.clone()));
                cases.push(Ty::arrow(p.clone(), q.clone()));
            }
        }
        for ty in &cases {
            // A promoted constructor is no type of kind Type; it stands
            // only as an argument.
            let printed = ty.to_string();
            let read = parsed(&printed);
            assert_eq!(ast_shape(&read), ty_shape(ty), "`{printed}` reads back as another type");
            // …and what the parser read prints, as written, to text that
            // reads back the same again.
            let rewritten = show_ast_type(&read);
            assert_eq!(
                ast_shape(&parsed(&rewritten)), ty_shape(ty),
                "`{printed}` rewritten as `{rewritten}` reads back as another type");
        }
        assert_eq!(Ty::io(Ty::io(int())).to_string(), "IO (IO Int)");
        assert_eq!(Ty::app(con("Maybe"), Ty::io(int())).to_string(), "Maybe (IO Int)");
        assert_eq!(
            Ty::arrow(
                Ty::Forall(TyVar { name: "a".into(), id: u32::MAX }, Box::new(Ty::arrow(var("a"), var("a")))),
                int()).to_string(),
            "(forall a. a -> a) -> Int");
    }
}

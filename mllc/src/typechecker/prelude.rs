//! Builtin Prelude registration: the hand-registered classes, class methods,
//! instances and primitive value schemes every module starts from. Moved out
//! of the monolithic typechecker mod.rs; `use super::*` keeps every name
//! resolution identical (continuation module, like solve.rs).
//!
//! The four-step ritual a builtin class used to require — build the method
//! types, insert the `ClassInfo`, insert an env `Scheme` per method, insert
//! `method_constraints` — is folded into [`Checker::register_builtin_class`];
//! per-type instances go through [`Checker::register_builtin_instance`]. Both
//! preserve the exact registrations the inline blocks used to make.

use super::*;

/// One method of a builtin class registration, consumed by
/// [`Checker::register_builtin_class`]:
/// `(method name, method type, env-scheme vars, per-method constraints)`.
///
/// - env-scheme vars: `Some(vars)` inserts the environment scheme
///   `forall vars. ty` under the method name. The vars are listed explicitly,
///   NOT derived from the type: their order fixes the fresh-variable
///   numbering at instantiation and therefore the variable names diagnostics
///   print. `None` skips the env insert — the name was registered
///   elsewhere (the arithmetic operators, Hashable's hidden methods).
/// - per-method constraints: the entry `method_constraints` gets for the
///   method name, as (class, constrained variable) pairs. ONE RULE for
///   every builtin class: a use of a method emits the class's own
///   constraint on the class variable (`succ` wants `Enum a`, `>>=` wants
///   `Monad m`), exactly as `register_class` synthesizes it for a source
///   class — that wanted is what the ambiguity check, the missing-context
///   check and the skolem-evidence check act on. `traverse` also
///   constrains its applicative (`Applicative f`), which is why this is a
///   list of pairs rather than a single class name. The variable is named
///   as the method's ENV SCHEME spells it (the wanted is mapped through
///   the scheme's instantiation), and the class's own constraint must
///   spell the class variable exactly as the class declares it, which is
///   how the monomorphizer tells it from a method's additional ones. Only
///   a method-less class (`Real`) registers nothing; Functor, Applicative,
///   Monad, Enum and Bounded used to register nothing too, so `print
///   (fromEnum (toEnum 65))` and `bump :: m Int -> m Int; bump x = x >>=
///   …` typechecked and the dispatch found no type (a nil call at run
///   time) — see the 2026-10 review's T10.
type BuiltinMethod = (
    &'static str,
    Ty,
    Option<Vec<TyVar>>,
    Vec<(&'static str, &'static str)>,
);

impl Checker {
    /// Insert one environment binding `name : forall vars. ty` (no quantified
    /// multiplicity variables — no builtin scheme has any).
    fn env_scheme(&mut self, name: &str, vars: Vec<TyVar>, ty: Ty) {
        self.env.insert(name.to_string(), Scheme::poly(vars, vec![], ty));
    }

    /// Register one builtin class in a single call: the `ClassInfo` (methods
    /// in declaration order; the default bodies are attached afterwards by
    /// [`Checker::register_builtin_default`]), an env scheme per method
    /// that wants one, and the per-method wanted constraints. See
    /// [`BuiltinMethod`] for the shape of each entry.
    ///
    /// `minimal` is GHC's `MINIMAL` pragma for the class (base 4.21), in
    /// conjunctive normal form: an instance must define one method of
    /// every group. It is stated here, by hand, because the builtin
    /// classes have no source declaration to carry the pragma, and it is
    /// what `check_instance` judges an instance declaration by — ONE
    /// RULE for every builtin class: an instance that gives GHC's
    /// minimal complete definition is complete here too (every other
    /// method has GHC's default, registered below), and one that gives
    /// less is warned about at the declaration, as under
    /// `-Wmissing-methods`, not at the first use. The pragma and the
    /// defaults must agree: a method outside every group has a default.
    fn register_builtin_class(
        &mut self,
        name: &str,
        type_var: &str,
        superclasses: &[&str],
        minimal: &[&[&str]],
        methods: Vec<BuiltinMethod>,
    ) {
        let mut method_list = Vec::with_capacity(methods.len());
        for (mname, ty, env_vars, constraints) in methods {
            method_list.push((mname.to_string(), ty.clone()));
            if let Some(vars) = env_vars {
                self.env_scheme(mname, vars, ty);
            }
            if !constraints.is_empty() {
                self.method_constraints.insert(
                    mname.to_string(),
                    constraints
                        .iter()
                        .map(|(class, var)| TyConstraint {
                            class_name: class.to_string(),
                            type_var: var.to_string(),
                        })
                        .collect(),
                );
            }
        }
        self.classes.insert(name.to_string(), ClassInfo {
            name: name.to_string(),
            type_var: type_var.to_string(),
            superclasses: superclasses.iter().map(|s| s.to_string()).collect(),
            methods: method_list,
            default_methods: HashMap::new(),
            minimal: minimal.iter()
                .map(|group| group.iter().map(|m| m.to_string()).collect())
                .collect(),
        });
    }

    /// The `MINIMAL` pragma of a class the Prelude declares in SOURCE
    /// (`lib/Prelude.mll`), where the source form carries no pragma: the
    /// Prelude's classes are the compiler's own, so their pragmas live
    /// here beside the builtin classes'. `None` for every other source
    /// class, which gets GHC's rule for a class without a pragma (see
    /// `register_class`).
    pub(super) fn prelude_source_class_minimal(name: &str) -> Option<Vec<Vec<String>>> {
        let groups: &[&[&str]] = match name {
            // base: `mempty = mconcat []`, `mconcat = foldr mappend mempty`,
            // `{-# MINIMAL mempty | mconcat #-}`.
            "Monoid" => &[&["mempty", "mconcat"]],
            _ => return None,
        };
        Some(groups.iter()
            .map(|group| group.iter().map(|m| m.to_string()).collect())
            .collect())
    }

    /// Attach a DEFAULT method body to a builtin class, written as mata-ll
    /// source (one function definition). Builtin classes are registered
    /// from Rust, where a method body has no natural home; the parsed
    /// clauses take exactly the path a source class's defaults take
    /// (`ClassInfo::default_methods`, consumed when an instance omits the
    /// method), so a user instance that leaves the method out gets GHC's
    /// default instead of a per-use "No instance" error. The snippet is
    /// recorded here and parsed by `install_builtin_defaults`.
    fn register_builtin_default(&mut self, class: &str, method: &str, source: &str) {
        assert!(self.classes.contains_key(class), "builtin default for unregistered class {class}");
        self.pending_builtin_defaults
            .push((class.to_string(), method.to_string(), source.to_string()));
    }

    /// Parse the recorded default method bodies and attach them to their
    /// classes. Runs once every builtin instance is registered: a snippet
    /// is written in the Prelude's scope and resolved like the Prelude
    /// source, with the claimed spellings known. A snippet is
    /// compiler-owned text: a parse failure is a compiler bug, reported as
    /// a panic with the source.
    pub(super) fn install_builtin_defaults(&mut self) {
        for (class, method, source) in std::mem::take(&mut self.pending_builtin_defaults) {
            let tokens = crate::lexer::lex(&source)
                .unwrap_or_else(|e| panic!("builtin default for {class}.{method} does not lex: {e:?}\n{source}"));
            let module = crate::parser::parse(tokens)
                .unwrap_or_else(|e| panic!("builtin default for {class}.{method} does not parse: {e:?}\n{source}"));
            // The snippet is written in the Prelude's scope: its infix
            // expressions group under the Prelude's fixities.
            let decls = crate::modules::group_baseline(&module.decls, &self.claimed)
                .unwrap_or_else(|e| panic!("builtin default for {class}.{method} does not group: {e:?}\n{source}"));
            let clauses = decls
                .into_iter()
                .find_map(|d| match d {
                    Decl::FunDef { name, clauses } if name == method => Some(clauses),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("builtin default for {class}.{method}: snippet defines no `{method}`"));
            self.classes
                .get_mut(&class)
                .unwrap_or_else(|| panic!("builtin default for unregistered class {class}"))
                .default_methods
                .insert(method, clauses);
        }
        // The pragma and the defaults agree (see `register_builtin_class`):
        // a method of a builtin class that belongs to no MINIMAL group is
        // one an instance may always omit, so it must have a default.
        for class in self.classes.values() {
            for (method, _) in &class.methods {
                assert!(
                    class.minimal.iter().any(|group| group.contains(method))
                        || class.default_methods.contains_key(method),
                    "builtin class {}: method {} is outside every MINIMAL group and has no default",
                    class.name, method
                );
            }
        }
    }

    /// Register one builtin instance: `class` at `target`, each method mapped
    /// to its runtime implementation name. `context: None` — the structural
    /// fallback rule applies (every type argument needs the class itself),
    /// which is what the Show/Eq-style builtin instances want.
    fn register_builtin_instance<M: AsRef<str>, F: AsRef<str>>(
        &mut self,
        class: &str,
        target: Ty,
        methods: &[(M, F)],
    ) {
        self.builtin_instance(class, target, methods, None);
    }

    /// Like `register_builtin_instance`, but with the EMPTY declared context
    /// (`Some(vec![])`): the instance demands nothing of the constructor's
    /// own type arguments, so the structural fallback must not apply. Used by
    /// the higher-kinded Maybe/Either instances — see the comment at the
    /// Functor registrations below.
    fn register_builtin_instance_empty_ctx<M: AsRef<str>, F: AsRef<str>>(
        &mut self,
        class: &str,
        target: Ty,
        methods: &[(M, F)],
    ) {
        self.builtin_instance(class, target, methods, Some(vec![]));
    }

    fn builtin_instance<M: AsRef<str>, F: AsRef<str>>(
        &mut self,
        class: &str,
        target: Ty,
        methods: &[(M, F)],
        context: Option<Vec<TyConstraint>>,
    ) {
        self.register_instance(InstanceInfo {
            class_name: class.to_string(),
            target_type: target,
            method_fns: methods
                .iter()
                .map(|(m, f)| (m.as_ref().to_string(), f.as_ref().to_string()))
                .collect(),
            context,
            applied: vec![],
            derived: false,
        });
    }

    pub(super) fn init_prelude(&mut self) {
        let a = TyVar { name: "a".into(), id: u32::MAX };
        let b = TyVar { name: "b".into(), id: u32::MAX };
        let c = TyVar { name: "c".into(), id: u32::MAX };
        let f = TyVar { name: "f".into(), id: u32::MAX };
        let m = TyVar { name: "m".into(), id: u32::MAX };
        let ta = Ty::Var(a.clone());
        let tb = Ty::Var(b.clone());
        let tc = Ty::Var(c.clone());
        let tf = Ty::Var(f.clone());
        let tm = Ty::Var(m.clone());

        // Only register types for builtins that are NOT provided by Prelude.mll
        // Prelude.mll provides: putStrLn, sqrt, id, const, flip,
        //   head, tail, map, filter, take, zipWith, length, reverse
        // (foldr/foldl are Foldable class methods, registered below)
        // `print` is deliberately ABSENT: Prelude.mll defines the real
        // `print :: Show a => a -> IO ()` (via show), and its registration
        // must not compete with a stale monomorphic String form here — the
        // old builtin entry was only masked by registration order.
        let entries: Vec<(&str, Vec<TyVar>, Ty)> = vec![
            ("++", vec![a.clone()], Ty::fun(&[Ty::list(ta.clone()), Ty::list(ta.clone())], Ty::list(ta.clone()))),
            ("!!", vec![a.clone()], Ty::fun(&[Ty::list(ta.clone()), Ty::Con("Int".into())], ta.clone())),
            ("$", vec![a.clone(), b.clone()], Ty::fun(&[Ty::arrow(ta.clone(), tb.clone()), ta.clone()], tb.clone())),
            (".", vec![a.clone(), b.clone(), c.clone()], Ty::fun(&[Ty::arrow(tb.clone(), tc.clone()), Ty::arrow(ta.clone(), tb.clone()), ta.clone()], tc.clone())),
            ("not", vec![], Ty::arrow(Ty::Con("Bool".into()), Ty::Con("Bool".into()))),
            ("error", vec![a.clone()], Ty::arrow(Ty::Con("String".into()), ta.clone())),
            ("undefined", vec![a.clone()], ta.clone()),
            ("otherwise", vec![], Ty::Con("Bool".into())),
            ("seq", vec![a.clone(), b.clone()], Ty::fun(&[ta.clone(), tb.clone()], tb.clone())),
            // pure/return, >>=, >> are now typeclass methods (Applicative/Monad)
            // but keep env entries so type inference sees them as polymorphic
            ("getArgs", vec![], Ty::io(Ty::list(Ty::Con("String".into())))),
            ("exit", vec![], Ty::arrow(Ty::Con("ExitValue".into()), Ty::io(Ty::Unit))),
            // Exception handling: catch Lua-level IO errors
            ("try", vec![a.clone()], Ty::arrow(
                Ty::io(ta.clone()),
                Ty::io(Ty::app(Ty::app(Ty::Con("Either".into()), Ty::Con("String".into())), ta.clone())),
            )),
            ("catch", vec![a.clone()], Ty::fun(&[
                Ty::io(ta.clone()),
                Ty::arrow(Ty::Con("String".into()), Ty::io(ta.clone())),
            ], Ty::io(ta.clone()))),
        ];
        for (name, vars, ty) in entries {
            self.env_scheme(name, vars, ty);
        }
        // HashMap operations (backed by Lua tables)
        let hm = |k: Ty, v: Ty| Ty::app(Ty::app(Ty::Con("HashMap".into()), k), v);
        let hm_kv = hm(ta.clone(), tb.clone());
        let hm_entries: Vec<(&str, Vec<TyVar>, Ty)> = vec![
            ("hmEmpty", vec![a.clone(), b.clone()], hm_kv.clone()),
            ("hmInsert", vec![a.clone(), b.clone()], Ty::fun(&[ta.clone(), tb.clone(), hm_kv.clone()], hm_kv.clone())),
            ("hmLookup", vec![a.clone(), b.clone()], Ty::fun(&[ta.clone(), hm_kv.clone()], Ty::app(Ty::Con("Maybe".into()), tb.clone()))),
            ("hmDelete", vec![a.clone(), b.clone()], Ty::fun(&[ta.clone(), hm_kv.clone()], hm_kv.clone())),
            ("hmSize", vec![a.clone(), b.clone()], Ty::arrow(hm_kv.clone(), Ty::Con("Int".into()))),
            ("hmKeys", vec![a.clone(), b.clone()], Ty::arrow(hm_kv.clone(), Ty::list(ta.clone()))),
            ("hmValues", vec![a.clone(), b.clone()], Ty::arrow(hm_kv.clone(), Ty::list(tb.clone()))),
            ("hmMember", vec![a.clone(), b.clone()], Ty::fun(&[ta.clone(), hm_kv.clone()], Ty::Con("Bool".into()))),
            ("hmFromList", vec![a.clone(), b.clone()], Ty::arrow(Ty::list(Ty::Tuple(vec![ta.clone(), tb.clone()])), hm_kv.clone())),
            ("hmToList", vec![a.clone(), b.clone()], Ty::arrow(hm_kv.clone(), Ty::list(Ty::Tuple(vec![ta.clone(), tb.clone()])))),
        ];
        for (name, vars, ty) in hm_entries {
            self.env_scheme(name, vars, ty);
        }

        // ByteString operations (backed by Lua strings as byte arrays)
        let bs = Ty::Con("ByteString".into());
        let int = Ty::Con("Int".into());
        let bool_ = Ty::Con("Bool".into());
        let bs_entries: Vec<(&str, Vec<TyVar>, Ty)> = vec![
            ("bsEmpty",     vec![], bs.clone()),
            ("bsLength",    vec![], Ty::arrow(bs.clone(), int.clone())),
            ("bsIndex",     vec![], Ty::fun(&[bs.clone(), int.clone()], int.clone())),
            ("bsSub",       vec![], Ty::fun(&[bs.clone(), int.clone(), int.clone()], bs.clone())),
            ("bsSingleton", vec![], Ty::arrow(int.clone(), bs.clone())),
            ("bsConcat",    vec![], Ty::fun(&[bs.clone(), bs.clone()], bs.clone())),
            ("bsConcatList", vec![], Ty::arrow(Ty::list(bs.clone()), bs.clone())),
            ("bsNull",      vec![], Ty::arrow(bs.clone(), bool_.clone())),
            ("bsHead",      vec![], Ty::arrow(bs.clone(), int.clone())),
            ("bsTail",      vec![], Ty::arrow(bs.clone(), bs.clone())),
            ("bsCons",      vec![], Ty::fun(&[int.clone(), bs.clone()], bs.clone())),
            ("bsSnoc",      vec![], Ty::fun(&[bs.clone(), int.clone()], bs.clone())),
            ("bsReplicate", vec![], Ty::fun(&[int.clone(), int.clone()], bs.clone())),
            ("bsPack",      vec![], Ty::arrow(Ty::list(int.clone()), bs.clone())),
            ("bsUnpack",    vec![], Ty::arrow(bs.clone(), Ty::list(int.clone()))),
            ("bsMap",       vec![], Ty::fun(&[Ty::arrow(int.clone(), int.clone()), bs.clone()], bs.clone())),
            ("bsFoldl",     vec![a.clone()], Ty::fun(&[Ty::fun(&[ta.clone(), int.clone()], ta.clone()), ta.clone(), bs.clone()], ta.clone())),
            ("bsXor",       vec![], Ty::fun(&[bs.clone(), bs.clone()], bs.clone())),
            ("bsZipWith",   vec![], Ty::fun(&[Ty::fun(&[int.clone(), int.clone()], int.clone()), bs.clone(), bs.clone()], bs.clone())),
            ("bsToString",  vec![], Ty::arrow(bs.clone(), Ty::Con("String".into()))),
            ("bsFromString", vec![], Ty::arrow(Ty::Con("String".into()), bs.clone())),
            ("bsGetU16LE",  vec![], Ty::fun(&[bs.clone(), int.clone()], int.clone())),
            ("bsGetU32LE",  vec![], Ty::fun(&[bs.clone(), int.clone()], int.clone())),
            ("bsGetI8",     vec![], Ty::fun(&[bs.clone(), int.clone()], int.clone())),
            ("bsGetI16LE",  vec![], Ty::fun(&[bs.clone(), int.clone()], int.clone())),
            ("bsPutI16LE",  vec![], Ty::arrow(int.clone(), bs.clone())),
        ];
        for (name, vars, ty) in bs_entries {
            self.env_scheme(name, vars, ty);
        }

        // `max`/`min` are Ord class methods (registered with the Ord class
        // below), like `compare` — NOT unconstrained builtins: an
        // unconstrained `forall a. a -> a -> a` lowered to math.max/min
        // typechecks at every type and then crashes at runtime on anything
        // that is not a Lua number (String, Bool, boxed Integer).
        // Arithmetic operators are the methods of the numeric classes
        // registered further below (Num for + - *, Fractional for /). Their
        // env schemes are `forall a. a -> a -> a`; the Num/Fractional class
        // constraint on `a` is attached via `method_constraints` in the
        // numeric-class registration block, exactly like `==`/`show`.
        for op in &["+", "-", "*", "/"] {
            self.env_scheme(op, vec![a.clone()], Ty::fun(&[ta.clone(), ta.clone()], ta.clone()));
        }
        // Comparison operators will be registered as Ord methods below
        for op in &["&&", "||"] {
            self.env_scheme(op, vec![], Ty::fun(&[Ty::Con("Bool".into()), Ty::Con("Bool".into())], Ty::Con("Bool".into())));
        }
        // div/mod/quot/rem are the Integral class methods (`forall a. a->a->a`,
        // constrained to Integral below). Previously monomorphic Int->Int.
        for name in &["mod", "div", "quot", "rem"] {
            self.env_scheme(name, vec![a.clone()], Ty::fun(&[ta.clone(), ta.clone()], ta.clone()));
        }
        // List functions that need lazy cons (implemented in Lua runtime)
        self.env_scheme("head", vec![a.clone()], Ty::arrow(Ty::list(ta.clone()), ta.clone()));
        self.env_scheme("tail", vec![a.clone()], Ty::arrow(Ty::list(ta.clone()), Ty::list(ta.clone())));
        self.env_scheme("map", vec![a.clone(), b.clone()], Ty::fun(&[Ty::arrow(ta.clone(), tb.clone()), Ty::list(ta.clone())], Ty::list(tb.clone())));
        self.env_scheme("filter", vec![a.clone(), b.clone()], Ty::fun(&[Ty::arrow(ta.clone(), Ty::Con("Bool".into())), Ty::list(ta.clone())], Ty::list(ta.clone())));
        self.env_scheme("take", vec![a.clone()], Ty::fun(&[Ty::Con("Int".into()), Ty::list(ta.clone())], Ty::list(ta.clone())));
        self.env_scheme("drop", vec![a.clone()], Ty::fun(&[Ty::Con("Int".into()), Ty::list(ta.clone())], Ty::list(ta.clone())));
        self.env_scheme("zipWith", vec![a.clone(), b.clone(), c.clone()], Ty::fun(&[Ty::fun(&[ta.clone(), tb.clone()], tc.clone()), Ty::list(ta.clone()), Ty::list(tb.clone())], Ty::list(tc.clone())));

        // Maybe, its constructors in the order of base's declaration
        // (`data Maybe a = Nothing | Just a`): the order a diagnostic
        // lists them in.
        self.constructors.insert("Just".into(), ConInfo { type_name: "Maybe".into(), variant_index: 2, total_variants: 2, infix: false, field_types: vec![ta.clone()], type_vars: vec![a.clone()], result_type: Ty::app(Ty::Con("Maybe".into()), ta.clone()), existential_vars: vec![], context: vec![] });
        self.constructors.insert("Nothing".into(), ConInfo { type_name: "Maybe".into(), variant_index: 1, total_variants: 2, infix: false, field_types: vec![], type_vars: vec![a.clone()], result_type: Ty::app(Ty::Con("Maybe".into()), ta.clone()), existential_vars: vec![], context: vec![] });
        self.env_scheme("Just", vec![a.clone()], Ty::arrow(ta.clone(), Ty::app(Ty::Con("Maybe".into()), ta.clone())));
        self.env_scheme("Nothing", vec![a.clone()], Ty::app(Ty::Con("Maybe".into()), ta.clone()));
        self.env.insert("True".into(), Scheme::mono(Ty::Con("Bool".into())));
        self.env.insert("False".into(), Scheme::mono(Ty::Con("Bool".into())));

        // List constructors, in the order of the report's declaration
        // (`data [a] = [] | a : [a]`).
        self.constructors.insert(":".into(), ConInfo {
            type_name: "[]".into(), variant_index: 2, total_variants: 2,
            infix: true,
            field_types: vec![ta.clone(), Ty::list(ta.clone())],
            type_vars: vec![a.clone()],
            result_type: Ty::list(ta.clone()),
            existential_vars: vec![],
            context: vec![],
        });
        self.constructors.insert("[]".into(), ConInfo {
            type_name: "[]".into(), variant_index: 1, total_variants: 2,
            infix: false,
            field_types: vec![],
            type_vars: vec![a.clone()],
            result_type: Ty::list(ta.clone()),
            existential_vars: vec![],
            context: vec![],
        });
        // (:) :: a -> [a] -> [a]
        self.env_scheme(":", vec![a.clone()], Ty::fun(&[ta.clone(), Ty::list(ta.clone())], Ty::list(ta.clone())));
        // [] :: [a]
        self.env_scheme("[]", vec![a.clone()], Ty::list(ta.clone()));

        // LuaFunction and engage
        let s = TyVar { name: "s".into(), id: u32::MAX };
        let ts = Ty::Var(s.clone());

        // LuaFunction is just an opaque Con type — the scope var is
        // attached when it appears in a type signature as LuaFunction s
        // (handled by ast_type_to_ty via type application)

        // liftIO :: IO a -> LuaIO s a
        self.env_scheme("liftIO", vec![a.clone(), s.clone()],
            Ty::arrow(Ty::io(ta.clone()), Ty::lua_io(s.clone(), ta.clone())));

        // engage :: LuaFunction s -> a
        // (the type annotation at the call site determines a)
        // At runtime, engage is the identity — the LuaFunction is
        // already a Lua function, engage just satisfies the type system.
        self.env_scheme("engage", vec![a.clone(), s.clone()],
            Ty::arrow(Ty::app(Ty::Con("LuaFunction".into()), Ty::Var(s.clone())), ta.clone()));

        // ST s a — pure mutable state monad (same runtime as IO, type-level distinction only)
        // STArray s — mutable integer array, scoped to ST s
        let st_s = |inner: Ty| Ty::app(Ty::app(Ty::Con("ST".into()), ts.clone()), inner);
        let sta_s = Ty::app(Ty::Con("STArray".into()), ts.clone());

        // runST :: (forall s. ST s a) -> a
        // Rank-2: the s is universally quantified in the argument
        self.env_scheme("runST", vec![a.clone()],
            Ty::arrow(Ty::Forall(s.clone(), Box::new(st_s(ta.clone()))), ta.clone()));
        // newSTArray :: Int -> Int -> ST s (STArray s)
        self.env_scheme("newSTArray", vec![s.clone()],
            Ty::fun(&[int.clone(), int.clone()], st_s(sta_s.clone())));
        // readSTArray :: STArray s -> Int -> ST s Int
        self.env_scheme("readSTArray", vec![s.clone()],
            Ty::fun(&[sta_s.clone(), int.clone()], st_s(int.clone())));
        // writeSTArray :: STArray s -> Int -> Int -> ST s ()
        self.env_scheme("writeSTArray", vec![s.clone()],
            Ty::fun(&[sta_s.clone(), int.clone(), int.clone()], st_s(Ty::Unit)));
        // modifySTArray :: STArray s -> Int -> (Int -> Int) -> ST s ()
        self.env_scheme("modifySTArray", vec![s.clone()],
            Ty::fun(&[sta_s.clone(), int.clone(), Ty::arrow(int.clone(), int.clone())], st_s(Ty::Unit)));
        // stArrayLength :: STArray s -> ST s Int
        self.env_scheme("stArrayLength", vec![s.clone()],
            Ty::arrow(sta_s.clone(), st_s(int.clone())));
        // newSTArrayFromList :: [Int] -> ST s (STArray s)
        self.env_scheme("newSTArrayFromList", vec![s.clone()],
            Ty::arrow(Ty::list(int.clone()), st_s(sta_s.clone())));
        // stArrayToList :: STArray s -> ST s [Int]
        self.env_scheme("stArrayToList", vec![s.clone()],
            Ty::arrow(sta_s.clone(), st_s(Ty::list(int.clone()))));

        // IORef a — plain mutable state in IO (Data.IORef). Unlike STArray
        // it is polymorphic in the element and NOT region-scoped: the ref is
        // an ordinary first-class value whose ops live in IO. Laziness is
        // GHC's: writeIORef doesn't force the value, modifyIORef stores the
        // unevaluated `f old`, modifyIORef' forces the new value to WHNF.
        let ioref = |inner: Ty| Ty::app(Ty::Con("IORef".into()), inner);
        // newIORef :: a -> IO (IORef a)
        self.env_scheme("newIORef", vec![a.clone()],
            Ty::arrow(ta.clone(), Ty::io(ioref(ta.clone()))));
        // readIORef :: IORef a -> IO a
        self.env_scheme("readIORef", vec![a.clone()],
            Ty::arrow(ioref(ta.clone()), Ty::io(ta.clone())));
        // writeIORef :: IORef a -> a -> IO ()
        self.env_scheme("writeIORef", vec![a.clone()],
            Ty::fun(&[ioref(ta.clone()), ta.clone()], Ty::io(Ty::Unit)));
        // modifyIORef :: IORef a -> (a -> a) -> IO ()
        self.env_scheme("modifyIORef", vec![a.clone()],
            Ty::fun(&[ioref(ta.clone()), Ty::arrow(ta.clone(), ta.clone())], Ty::io(Ty::Unit)));
        // modifyIORef' :: IORef a -> (a -> a) -> IO ()
        self.env_scheme("modifyIORef'", vec![a.clone()],
            Ty::fun(&[ioref(ta.clone()), Ty::arrow(ta.clone(), ta.clone())], Ty::io(Ty::Unit)));

        // -- Functor → Applicative → Monad hierarchy --

        // Type abbreviations for higher-kinded method types
        let fa = Ty::App(Box::new(tf.clone()), Box::new(ta.clone()));
        let fb = Ty::App(Box::new(tf.clone()), Box::new(tb.clone()));
        let ma = Ty::App(Box::new(tm.clone()), Box::new(ta.clone()));
        let mb = Ty::App(Box::new(tm.clone()), Box::new(tb.clone()));

        // Built-in Functor typeclass
        // fmap :: (a -> b) -> f a -> f b
        let fmap_ty = Ty::fun(&[Ty::arrow(ta.clone(), tb.clone()), fa.clone()], fb.clone());
        // (<$) :: a -> f b -> f a — GHC's second Functor method, with
        // base's default `(<$) = fmap . const`: an instance may give its
        // own (it used to be a Prelude function no instance could define).
        let replace_ty = Ty::fun(&[ta.clone(), fb.clone()], fa.clone());
        self.register_builtin_class("Functor", "f", &[], &[&["fmap"]], vec![
            ("fmap", fmap_ty.clone(), Some(vec![a.clone(), b.clone(), f.clone()]), vec![("Functor", "f")]),
            ("<$>", fmap_ty, Some(vec![a.clone(), b.clone(), f.clone()]), vec![("Functor", "f")]),
            ("<$", replace_ty, Some(vec![a.clone(), b.clone(), f.clone()]), vec![("Functor", "f")]),
        ]);
        // `<$>` is a method here (dispatch goes through the instance table)
        // where GHC has `(<$>) = fmap` as a plain function; a user instance
        // writes only `fmap`, as under GHC, and gets this default. Found by
        // the program corpus (a State monad's `f <$> m` had no instance).
        self.register_builtin_default("Functor", "<$>", "f <$> x = fmap f x");
        self.register_builtin_default("Functor", "<$", "x <$ m = fmap (\\_ -> x) m");

        // Functor instances (fmap and <$> map to same implementations).
        // Empty context, not None (see the Maybe/Either registrations
        // below): `ST s` is a partially applied constructor, and the
        // structural fallback would demand `Functor s` of the state token —
        // a rank-2 skolem under runST, which can satisfy nothing — so a
        // Foldable/Monad-generic call inside `runST (do …)` (forM_, when)
        // failed with "No instance for Monad (ST s)". Found by the program
        // corpus. IO/LuaIO take no such argument; the empty context is
        // equivalent for them.
        for tc_name in &["IO", "LuaIO", "ST"] {
            self.register_builtin_instance_empty_ctx("Functor", Ty::Con(tc_name.to_string()),
                &[("fmap", "fmap_IO"), ("<$>", "fmap_IO"), ("<$", "replace_IO")]);
        }
        self.register_builtin_instance("Functor", Ty::Con("[]".to_string()),
            &[("fmap", "map"), ("<$>", "map"), ("<$", "replace_List")]);
        for tc_name in &["Maybe", "Either"] {
            let impl_fn = format!("fmap_{}", tc_name);
            // Empty context, NOT None: a higher-kinded instance demands
            // nothing of the constructor's own type arguments, so the
            // structural fallback rule in `has_instance` (meant for
            // Show/Eq-style element checking) must not apply. Without
            // this, a wanted like `Functor (Either String)` — where the
            // class variable binds to a partially-applied constructor —
            // would wrongly require `Functor String`.
            // `<$` is the class default at each (`replace_*` in
            // lib/Prelude.mll, next to `fmap_*`).
            self.register_builtin_instance_empty_ctx("Functor", Ty::Con(tc_name.to_string()),
                &[("fmap", impl_fn.clone()), ("<$>", impl_fn), ("<$", format!("replace_{}", tc_name))]);
        }

        // Built-in Applicative typeclass (superclass: Functor)
        // pure   :: a -> f a
        // (<*>)  :: f (a -> b) -> f a -> f b
        // liftA2 :: (a -> b -> c) -> f a -> f b -> f c
        // liftA2 is a real method (as in GHC), not sugar for <$>/<*>: the
        // <$>/<*> chain routes a FUNCTION through the applicative (an
        // `f (b -> c)` intermediate), and the type-erased IO runtime cannot
        // represent an action whose result is itself a Lua function
        // (__mll_run could not tell it from an unrun action). liftA2 keeps
        // only fully-applied values in the container, so generic Applicative
        // code (traverse) works at IO too.
        let pure_ty = Ty::arrow(ta.clone(), fa.clone());
        let fab = Ty::App(Box::new(tf.clone()), Box::new(Ty::arrow(ta.clone(), tb.clone())));
        let ap_ty = Ty::fun(&[fab, fa.clone()], fb.clone());
        let fc = Ty::App(Box::new(tf.clone()), Box::new(tc.clone()));
        let lifta2_ty = Ty::fun(
            &[Ty::fun(&[ta.clone(), tb.clone()], tc.clone()), fa.clone(), fb.clone()],
            fc,
        );
        // (*>) :: f a -> f b -> f b
        // (<*) :: f a -> f b -> f a
        // The sequencing pair is part of the class, as in base (whose
        // Applicative is `pure`, `<*>`, `liftA2`, `*>`, `<*`): an instance
        // may give its own (base's IO, Maybe and list instances do), and
        // generic code reads them from the dictionary like any method.
        // Neither is in the MINIMAL formula; both default below.
        let then_ty = Ty::fun(&[fa.clone(), fb.clone()], fb.clone());
        let before_ty = Ty::fun(&[fa.clone(), fb.clone()], fa.clone());
        // list_traverse :: (a -> f b) -> [a] -> f [b] — the list instance
        // of `traverse`, selected by the applicative's type. Not a GHC
        // method: it exists so that the Traversable [] instance dispatches
        // on `f` the way only a class method can. Its default is GHC's
        // definition (`foldr` over `liftA2 (:)`), which every instance
        // keeps unless it overrides it; IO/LuaIO/ST, Maybe and Either
        // override it with an accumulating loop that continues through
        // the bind as a tail call. In those applicatives the two are the
        // same function (each step's effect, or failure, comes before the
        // rest is looked at, and the result spine is complete when the
        // traversal returns), but the right-nested `liftA2` runs the rest
        // of the list INSIDE each step and overflows the Lua stack on a
        // long list. A lazy applicative (a user Identity, the list
        // applicative) keeps the default and with it GHC's laziness.
        let list_traverse_ty = Ty::fun(
            &[Ty::arrow(ta.clone(), fb.clone()), Ty::list(ta.clone())],
            Ty::App(Box::new(tf.clone()), Box::new(Ty::list(tb.clone()))),
        );
        self.register_builtin_class("Applicative", "f", &["Functor"], &[&["pure"], &["<*>", "liftA2"]], vec![
            ("pure", pure_ty.clone(), Some(vec![a.clone(), f.clone()]), vec![("Applicative", "f")]),
            ("<*>", ap_ty, Some(vec![a.clone(), b.clone(), f.clone()]), vec![("Applicative", "f")]),
            ("liftA2", lifta2_ty, Some(vec![a.clone(), b.clone(), c.clone(), f.clone()]), vec![("Applicative", "f")]),
            ("*>", then_ty, Some(vec![a.clone(), b.clone(), f.clone()]), vec![("Applicative", "f")]),
            ("<*", before_ty, Some(vec![a.clone(), b.clone(), f.clone()]), vec![("Applicative", "f")]),
            ("list_traverse", list_traverse_ty, Some(vec![a.clone(), b.clone(), f.clone()]), vec![("Applicative", "f")]),
        ]);
        // GHC's defaults: a user instance defines `pure` and either `<*>`
        // or `liftA2` (defining neither loops, as under GHC).
        self.register_builtin_default("Applicative", "<*>", "f <*> x = liftA2 id f x");
        self.register_builtin_default("Applicative", "liftA2", "liftA2 f x y = fmap f x <*> y");
        // base's `a1 *> a2 = (id <$ a1) <*> a2` and `(<*) = liftA2 const`,
        // with `id`, `const` and `<$` (`fmap . const`) beta-reduced into
        // lambdas: a default body is checked in the instance's module, so
        // it names only class methods — never a Prelude source function
        // the program may have redefined. The same two functions, for
        // every instance.
        self.register_builtin_default("Applicative", "*>", "a1 *> a2 = fmap (\\_ -> \\y -> y) a1 <*> a2");
        self.register_builtin_default("Applicative", "<*", "a1 <* a2 = liftA2 (\\x _ -> x) a1 a2");
        self.register_builtin_default(
            "Applicative",
            "list_traverse",
            "list_traverse g xs = foldr (\\x ys -> liftA2 (\\y zs -> y : zs) (g x) ys) (pure []) xs",
        );

        // Applicative instances (empty context — see the Functor loop).
        // `*>` is base's at each: `thenIO` at IO (ST and LuaIO share the
        // runtime), `Just _ *> m2 = m2; Nothing *> _ = Nothing` at Maybe,
        // `xs *> ys = [y | _ <- xs, y <- ys]` at lists — the same function
        // as the Monad instance's `>>` (base defines `>>` as `*>` for all
        // three), so the `then_` implementations serve both methods.
        // Either takes the class default, which at Either is `then_Either`
        // as well. `<*` is the class default `liftA2 const` everywhere,
        // spelled through each instance's own `liftA2` (Prelude.mll).
        for tc_name in &["IO", "LuaIO", "ST"] {
            self.register_builtin_instance_empty_ctx("Applicative", Ty::Con(tc_name.to_string()),
                &[("pure", "pure"), ("<*>", "ap_IO"), ("liftA2", "liftA2_IO"),
                  ("*>", "then_IO"), ("<*", "before_IO"),
                  ("list_traverse", "list_traverse_IO")]);
        }
        self.register_builtin_instance("Applicative", Ty::Con("[]".to_string()),
            &[("pure", "pure_List"), ("<*>", "ap_List"), ("liftA2", "liftA2_List"),
              ("*>", "then_List"), ("<*", "before_List"),
              ("list_traverse", "list_traverse_List")]);
        self.register_builtin_instance("Applicative", Ty::Con("Maybe".to_string()),
            &[("pure", "pure_Maybe"), ("<*>", "ap_Maybe"), ("liftA2", "liftA2_Maybe"),
              ("*>", "then_Maybe"), ("<*", "before_Maybe"),
              ("list_traverse", "list_traverse_Maybe")]);
        // Empty context, not None — see the Functor Either instance.
        self.register_builtin_instance_empty_ctx("Applicative", Ty::Con("Either".to_string()),
            &[("pure", "pure_Either"), ("<*>", "ap_Either"), ("liftA2", "liftA2_Either"),
              ("*>", "then_Either"), ("<*", "before_Either"),
              ("list_traverse", "list_traverse_Either")]);

        // Built-in Monad typeclass (superclass: Applicative)
        // >>=    :: m a -> (a -> m b) -> m b
        // >>     :: m a -> m b -> m b
        // return :: a -> m a
        self.register_builtin_class("Monad", "m", &["Applicative"], &[&[">>="]], vec![
            (">>=", Ty::fun(&[ma.clone(), Ty::arrow(ta.clone(), mb.clone())], mb.clone()),
                Some(vec![a.clone(), b.clone(), m.clone()]), vec![("Monad", "m")]),
            (">>", Ty::fun(&[ma.clone(), mb.clone()], mb.clone()),
                Some(vec![a.clone(), b.clone(), m.clone()]), vec![("Monad", "m")]),
            // `return` is the Monad method with its own env scheme over
            // the Monad variable `m` (it used to borrow `pure`'s scheme,
            // spelled over `f`): the constraint a use emits must name the
            // class variable as the class declares it, or the monomorphizer
            // reads it as a constraint BEYOND the class's own and hands
            // `return` three extra dictionaries in a dictionary-passing
            // body (`method_dict_constraints`).
            ("return", Ty::arrow(ta.clone(), ma.clone()), Some(vec![a.clone(), m.clone()]), vec![("Monad", "m")]),
        ]);
        // GHC's defaults: `>>=` is the one method a user instance must write.
        self.register_builtin_default("Monad", ">>", "m >> k = m >>= \\_ -> k");
        self.register_builtin_default("Monad", "return", "return = pure");

        // Monad instances for IO, LuaIO, ST (empty context — see the Functor loop).
        for monad_name in &["IO", "LuaIO", "ST"] {
            self.register_builtin_instance_empty_ctx("Monad", Ty::Con(monad_name.to_string()),
                &[(">>=", ">>="), (">>", ">>"), ("return", "pure")]);
        }

        // The MonadFail instance of the scoped `LuaIO s` monad. The class
        // and its [], Maybe and IO instances are source declarations in
        // Prelude.mll; this one is registered here because the parser
        // spells `LuaIO` only applied (`LuaIO s a`, or the FFI form), so an
        // instance head cannot name the constructor. Empty context, like
        // the Monad instance above.
        self.register_builtin_instance_empty_ctx("MonadFail", Ty::Con("LuaIO".to_string()),
            &[("fail", "fail_LuaIO")]);

        // Monad instance for [] (lists)
        self.register_builtin_instance("Monad", Ty::Con("[]".to_string()),
            &[(">>=", "bind_List"), (">>", "then_List"), ("return", "pure_List")]);

        // Monad instance for Maybe
        self.register_builtin_instance("Monad", Ty::Con("Maybe".to_string()),
            &[(">>=", "bind_Maybe"), (">>", "then_Maybe"), ("return", "pure_Maybe")]);

        // Monad instance for Either e (GHC's base instance: Left short-
        // circuits). Empty context, not None — see the Functor Either
        // instance: the class variable binds to the partially applied
        // `Either e`, which must not demand `Monad e`.
        self.register_builtin_instance_empty_ctx("Monad", Ty::Con("Either".to_string()),
            &[(">>=", "bind_Either"), (">>", "then_Either"), ("return", "pure_Either")]);

        // Built-in Foldable typeclass: GHC's seventeen methods (base 4.22,
        // Data.Foldable), GHC's minimal complete definition `foldMap |
        // foldr`, and GHC's default for every method — so an instance may
        // define any of them, and one that gives `foldMap` alone (or `foldr`
        // alone) is complete. `length`, `sum`, `elem`, `null`, `maximum`,
        // `foldMap`, `toList` and the rest used to be Prelude functions
        // over `foldr`: an instance could not define them (`instance
        // Foldable Tree where foldMap = …` was "not a method"), and every
        // structure was folded through its list view whatever its own
        // definitions were.
        //
        // A use of a method emits the class's wanted on `t` (so a fold over
        // a type without an instance, or an ambiguous one like `Right 5`
        // with an undetermined Left type, is a compile error with the
        // annotation hint) and the method's own constraint where it has
        // one: `Monoid m` for the three monoidal folds, `Eq a` for `elem`,
        // `Ord a` for `maximum`/`minimum`, `Num a` for `sum`/`product`.
        let t = TyVar { name: "t".into(), id: u32::MAX };
        let tt = Ty::Var(t.clone());
        let ta_in_t = Ty::App(Box::new(tt.clone()), Box::new(ta.clone()));
        let tm_in_t = Ty::App(Box::new(tt.clone()), Box::new(tm.clone()));
        let foldr_ty = Ty::fun(
            &[Ty::fun(&[ta.clone(), tb.clone()], tb.clone()), tb.clone(), ta_in_t.clone()],
            tb.clone(),
        );
        let foldl_ty = Ty::fun(
            &[Ty::fun(&[tb.clone(), ta.clone()], tb.clone()), tb.clone(), ta_in_t.clone()],
            tb.clone(),
        );
        let fold_map_ty = Ty::fun(&[Ty::arrow(ta.clone(), tm.clone()), ta_in_t.clone()], tm.clone());
        let fold1_ty = Ty::fun(&[Ty::fun(&[ta.clone(), ta.clone()], ta.clone()), ta_in_t.clone()], ta.clone());
        let to_elem_ty = Ty::arrow(ta_in_t.clone(), ta.clone());
        let own = |class: &'static str, var: &'static str| vec![("Foldable", "t"), (class, var)];
        self.register_builtin_class("Foldable", "t", &[], &[&["foldMap", "foldr"]], vec![
            ("fold", Ty::arrow(tm_in_t, tm.clone()), Some(vec![m.clone(), t.clone()]), own("Monoid", "m")),
            ("foldMap", fold_map_ty.clone(), Some(vec![a.clone(), m.clone(), t.clone()]), own("Monoid", "m")),
            ("foldMap'", fold_map_ty, Some(vec![a.clone(), m.clone(), t.clone()]), own("Monoid", "m")),
            ("foldr", foldr_ty.clone(), Some(vec![a.clone(), b.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("foldr'", foldr_ty, Some(vec![a.clone(), b.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("foldl", foldl_ty.clone(), Some(vec![a.clone(), b.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("foldl'", foldl_ty, Some(vec![a.clone(), b.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("foldr1", fold1_ty.clone(), Some(vec![a.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("foldl1", fold1_ty, Some(vec![a.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("toList", Ty::arrow(ta_in_t.clone(), Ty::list(ta.clone())), Some(vec![a.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("null", Ty::arrow(ta_in_t.clone(), Ty::Con("Bool".into())), Some(vec![a.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("length", Ty::arrow(ta_in_t.clone(), Ty::Con("Int".into())), Some(vec![a.clone(), t.clone()]), vec![("Foldable", "t")]),
            ("elem", Ty::fun(&[ta.clone(), ta_in_t.clone()], Ty::Con("Bool".into())), Some(vec![a.clone(), t.clone()]), own("Eq", "a")),
            ("maximum", to_elem_ty.clone(), Some(vec![a.clone(), t.clone()]), own("Ord", "a")),
            ("minimum", to_elem_ty.clone(), Some(vec![a.clone(), t.clone()]), own("Ord", "a")),
            ("sum", to_elem_ty.clone(), Some(vec![a.clone(), t.clone()]), own("Num", "a")),
            ("product", to_elem_ty, Some(vec![a.clone(), t.clone()]), own("Num", "a")),
        ]);
        // The defaults are base's, each over the method base's default
        // calls, so an instance that defines one method changes exactly the
        // methods it changes under GHC:
        //
        //   fold = foldMap id
        //   foldMap f = foldr (mappend . f) mempty
        //   foldMap' f = foldl' (\acc a -> acc <> f a) mempty
        //   foldr f z t = appEndo (foldMap (Endo #. f) t) z
        //   foldr' f z0 = \xs -> foldl (\k x -> oneShot (\z -> z `seq` k (f x z))) id xs z0
        //   foldl f z t = appEndo (getDual (foldMap (Dual . Endo . flip f) t)) z
        //   foldl' f z0 = \xs -> foldr (\x k -> oneShot (\z -> z `seq` k (f z x))) id xs z0
        //   foldr1 f xs = fromMaybe (error "foldr1: empty structure") (foldr mf Nothing xs)
        //   foldl1 f xs = fromMaybe (error "foldl1: empty structure") (foldl mf Nothing xs)
        //   toList t = build (\c n -> foldr c n t)
        //   null = foldr (\_ _ -> False) True
        //   length = foldl' (\c _ -> c + 1) 0
        //   elem = any . (==)
        //   maximum = fromMaybe (error "maximum: empty structure") . getMax . foldMap' (Max #. Just)
        //   minimum = fromMaybe (error "minimum: empty structure") . getMin . foldMap' (Min #. Just)
        //   sum = getSum #. foldMap' Sum
        //   product = getProduct #. foldMap' Product
        //
        // `foldMap` and `foldr` are defined through each other, as in base:
        // that is what makes either one a complete definition, and an
        // instance that gives neither recurses between the two at the first
        // fold (GHC's does too; `check_instance` warns at the declaration).
        // The monoids base folds in — `Endo` (function composition), `Max`
        // and `Min` over `Maybe`, `Sum`, `Product` — are the Prelude's
        // `FoldEndo`, `FoldMax`, `FoldMin`, `FoldSum` and `FoldProduct`
        // (lib/Prelude.mll), newtypes with base's Semigroup and Monoid
        // instances: the default calls the instance's own `foldMap` or
        // `foldMap'` at that monoid, as base's does, rather than a fold of
        // the compiler's choosing. `maximum` and `minimum` therefore
        // compare with `>=` and `<=` and keep the FIRST of equal elements
        // (base's `Max`/`Min` semigroups), where the list instance's
        // `foldl1' max` keeps the last of equal maxima.
        //
        // Two defaults are base's function spelled as the fold it unfolds
        // to. `foldl` is `foldMap` at `Dual (Endo b)` — with foldMap's own
        // default over foldr this continuation-passing fold: the element's
        // function `\acc -> f acc x` is composed under the continuation
        // built from the elements to its right, so the accumulator threads
        // left to right (`f (f (f z x1) x2) x3`), and `f acc x` is handed
        // to the continuation unevaluated — as lazy as GHC's (no `seq`):
        // `foldl (\_ x -> x) z t` never looks at an earlier element.
        // `foldl'` is base's own definition over foldr: a continuation per
        // element that forces the INCOMING accumulator and hands `f acc x`
        // on, each call a tail call. So the seed is forced whenever the
        // structure is non-empty (`foldl' (\_ x -> x) undefined (Just 1)`
        // raises under GHC) and returned untouched when it is empty. The
        // application is bound with `let` and seq'd before the continuation
        // receives it rather than passed as GHC's unevaluated thunk: the
        // receiver is either the next step, whose first act is to force it,
        // or the identity, whose value the fold's caller demands to WHNF —
        // nothing can observe it unevaluated in between — and the eager
        // binding costs no thunk carrier per element. `foldr'` is the
        // mirror image over `foldl`, with base's strictness: the incoming
        // accumulator is forced, the application handed on.
        for (method, source) in [
            ("fold", "fold t = foldMap (\\x -> x) t"),
            ("foldMap", "foldMap f t = foldr (\\x acc -> mappend (f x) acc) mempty t"),
            ("foldMap'", "foldMap' f t = foldl' (\\acc a -> acc <> f a) mempty t"),
            ("foldr", "foldr f z t = appFoldEndo (foldMap (\\x -> FoldEndo (f x)) t) z"),
            ("foldr'", "foldr' f z0 t = foldl (\\k x z -> seq z (k (f x z))) (\\z -> z) t z0"),
            ("foldl", "foldl f z t = foldr (\\x k acc -> k (f acc x)) (\\acc -> acc) t z"),
            ("foldl'", "foldl' f z0 t = foldr (\\x k acc -> seq acc (let acc' = f acc x in seq acc' (k acc'))) (\\acc -> acc) t z0"),
            ("foldr1", "foldr1 f t = case foldr (\\x m -> Just (case m of { Nothing -> x; Just y -> f x y })) Nothing t of { Nothing -> error \"foldr1: empty structure\"; Just r -> r }"),
            ("foldl1", "foldl1 f t = case foldl (\\m y -> Just (case m of { Nothing -> y; Just x -> f x y })) Nothing t of { Nothing -> error \"foldl1: empty structure\"; Just r -> r }"),
            ("toList", "toList t = foldr (\\x xs -> x : xs) [] t"),
            ("null", "null t = foldr (\\_ _ -> False) True t"),
            ("length", "length t = foldl' (\\n _ -> n + 1) 0 t"),
            ("elem", "elem a t = any (\\x -> a == x) t"),
            ("maximum", "maximum t = case getFoldMax (foldMap' (\\x -> FoldMax (Just x)) t) of { Nothing -> error \"maximum: empty structure\"; Just r -> r }"),
            ("minimum", "minimum t = case getFoldMin (foldMap' (\\x -> FoldMin (Just x)) t) of { Nothing -> error \"minimum: empty structure\"; Just r -> r }"),
            ("sum", "sum t = getFoldSum (foldMap' (\\x -> FoldSum x) t)"),
            ("product", "product t = getFoldProduct (foldMap' (\\x -> FoldProduct x) t)"),
        ] {
            self.register_builtin_default("Foldable", method, source);
        }

        // The Foldable instances for [], Maybe and Either (folds over Right,
        // like GHC), for pairs and for the function-free library types are
        // ordinary `instance Foldable …` declarations in the library — the
        // kind system checks their heads against the class variable's
        // Type -> Type kind like any user instance.

        // Built-in Traversable typeclass (superclasses: Functor, Foldable):
        // GHC's four methods, minimal definition `traverse | sequenceA`.
        //   traverse  :: Applicative f => (a -> f b) -> t a -> f (t b)
        //   sequenceA :: Applicative f => t (f a) -> f (t a)
        //   mapM      :: Monad m => (a -> m b) -> t a -> m (t b)
        //   sequence  :: Monad m => t (m a) -> m (t a)
        // Each of the four carries TWO constraints — the class's own
        // (`Traversable t`) and one on its applicative or monad — which is
        // why the constraint field is a list of (class, variable) pairs.
        let tb_in_t = Ty::App(Box::new(tt.clone()), Box::new(tb.clone()));
        let traverse_ty = Ty::fun(
            &[Ty::arrow(ta.clone(), fb.clone()), ta_in_t.clone()],
            Ty::App(Box::new(tf.clone()), Box::new(tb_in_t.clone())),
        );
        let sequence_a_ty = Ty::arrow(
            Ty::App(Box::new(tt.clone()), Box::new(fa.clone())),
            Ty::App(Box::new(tf.clone()), Box::new(ta_in_t.clone())),
        );
        let map_m_ty = Ty::fun(
            &[Ty::arrow(ta.clone(), mb.clone()), ta_in_t.clone()],
            Ty::App(Box::new(tm.clone()), Box::new(tb_in_t)),
        );
        let sequence_ty = Ty::arrow(
            Ty::App(Box::new(tt.clone()), Box::new(ma.clone())),
            Ty::App(Box::new(tm.clone()), Box::new(ta_in_t)),
        );
        self.register_builtin_class("Traversable", "t", &["Functor", "Foldable"], &[&["traverse", "sequenceA"]], vec![
            ("traverse", traverse_ty, Some(vec![a.clone(), b.clone(), f.clone(), t.clone()]),
                vec![("Traversable", "t"), ("Applicative", "f")]),
            ("sequenceA", sequence_a_ty, Some(vec![a.clone(), f.clone(), t.clone()]),
                vec![("Traversable", "t"), ("Applicative", "f")]),
            ("mapM", map_m_ty, Some(vec![a.clone(), b.clone(), m.clone(), t.clone()]),
                vec![("Traversable", "t"), ("Monad", "m")]),
            ("sequence", sequence_ty, Some(vec![a.clone(), m.clone(), t.clone()]),
                vec![("Traversable", "t"), ("Monad", "m")]),
        ]);
        // base's defaults: `traverse f = sequenceA . fmap f`, `sequenceA =
        // traverse id` (each through the other: either one is a complete
        // definition), `mapM = traverse`, `sequence = sequenceA` — the
        // monadic pair at the monad's Applicative superclass.
        for (method, source) in [
            ("traverse", "traverse f t = sequenceA (fmap f t)"),
            ("sequenceA", "sequenceA t = traverse (\\x -> x) t"),
            ("mapM", "mapM f t = traverse f t"),
            ("sequence", "sequence t = sequenceA t"),
        ] {
            self.register_builtin_default("Traversable", method, source);
        }
        // Like Foldable, the Traversable instances live in the library as
        // ordinary `instance Traversable …` declarations.

        // Built-in Enum typeclass
        // succ :: a -> a
        // pred :: a -> a
        // toEnum :: Int -> a
        // fromEnum :: a -> Int
        // enumFrom :: a -> [a]
        // enumFromThen :: a -> a -> [a]
        // enumFromTo :: a -> a -> [a]
        // enumFromThenTo :: a -> a -> a -> [a]
        let succ_ty = Ty::arrow(ta.clone(), ta.clone());
        let to_enum_ty = Ty::arrow(Ty::Con("Int".into()), ta.clone());
        let from_enum_ty = Ty::arrow(ta.clone(), Ty::Con("Int".into()));
        let enum_from_ty = Ty::arrow(ta.clone(), Ty::List(Box::new(ta.clone())));
        let enum_from_then_ty = Ty::fun(&[ta.clone(), ta.clone()], Ty::List(Box::new(ta.clone())));
        let enum_from_to_ty = Ty::fun(&[ta.clone(), ta.clone()], Ty::List(Box::new(ta.clone())));
        let enum_from_then_to_ty = Ty::fun(&[ta.clone(), ta.clone(), ta.clone()], Ty::List(Box::new(ta.clone())));
        self.register_builtin_class("Enum", "a", &[], &[&["toEnum"], &["fromEnum"]], vec![
            ("succ", succ_ty.clone(), Some(vec![a.clone()]), vec![("Enum", "a")]),
            ("pred", succ_ty, Some(vec![a.clone()]), vec![("Enum", "a")]),
            ("toEnum", to_enum_ty, Some(vec![a.clone()]), vec![("Enum", "a")]),
            ("fromEnum", from_enum_ty, Some(vec![a.clone()]), vec![("Enum", "a")]),
            ("enumFrom", enum_from_ty, Some(vec![a.clone()]), vec![("Enum", "a")]),
            ("enumFromThen", enum_from_then_ty, Some(vec![a.clone()]), vec![("Enum", "a")]),
            ("enumFromTo", enum_from_to_ty, Some(vec![a.clone()]), vec![("Enum", "a")]),
            ("enumFromThenTo", enum_from_then_to_ty, Some(vec![a.clone()]), vec![("Enum", "a")]),
        ]);
        // GHC's defaults: an instance that gives `toEnum` and `fromEnum`
        // (the minimal definition) counts through Int for everything else
        // — `[x ..]` is `map toEnum [fromEnum x ..]`, unbounded above, so
        // it is `toEnum` that stops it (a derived instance bounds its
        // ranges at the last constructor instead; GHC's does the same).
        for (method, source) in [
            ("succ", "succ x = toEnum (fromEnum x + 1)"),
            ("pred", "pred x = toEnum (fromEnum x - 1)"),
            ("enumFrom", "enumFrom x = map toEnum [fromEnum x ..]"),
            ("enumFromThen", "enumFromThen x y = map toEnum [fromEnum x, fromEnum y ..]"),
            ("enumFromTo", "enumFromTo x y = map toEnum [fromEnum x .. fromEnum y]"),
            ("enumFromThenTo", "enumFromThenTo x1 x2 y = map toEnum [fromEnum x1, fromEnum x2 .. fromEnum y]"),
        ] {
            self.register_builtin_default("Enum", method, source);
        }

        // Enum instance for Int
        self.register_builtin_instance("Enum", Ty::Con("Int".to_string()), &[
            ("succ", "succ_Int"), ("pred", "pred_Int"),
            ("toEnum", "toEnum_Int"), ("fromEnum", "fromEnum_Int"),
            ("enumFrom", "enumFrom_Int"), ("enumFromThen", "enumFromThen_Int"),
            ("enumFromTo", "enumFromTo_Int"), ("enumFromThenTo", "enumFromThenTo_Int"),
        ]);
        // Enum Bool (GHC parity: `[False ..]`, `succ False`, `fromEnum
        // True`, `[minBound .. maxBound] :: [Bool]`). Bool is a builtin
        // type, not a Prelude.mll `data` declaration, so it cannot derive
        // the instance; the helpers are mata-ll source in lib/Prelude.mll
        // with the derived instance's semantics and error texts.
        self.register_builtin_instance("Enum", Ty::Con("Bool".to_string()), &[
            ("succ", "succ_Bool"), ("pred", "pred_Bool"),
            ("toEnum", "toEnum_Bool"), ("fromEnum", "fromEnum_Bool"),
            ("enumFrom", "enumFrom_Bool"), ("enumFromThen", "enumFromThen_Bool"),
            ("enumFromTo", "enumFromTo_Bool"), ("enumFromThenTo", "enumFromThenTo_Bool"),
        ]);
        // Enum () and Enum Number (GHC's `Enum ()` and `Enum Double`): the
        // helpers are mata-ll source in lib/Prelude.mll, next to Bool's,
        // with base's definitions (see the comments there). Without
        // `Enum Number`, `[1.0, 1.5 .. 3.0]` had no instance and an
        // unannotated `[1.5 .. 3]` could not default to Number (T18, Q28).
        self.register_builtin_instance("Enum", Ty::Unit, &[
            ("succ", "succ_Unit"), ("pred", "pred_Unit"),
            ("toEnum", "toEnum_Unit"), ("fromEnum", "fromEnum_Unit"),
            ("enumFrom", "enumFrom_Unit"), ("enumFromThen", "enumFromThen_Unit"),
            ("enumFromTo", "enumFromTo_Unit"), ("enumFromThenTo", "enumFromThenTo_Unit"),
        ]);
        self.register_builtin_instance("Enum", Ty::Con("Number".to_string()), &[
            ("succ", "succ_Number"), ("pred", "pred_Number"),
            ("toEnum", "toEnum_Number"), ("fromEnum", "fromEnum_Number"),
            ("enumFrom", "enumFrom_Number"), ("enumFromThen", "enumFromThen_Number"),
            ("enumFromTo", "enumFromTo_Number"), ("enumFromThenTo", "enumFromThenTo_Number"),
        ]);

        // HashMap KEY constraint (round-3 Q54): the runtime map is keyed
        // by the forced key (a scalar directly, a structural key — tuple,
        // list, Maybe — under an injective string encoding), so only types
        // with VALUE semantics at the key can be keys. A boxed Integer key
        // is a Lua table — identity semantics: lookups missed, size grew
        // per insert of "the same" key, and hashmap_keys' table.sort
        // crashed. The key-taking hm* functions carry Hashable, so an
        // Integer key is a compile-time "No instance for 'Hashable
        // Integer'". Its instances are the scalar key types here and the
        // structural shapes the solver admits (`structural_container_class`)
        // — a user instance is rejected (`check_instance`). Its two methods
        // are the key type's EVIDENCE and nothing a program can name (the
        // `__` prefix is the compiler's reserved namespace; no env scheme
        // is registered for them): `__hashKey` is the key encoder and
        // `__hashCompare` the key order, which the monomorphizer composes
        // over the elements for a structural shape exactly as Eq/Ord/Show
        // dictionaries are composed, so a Hashable-constrained body
        // compiled with dictionary passing encodes and orders a key
        // exactly as a specialized body does (see mono's `hm_op_use`).
        let hash_key_ty = Ty::arrow(ta.clone(), Ty::Con("String".to_string()));
        let hash_cmp_ty = Ty::fun(&[ta.clone(), ta.clone()], Ty::Con("Ordering".to_string()));
        self.register_builtin_class("Hashable", "a", &[], &[&["__hashKey"], &["__hashCompare"]], vec![
            ("__hashKey", hash_key_ty, None, vec![("Hashable", "a")]),
            ("__hashCompare", hash_cmp_ty, None, vec![("Hashable", "a")]),
        ]);
        for t in &["Int", "Number", "String", "Bool", "ByteString"] {
            // The scalar encoder, and the type's own `compare` (the base
            // Ord instances above): one key type, one encoder, one order.
            // Number's encoder is the scalar encoding under its own
            // identity: the dictionary-routed runtime family recognizes it
            // and takes the Number flavor of the scalar store (keys read
            // back as doubles), exactly as a specialized body at Number
            // does (mono's `hm_number_op`).
            let compare = format!("ord_compare__{}", t);
            let encoder = if *t == "Number" { "__mll_key_number" } else { "__mll_key_scalar" };
            self.register_builtin_instance("Hashable", Ty::Con(t.to_string()), &[
                ("__hashKey", encoder),
                ("__hashCompare", compare.as_str()),
            ]);
        }
        for name in &["hmInsert", "hmLookup", "hmDelete", "hmMember", "hmFromList"] {
            self.fn_contexts.insert(name.to_string(), FnContext {
                declared: vec![("Hashable".to_string(), ta.clone())],
                at_use: vec![("Hashable".to_string(), ta.clone())],
                ..FnContext::default()
            });
        }

        // Built-in Bounded typeclass
        let min_bound_ty = ta.clone();
        let max_bound_ty = ta.clone();
        self.register_builtin_class("Bounded", "a", &[], &[&["minBound"], &["maxBound"]], vec![
            ("minBound", min_bound_ty, Some(vec![a.clone()]), vec![("Bounded", "a")]),
            ("maxBound", max_bound_ty, Some(vec![a.clone()]), vec![("Bounded", "a")]),
        ]);
        // Bounded Int / Bounded Bool (GHC parity); runtime constants in
        // runtime.lua (minBound_Int is math.mininteger on 5.3+, the
        // closest double on LuaJIT).
        self.register_builtin_instance("Bounded", Ty::Con("Int".to_string()), &[
            ("minBound", "minBound_Int"), ("maxBound", "maxBound_Int"),
        ]);
        self.register_builtin_instance("Bounded", Ty::Con("Bool".to_string()), &[
            ("minBound", "minBound_Bool"), ("maxBound", "maxBound_Bool"),
        ]);
        // Bounded () (GHC: `minBound = maxBound = ()`); the tuple instances
        // (`(Bounded a, Bounded b) => Bounded (a, b)` up to the 15-tuple)
        // are ordinary instance declarations in lib/Prelude.mll.
        self.register_builtin_instance("Bounded", Ty::Unit, &[
            ("minBound", "minBound_Unit"), ("maxBound", "maxBound_Unit"),
        ]);

        // Class constraints carried by the built-in class methods (the
        // constraint field of each registration above and below, and of
        // the numeric classes further down). Each constrains the class
        // variable; a use whose variable resolves to a concrete type with
        // no instance (a function, an IO action, a type without the
        // relevant deriving) is rejected at the function boundary, one
        // nothing determines is an ambiguity, and one that is a rigid
        // signature variable needs the declared context.

        // Built-in Show typeclass: GHC's two methods `show` and `showsPrec`
        // (`showList` is not carried — it exists in base only so that
        // `[Char]` prints as a string literal, and mata-ll's String is a
        // primitive type). Each defaults through the other exactly as in
        // base, so an instance may define either one.
        let show_ty = Ty::arrow(ta.clone(), Ty::Con("String".into()));
        let shows_prec_ty = Ty::fun(
            &[Ty::Con("Int".into()), ta.clone(), Ty::Con("String".into())],
            Ty::Con("String".into()),
        );
        self.register_builtin_class("Show", "a", &[], &[&["showsPrec", "show"]], vec![
            ("show", show_ty, Some(vec![a.clone()]), vec![("Show", "a")]),
            ("showsPrec", shows_prec_ty, Some(vec![a.clone()]), vec![("Show", "a")]),
        ]);
        self.register_builtin_default("Show", "showsPrec", "showsPrec _ x s = show x <> s");
        self.register_builtin_default("Show", "show", "show x = showsPrec 0 x \"\"");

        // Built-in Read typeclass
        let read_ty = Ty::arrow(Ty::Con("String".into()), ta.clone());
        self.register_builtin_class("Read", "a", &[], &[&["read"]], vec![
            ("read", read_ty, Some(vec![a.clone()]), vec![("Read", "a")]),
        ]);
        // Read instances for base types
        for type_name in &["Int", "Integer", "Number", "Bool", "String"] {
            self.register_builtin_instance("Read", Ty::Con(type_name.to_string()),
                &[("read", format!("read_{}", type_name))]);
        }

        // Built-in Eq typeclass: GHC's two methods, each defaulting through
        // the other (`x /= y = not (x == y)`, `x == y = not (x /= y)`), so an
        // instance may define either one. `/=` used to be a free function
        // resolved through `==` in the monomorphizer; an instance defining
        // only `/=` was rejected as "not a method".
        let eq_ty = Ty::fun(&[ta.clone(), ta.clone()], Ty::Con("Bool".into()));
        self.register_builtin_class("Eq", "a", &[], &[&["==", "/="]], vec![
            ("==", eq_ty.clone(), Some(vec![a.clone()]), vec![("Eq", "a")]),
            ("/=", eq_ty, Some(vec![a.clone()]), vec![("Eq", "a")]),
        ]);
        self.register_builtin_default("Eq", "/=", "x /= y = not (x == y)");
        self.register_builtin_default("Eq", "==", "x == y = not (x /= y)");

        // Eq instances for base types. The runtime `ne_*` twins of `eq_*`
        // inline to Lua's `~=` exactly as `eq_*` inline to `==`
        // (primitive_method_lua_op); Integer's is a bignum comparison.
        for type_name in &["Int", "Integer", "Number", "String", "Bool", "ByteString"] {
            self.register_builtin_instance("Eq", Ty::Con(type_name.to_string()),
                &[("==", format!("eq_{}", type_name)), ("/=", format!("ne_{}", type_name))]);
        }
        // Eq (IORef a) — pointer identity, context-free like GHC's instance
        // (no `Eq a` demanded of the element; two refs are == iff they are
        // the same cell, whatever they hold).
        self.register_builtin_instance_empty_ctx("Eq", Ty::Con("IORef".to_string()),
            &[("==", "eq_IORef"), ("/=", "ne_IORef")]);

        // Built-in Ord typeclass (superclass: Eq)
        let cmp_ty = Ty::fun(&[ta.clone(), ta.clone()], Ty::Con("Bool".into()));
        // `compare` is an Ord method returning Ordering (defined in the prelude).
        let compare_ty = Ty::fun(&[ta.clone(), ta.clone()], Ty::Con("Ordering".into()));
        // `max`/`min` return the class type itself, not Bool.
        let sel_ty = Ty::fun(&[ta.clone(), ta.clone()], ta.clone());
        self.register_builtin_class("Ord", "a", &["Eq"], &[&["compare", "<="]], vec![
            ("<", cmp_ty.clone(), Some(vec![a.clone()]), vec![("Ord", "a")]),
            (">", cmp_ty.clone(), Some(vec![a.clone()]), vec![("Ord", "a")]),
            ("<=", cmp_ty.clone(), Some(vec![a.clone()]), vec![("Ord", "a")]),
            (">=", cmp_ty, Some(vec![a.clone()]), vec![("Ord", "a")]),
            ("compare", compare_ty, Some(vec![a.clone()]), vec![("Ord", "a")]),
            ("max", sel_ty.clone(), Some(vec![a.clone()]), vec![("Ord", "a")]),
            ("min", sel_ty, Some(vec![a.clone()]), vec![("Ord", "a")]),
        ]);
        // GHC's Ord defaults (base 4.22, GHC.Classes): an instance may give
        // `compare` alone or `<=` alone (the minimal complete definitions)
        // and every other method follows. The bodies are base's, call for
        // call: `<=` reads `compare`, and `<`, `>`, `>=`, `max` and `min`
        // read `<=` — `<` and `>=` with the operands exchanged. Which
        // method of the instance a default calls, and on which operand
        // order, is what a program sees when the instance is not a total
        // order (`compare` on a NaN is GT in both directions, so `x < y`
        // and `x >= y` answer by `compare y x`) or defines `<=` alone.
        for (method, source) in [
            ("compare", "compare x y = if x == y then EQ else if x <= y then LT else GT"),
            ("<", "x < y = not (y <= x)"),
            ("<=", "x <= y = case compare x y of { GT -> False; _ -> True }"),
            (">", "x > y = not (x <= y)"),
            (">=", "x >= y = y <= x"),
            ("max", "max x y = if x <= y then y else x"),
            ("min", "min x y = if x <= y then x else y"),
        ] {
            self.register_builtin_default("Ord", method, source);
        }

        // Ord instances for base types
        // Bool included: GHC has Ord Bool (False < True); it was missing.
        for type_name in &["Int", "Integer", "Number", "String", "ByteString", "Bool"] {
            let mut fns: Vec<(String, String)> = ["<", ">", "<=", ">="].iter()
                .map(|op| (op.to_string(), format!("ord_{}__{}", op_to_name(op), type_name)))
                .collect();
            // Every base Ord type has `compare`/`max`/`min` runtime helpers.
            for m in &["compare", "max", "min"] {
                fns.push((m.to_string(), format!("ord_{}__{}", m, type_name)));
            }
            self.register_builtin_instance("Ord", Ty::Con(type_name.to_string()), &fns);
        }

        // ===================================================================
        // Numeric class hierarchy: Num, Fractional, Real, Integral.
        // Registered built-in (like Eq/Ord) rather than as source classes,
        // because the operator methods (+ - * / div mod quot rem) must map to
        // THEMSELVES in the Int/Number instances so the monomorphizer keeps
        // them as inline InfixApp (byte-identical concrete arithmetic) — a
        // self-reference no source `instance` body can express. The named
        // methods (negate/abs/signum/fromInteger/recip/fromRational/toInteger/
        // quotRem/divMod) dispatch to small runtime helpers emitted on demand.
        // ===================================================================
        {
            let bin = Ty::fun(&[ta.clone(), ta.clone()], ta.clone());
            let un = Ty::arrow(ta.clone(), ta.clone());
            // GHC-faithful: `fromInteger :: Integer -> a` — a numeric literal is
            // an `Integer` that `fromInteger` lowers to the target Num type.
            let from_integer_ty = Ty::arrow(Ty::Con("Integer".into()), ta.clone());
            // `toInteger :: a -> Integer` (restored now that Integer exists).
            let to_integer_ty = Ty::arrow(ta.clone(), Ty::Con("Integer".into()));
            // No Rational type in mata-ll: a fractional literal is a Number
            // (f64) at the source level, so `fromRational` takes that same
            // representation. Documented as the single numeric-tower deviation.
            let from_rational_ty = Ty::arrow(Ty::Con("Number".into()), ta.clone());
            let pair = Ty::Tuple(vec![ta.clone(), ta.clone()]);
            let to_pair = Ty::fun(&[ta.clone(), ta.clone()], pair);

            // The operator methods' env schemes were registered in the
            // arithmetic block above, so they carry `None`; the named methods
            // get their `forall a` env schemes here.

            // ---- class Num a ----
            self.register_builtin_class("Num", "a", &[],
                &[&["+"], &["*"], &["abs"], &["signum"], &["fromInteger"], &["negate", "-"]], vec![
                ("+", bin.clone(), None, vec![("Num", "a")]),
                ("-", bin.clone(), None, vec![("Num", "a")]),
                ("*", bin.clone(), None, vec![("Num", "a")]),
                ("negate", un.clone(), Some(vec![a.clone()]), vec![("Num", "a")]),
                ("abs", un.clone(), Some(vec![a.clone()]), vec![("Num", "a")]),
                ("signum", un.clone(), Some(vec![a.clone()]), vec![("Num", "a")]),
                ("fromInteger", from_integer_ty, Some(vec![a.clone()]), vec![("Num", "a")]),
            ]);
            // GHC's mutual defaults: an instance gives `negate` or `-` and
            // the other follows (neither given loops at the first use of
            // either, as under GHC, which warns — so does `check_instance`).
            self.register_builtin_default("Num", "negate", "negate x = 0 - x");
            self.register_builtin_default("Num", "-", "x - y = x + negate y");
            // ---- class Num a => Fractional a ----
            self.register_builtin_class("Fractional", "a", &["Num"],
                &[&["fromRational"], &["recip", "/"]], vec![
                ("/", bin.clone(), None, vec![("Fractional", "a")]),
                ("recip", un.clone(), Some(vec![a.clone()]), vec![("Fractional", "a")]),
                ("fromRational", from_rational_ty, Some(vec![a.clone()]), vec![("Fractional", "a")]),
            ]);
            // GHC's mutual defaults: `recip` or `/`, the other follows.
            self.register_builtin_default("Fractional", "recip", "recip x = 1 / x");
            self.register_builtin_default("Fractional", "/", "x / y = x * recip y");
            // ---- class (Num a, Ord a) => Real a ----
            // GHC's `Real` has `toRational :: a -> Rational`; mata-ll has no
            // Rational, so the class is a superclass marker with no methods.
            self.register_builtin_class("Real", "a", &["Num", "Ord"], &[], vec![]);
            // ---- class (Real a, Enum a) => Integral a ----
            self.register_builtin_class("Integral", "a", &["Real", "Enum"],
                &[&["quotRem"], &["toInteger"]], vec![
                ("quot", bin.clone(), None, vec![("Integral", "a")]),
                ("rem", bin.clone(), None, vec![("Integral", "a")]),
                ("div", bin.clone(), None, vec![("Integral", "a")]),
                ("mod", bin, None, vec![("Integral", "a")]),
                ("quotRem", to_pair.clone(), Some(vec![a.clone()]), vec![("Integral", "a")]),
                ("divMod", to_pair, Some(vec![a.clone()]), vec![("Integral", "a")]),
                ("toInteger", to_integer_ty, Some(vec![a.clone()]), vec![("Integral", "a")]),
            ]);
            // GHC's defaults over `quotRem` (the minimal definition, with
            // `toInteger`): `quot`/`rem` project it, `divMod` corrects it
            // toward negative infinity when the remainder's sign disagrees
            // with the divisor's, `div`/`mod` project that. base writes the
            // projections as `where (q, _) = quotRem n d`; a `case` is the
            // same selection.
            for (method, source) in [
                ("quot", "quot n d = case quotRem n d of { (q, _) -> q }"),
                ("rem", "rem n d = case quotRem n d of { (_, r) -> r }"),
                ("div", "div n d = case divMod n d of { (q, _) -> q }"),
                ("mod", "mod n d = case divMod n d of { (_, r) -> r }"),
                ("divMod", "divMod n d = case quotRem n d of { (q, r) -> if signum r == negate (signum d) then (q - 1, r + d) else (q, r) }"),
            ] {
                self.register_builtin_default("Integral", method, source);
            }

            // ---- instances ----
            // Operators self-map (mono keeps them inline); named methods point
            // at runtime helpers. See codegen PRELUDE for the helper bodies.
            // Num Int
            self.register_builtin_instance("Num", Ty::Con("Int".to_string()),
                &[("+", "+"), ("-", "-"), ("*", "*"),
                    ("negate", "negate_Int"), ("abs", "abs_Int"),
                    ("signum", "signum_Int"), ("fromInteger", "fromInteger_Int")]);
            // Num Number
            self.register_builtin_instance("Num", Ty::Con("Number".to_string()),
                &[("+", "+"), ("-", "-"), ("*", "*"),
                    ("negate", "negate_Number"), ("abs", "abs_Number"),
                    ("signum", "signum_Number"), ("fromInteger", "fromInteger_Number")]);
            // Fractional Number (Integer is deliberately NOT Fractional, as GHC)
            self.register_builtin_instance("Fractional", Ty::Con("Number".to_string()),
                &[("/", "/"), ("recip", "recip_Number"),
                    ("fromRational", "fromRational_Number")]);
            // Real Int / Real Number (no methods; just evidence Ord+Num).
            self.register_builtin_instance::<&str, &str>("Real", Ty::Con("Int".to_string()), &[]);
            self.register_builtin_instance::<&str, &str>("Real", Ty::Con("Number".to_string()), &[]);
            // Integral Int (Number is NOT Integral, as GHC). Operators self-map
            // (mono keeps them inline); toInteger lifts to a bignum.
            self.register_builtin_instance("Integral", Ty::Con("Int".to_string()),
                &[("div", "div"), ("mod", "mod"), ("quot", "quot"), ("rem", "rem"),
                    ("quotRem", "quotRem_Int"), ("divMod", "divMod_Int"),
                    ("toInteger", "toInteger_Int")]);

            // ---- Arbitrary-precision Integer instances ----
            // Unlike Int/Number, the operators do NOT self-map: every method
            // routes to a bignum runtime helper (see codegen runtime.lua), so
            // the monomorphizer materialises them as calls rather than inline
            // Lua arithmetic.
            self.register_builtin_instance("Num", Ty::Con("Integer".to_string()),
                &[("+", "add_Integer"), ("-", "sub_Integer"), ("*", "mul_Integer"),
                    ("negate", "negate_Integer"), ("abs", "abs_Integer"),
                    ("signum", "signum_Integer"), ("fromInteger", "fromInteger_Integer")]);
            self.register_builtin_instance::<&str, &str>("Real", Ty::Con("Integer".to_string()), &[]);
            self.register_builtin_instance("Integral", Ty::Con("Integer".to_string()),
                &[("div", "div_Integer"), ("mod", "mod_Integer"),
                    ("quot", "quot_Integer"), ("rem", "rem_Integer"),
                    ("quotRem", "quotRem_Integer"), ("divMod", "divMod_Integer"),
                    ("toInteger", "toInteger_Integer")]);
            // Enum Integer: the helpers are mata-ll source in lib/Prelude.mll
            // (like Enum Int), so they dispatch through the Integer instances.
            {
                let fns: Vec<(String, String)> = ["succ", "pred", "toEnum", "fromEnum",
                        "enumFrom", "enumFromThen", "enumFromTo", "enumFromThenTo"]
                    .iter().map(|m| (m.to_string(), format!("{m}_Integer"))).collect();
                self.register_builtin_instance("Enum", Ty::Con("Integer".to_string()), &fns);
            }
        }

        // The Semigroup and Monoid CLASS declarations are now ordinary source
        // classes in lib/Prelude.mll (`class Semigroup a where (<>) :: …` and
        // `class Semigroup a => Monoid a where { mempty; mappend }`). Their
        // method env entries and their per-method class constraints —
        // including the `mempty` ambiguity check — are synthesized by
        // `register_class` exactly as for any user class, so nothing about
        // them needs to be hard-registered here anymore. Only the runtime
        // string-concatenation primitive their String instances call stays a
        // builtin (below), because Lua `..` has no source-level spelling.

        // `semigroup_String` is the runtime string-concatenation primitive
        // (Lua `..`, defined in codegen's preamble and inlined at call sites).
        // mata-ll String is opaque — unlike GHC's `[Char]` it has no `++` — so
        // this is the ONLY way to concatenate two Strings, and the Prelude's
        // `instance Semigroup String` / `instance Monoid String` bodies call
        // it by name. Registering it in the environment makes those source
        // instance bodies type-check; codegen already knows the name. (The
        // list instances use the ordinary `++` operator instead, so no such
        // primitive is exposed for lists.)
        self.env_scheme("semigroup_String", vec![],
            Ty::fun(&[Ty::Con("String".into()), Ty::Con("String".into())], Ty::Con("String".into())));
        // The linear mconcat builder (table.concat over the forced spine),
        // called by the Prelude's `instance Monoid String` mconcat override —
        // the class default `foldr mappend mempty` copies the suffix on every
        // step, O(total bytes^2) for a flat concatenation.
        self.env_scheme("string_mconcat_prim", vec![],
            Ty::fun(&[Ty::List(Box::new(Ty::Con("String".into())))], Ty::Con("String".into())));
        // The MonadFail IO/LuaIO primitives: the action that raises `user
        // error (<message>)` when run, called by the Prelude's `instance
        // MonadFail IO` / `LuaIO` bodies (the class itself is source, in
        // Prelude.mll). IO's raise has no source-level spelling that raises
        // on RUNNING rather than on forcing, which is why it is a primitive.
        self.env_scheme("fail_IO", vec![a.clone()],
            Ty::arrow(Ty::Con("String".into()), Ty::io(ta.clone())));
        let fail_scope = TyVar { name: "s".into(), id: u32::MAX };
        self.env_scheme("fail_LuaIO", vec![a.clone(), fail_scope.clone()],
            Ty::arrow(Ty::Con("String".into()), Ty::lua_io(fail_scope, ta.clone())));

        // The Semigroup/Monoid classes and their String/[a] instances all
        // live in lib/Prelude.mll now. The deliberate mata-ll divergence —
        // `<>` on a concrete list type is rejected in favour of `++` — lives
        // in the monomorphizer's dispatch (`resolve_at_type`), keyed on the
        // class name from the (now source) class registration, so it is
        // unaffected by the move. `mappend` still dispatches on lists (its
        // instance body is `xs ++ ys`), and an undetermined `mempty` is an
        // ambiguity error via the constraint `register_class` synthesizes for
        // it, exactly as for the builtin `mempty` before.

        // Show instances for base types and parameterized types. Each
        // `showsPrec_*` is the runtime's `__mll_shows_prec` over the type's
        // `show`: GHC's derived/builtin precedence rule (parenthesize a
        // negative number above precedence 6, a constructor application
        // at 11) read off the shown string — exact for every string a
        // builtin or derived show produces. (`[]`/`Maybe` here are the
        // type-erased shims; the typed path synthesizes per element type
        // in the monomorphizer, as for `show`.)
        for type_name in &["Int", "Integer", "Number", "String", "Bool", "[]", "Maybe", "ByteString"] {
            self.register_builtin_instance("Show", Ty::Con(type_name.to_string()),
                &[("show", format!("show_{}", type_name)),
                  ("showsPrec", format!("showsPrec_{}", type_name))]);
        }

        // `()` is a base type like any other and carries the GHC base
        // instances Show/Eq/Ord. It is registered separately from the loops
        // above because its instance key is the type string "()" (matching
        // `format!("{}", Ty::Unit)`) while its mangled runtime names must be
        // identifier-safe (`show_Unit`, not `show_()`). Runtime rep is nil,
        // so eq/ord are trivial (nil == nil; compare is always EQ).
        self.register_builtin_instance("Show", Ty::Unit,
            &[("show", "show_Unit"), ("showsPrec", "showsPrec_Unit")]);
        self.register_builtin_instance("Eq", Ty::Unit, &[("==", "eq_Unit"), ("/=", "ne_Unit")]);
        self.register_builtin_instance("Ord", Ty::Unit, &[
            ("<", "ord_lt__Unit"), (">", "ord_gt__Unit"),
            ("<=", "ord_le__Unit"), (">=", "ord_ge__Unit"),
            ("compare", "ord_compare__Unit"),
            ("max", "ord_max__Unit"), ("min", "ord_min__Unit")]);
    }
}

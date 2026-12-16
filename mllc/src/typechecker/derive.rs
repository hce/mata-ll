//! `deriving (...)` implementations: Show, Eq, Ord, Enum, Bounded,
//! Functor, LuaDict, and the ToJSON/FromJSON codecs. Moved verbatim out
//! of the monolithic typechecker.rs; `use super::*` keeps every name
//! resolution identical.

use super::*;

/// The name of a piece of generated `Generic` metadata — a marker type, a
/// metadata function, a conversion — for the type (and constructor, and
/// field) in `of`: the parts joined by the generated-name separator
/// (`ast::MINT`), which no type or constructor name contains, so two
/// different (type, constructor) pairs never run together into one name
/// (`A_B`/`C` and `A`/`B_C`).
fn meta_name(kind: &str, of: &[&str]) -> String {
    of.iter().fold(kind.to_string(), |name, part| minted(&name, part))
}

impl Checker {
    // --- Deriving ---

    pub(super) fn derive_instance(
        &mut self,
        class: &str,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        if let Some(kind) = self.scope_error(class) {
            self.push_error_ctx(kind, format!("data {}", type_name));
            return vec![];
        }
        let derivable = self.derivable(class);
        // The six structural derives walk every constructor's fields by
        // arity and match on the constructor's own type; a constructor with
        // existential variables or a refined (GADT) result type has neither
        // a plain arity nor an instance head that covers it — GHC rejects
        // these too ("has existentials or constraints in its type").
        if matches!(derivable, Some("Show" | "Eq" | "Ord" | "Enum" | "Bounded" | "Functor"))
            && let Some((con, why)) = self.non_vanilla_constructor(type_vars, constructors)
        {
            self.reject_derive(
                class,
                type_name,
                &format!("constructor '{}' {}", con, why),
                "a derived instance is one head `C (T a b …)` over plain fields; \
                 write the instance by hand for this type",
            );
            return vec![];
        }
        match derivable {
            Some("Show") => self.derive_show(type_name, type_vars, constructors),
            Some("Eq") => self.derive_eq(type_name, type_vars, constructors),
            Some("Ord") => self.derive_ord(type_name, type_vars, constructors),
            Some("Enum") => self.derive_enum(type_name, type_vars, constructors),
            Some("Bounded") => self.derive_bounded(type_name, type_vars, constructors),
            Some("Functor") => self.derive_functor(type_name, type_vars, constructors),
            Some("ToJSON") => self.derive_tojson(type_name, type_vars, constructors),
            Some("FromJSON") => self.derive_fromjson(type_name, type_vars, constructors),
            Some("Generic") => self.ensure_generic(type_name, type_vars, constructors),
            Some("LuaDict") => { self.derive_luadict(type_name, type_vars, constructors); vec![] }
            _ => {
                self.push_error_ctx(
                    DiagnosticKind::Other(format!("Cannot derive '{}' — only Show, Eq, Ord, Enum, Bounded, Functor, Generic, ToJSON, FromJSON and LuaDict are supported", class)),
                    format!("data {}", type_name),
                );
                vec![]
            }
        }
    }

    /// Report "Cannot derive 'class' for 'type': reason" with a `note:` —
    /// the one shape every derive's rejection takes.
    pub(super) fn reject_derive(&mut self, class: &str, type_name: &str, reason: &str, note: &str) {
        self.push_error_ctx_note(
            DiagnosticKind::Other(format!("Cannot derive '{}' for '{}': {}", class, type_name, reason)),
            format!("data {}", type_name),
            note,
        );
    }

    /// Register a derived instance. Its context starts EMPTY and is
    /// inferred in pass 4b (`infer_derived_contexts`), when the written
    /// instances a field type may resolve through are registered too:
    /// GHC's rule is that the instance wants the class at every type in
    /// `demands`, and the context is what that simplifies to through the
    /// instances — `Show a` for a field `a`, `[a]` or `Maybe a`, nothing
    /// for a field `Proxy a` whose own instance asks nothing of `a`. The
    /// inferred context is what the solver reads like a written one
    /// (`instance_context_demands`), and it becomes the declared function
    /// context (`fn_contexts`) of each method function — the record a
    /// written instance's methods get from `check_instance`, and what the
    /// monomorphizer builds the instance's dictionary form from (T2): a
    /// method that is a VALUE of a parameterized type (`minBound :: P a`)
    /// and a method that maps through a parameter (`fmap` over a field
    /// `f a`) reach their field instances through it and through nothing
    /// else.
    ///
    /// `type_name` and `demands` feed the instance's deferred checks
    /// (`DerivedObligation`): the superclass requirement every derived
    /// instance has, and the per-field requirement of the structural
    /// derives (`demands` empty for the others).
    fn register_derived_instance(
        &mut self,
        class_name: String,
        target_type: Ty,
        method_fns: HashMap<String, String>,
        type_name: &str,
        demands: Vec<DerivedDemand>,
    ) {
        let mut fns: Vec<String> = method_fns.values().cloned().collect();
        fns.sort();
        fns.dedup();
        self.derived_obligations.push(DerivedObligation {
            class: class_name.clone(),
            target: target_type.clone(),
            type_name: type_name.to_string(),
            decl_idx: self.cur_decl_idx,
            demands,
            method_fns: fns,
        });
        self.register_instance(InstanceInfo {
            class_name,
            target_type,
            method_fns,
            context: Some(vec![]),
            applied: vec![],
            derived: true,
        });
    }

    /// The registered field types of a constructor — the arity every
    /// derive walks and the types it matches on. Read from the constructor
    /// registry, NOT from the parser's `Constructor::fields`: that list is
    /// EMPTY for a GADT-syntax constructor (`Con :: a -> b -> T` keeps its
    /// whole signature in `gadt_type`, and registration decomposes it), and
    /// reading it made the derived Eq/Show/Ord of such a type ignore every
    /// field. Empty for a constructor that failed to register.
    fn derived_field_tys(&self, con: &Constructor) -> Vec<Ty> {
        let key = &con.name;
        self.constructors.get(key).map(|ci| ci.field_types.clone()).unwrap_or_default()
    }

    /// Nullary as registered (see `derived_field_tys`).
    fn derived_is_nullary(&self, con: &Constructor) -> bool {
        self.derived_field_tys(con).is_empty()
    }

    /// `conTag v` — the declaration index of `v`'s constructor as an `Int`,
    /// read in O(1) from the runtime representation (`SpecKind::ConTag`).
    /// The derived `Eq` and `Ord` of a type with two or more constructors
    /// decide every cross-constructor pair by it: H2010 §11.1 derived
    /// `Ord` orders constructors by declaration position, and GHC's
    /// derived `==` of two different constructors is `False` whatever
    /// the fields. Never built for a single-constructor type (no tag).
    fn con_tag_expr(type_name: &str, var: &str, value_ty: &Ty) -> TExpr {
        TExpr::new(
            TExprKind::SpecCall {
                original: "__mll_con_tag".to_string(),
                specialized: SpecKind::ConTag { type_name: type_name.to_string() },
                args: vec![TExpr::new(TExprKind::Var(var.to_string()), value_ty.clone())],
            },
            Ty::Con("Int".into()),
        )
    }

    /// `conTag _a OP conTag _b` at `Int` — the one comparison the enum
    /// forms of the derived `Eq`/`Ord` methods are: the monomorphizer
    /// resolves `op` at `Int` to the native Lua operator.
    fn con_tag_compare(type_name: &str, op: &str, value_ty: &Ty) -> TExpr {
        TExpr::new(
            TExprKind::InfixApp {
                op: op.into(),
                lhs: Box::new(Self::con_tag_expr(type_name, "_a", value_ty)),
                rhs: Box::new(Self::con_tag_expr(type_name, "_b", value_ty)),
            },
            Ty::Con("Bool".into()),
        )
    }

    /// The one clause of a derived method that CONSUMES a value of a type
    /// without constructors (`data Void deriving Show`), after the
    /// `leading` argument patterns: `m … !_ = error "…"`. GHC derives such
    /// a method as `m … z = case z of {}` — the argument is evaluated and
    /// there is nothing to continue with — so the method raises whatever
    /// its argument raises, and the failure spelled here is never reached
    /// by a defined value, since the type has none.
    fn empty_type_clause(leading: Vec<TPattern>, result_ty: Ty) -> TClause {
        let mut patterns = leading;
        patterns.push(TPattern::Bang(Box::new(TPattern::Wildcard)));
        TClause {
            span: None,
            patterns,
            guards: vec![],
            body: Some(TExpr::new(
                TExprKind::App(
                    Box::new(TExpr::new(TExprKind::Var("error".into()), Ty::Unit)),
                    Box::new(TExpr::new(
                        TExprKind::Lit(TLiteral::Str(crate::ast::CASE_FAILURE.as_bytes().to_vec())),
                        Ty::Con("String".into()),
                    )),
                ),
                result_ty,
            )),
            where_binds: vec![],
        }
    }

    /// The one-clause function `name _a _b = body` over two values of
    /// `value_ty`, with the caller's `derived_strict` claim.
    fn two_arg_fn(name: String, value_ty: &Ty, result_ty: Ty, body: TExpr, derived_strict: bool) -> TFunction {
        TFunction { derived_strict, ..Self::two_arg_clause_fn(name, value_ty, result_ty, body) }
    }

    /// The one-clause function `name _a _b = body` over two values of
    /// `value_ty` — the shape of every derived `Eq`/`Ord` method whose body
    /// is decided by the constructor index (`con_tag_expr`) or by the
    /// instance's own `compare`. `derived_strict` is claimed by the caller's
    /// construction: each such body forces both operands before it returns.
    fn two_arg_clause_fn(name: String, value_ty: &Ty, result_ty: Ty, body: TExpr) -> TFunction {
        TFunction {
            name,
            ty: Ty::fun(&[value_ty.clone(), value_ty.clone()], result_ty),
            clauses: vec![TClause {
                span: None,
                patterns: vec![
                    TPattern::Var("_a".into(), value_ty.clone()),
                    TPattern::Var("_b".into(), value_ty.clone()),
                ],
                guards: vec![],
                body: Some(body),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: true,
        }
    }

    /// The patterns `K _a0 … _ak` and `K _b0 … _bk` of one constructor,
    /// and per field the two bound names with the field's type — the
    /// same-constructor clause head of a derived `compare` or `<`. The
    /// fields carry their real types so the monomorphizer resolves each
    /// field's method at the field type.
    fn same_constructor_patterns(&self, con: &Constructor) -> (TPattern, TPattern, Vec<(String, String, Ty)>) {
        let field_tys = self.derived_field_tys(con);
        let fields: Vec<(String, String, Ty)> = field_tys.into_iter().enumerate()
            .map(|(k, ty)| (format!("_a{}", k), format!("_b{}", k), ty))
            .collect();
        let pat = |pick: fn(&(String, String, Ty)) -> &String| TPattern::ctor(
            con.name.clone(),
            fields.iter().map(|f| TPattern::Var(pick(f).clone(), f.2.clone())).collect(),
        );
        (pat(|f| &f.0), pat(|f| &f.1), fields)
    }

    /// `compare a b` at field type `fty` — the field type's own `compare`.
    fn field_compare(a: &str, b: &str, fty: &Ty) -> TExpr {
        let ordering_ty = Ty::Con("Ordering".into());
        Self::method_call("compare", a, b, fty, ordering_ty)
    }

    /// The class method `method` applied to the variables `a` and `b` of
    /// type `fty`, yielding `result_ty`: an operator as the infix node the
    /// monomorphizer resolves (to the native Lua operator at a primitive
    /// type), a named method as an application.
    fn method_call(method: &str, a: &str, b: &str, fty: &Ty, result_ty: Ty) -> TExpr {
        let var = |n: &str| TExpr::new(TExprKind::Var(n.to_string()), fty.clone());
        if method.chars().all(|c| !c.is_alphanumeric()) {
            return TExpr::new(
                TExprKind::InfixApp { op: method.into(), lhs: Box::new(var(a)), rhs: Box::new(var(b)) },
                result_ty,
            );
        }
        let method_ty = Ty::fun(&[fty.clone(), fty.clone()], result_ty.clone());
        let partial_ty = Ty::fun(std::slice::from_ref(fty), result_ty.clone());
        TExpr::new(
            TExprKind::App(
                Box::new(TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(TExprKind::Var(method.into()), method_ty)),
                        Box::new(var(a)),
                    ),
                    partial_ty,
                )),
                Box::new(var(b)),
            ),
            result_ty,
        )
    }

    /// The constructor and wrapped type of `type_name` when it is a
    /// newtype, for the derives that GHC never generates for one: `Eq` and
    /// `Ord` of a newtype are the wrapped type's instance, coerced.
    fn newtype_field<'c>(&self, type_name: &str, constructors: &'c [Constructor]) -> Option<(&'c Constructor, Ty)> {
        if !self.newtype_types.contains(type_name) {
            return None;
        }
        let [con] = constructors else { return None };
        let [fty] = &self.derived_field_tys(con)[..] else { return None };
        Some((con, fty.clone()))
    }

    /// One method of a newtype's derived `Eq` or `Ord`:
    /// `m (N a) (N b) = m a b`, and `N (m a b)` for `max`/`min`.
    ///
    /// GHC derives `Eq` and `Ord` (with `Ix` and `Bounded`) of a newtype
    /// by coercing the wrapped type's instance, with or without
    /// GeneralizedNewtypeDeriving — in Haskell 2010 mode too — so every
    /// method of the newtype's instance IS the wrapped type's method: a
    /// written `/=`, `<` or `max` of the wrapped type is the newtype's,
    /// where the one-constructor rules would build `/=` from `==`, `<=`
    /// from `<` and `max` from `<=`. The two differ exactly where the
    /// wrapped instance's methods disagree with each other (a `Number` at
    /// NaN: `max nan 1` is NaN by `<=`, 1.0 by `not (1 < nan)`).
    ///
    /// Matching a newtype constructor evaluates nothing, so the method is
    /// as strict as the wrapped type's and claims nothing itself.
    fn newtype_method(
        mangled: String,
        method: &str,
        con: &Constructor,
        fty: &Ty,
        value_ty: &Ty,
        result: NewtypeResult,
    ) -> TFunction {
        let pat = |n: &str| TPattern::ctor(con.name.clone(), vec![TPattern::Var(n.into(), fty.clone())]);
        let (result_ty, body) = match result {
            NewtypeResult::Plain(ty) => (ty.clone(), Self::method_call(method, "_a0", "_b0", fty, ty)),
            NewtypeResult::Wrapped => (
                value_ty.clone(),
                TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(
                            TExprKind::Con(con.name.clone()),
                            Ty::arrow(fty.clone(), value_ty.clone()),
                        )),
                        Box::new(Self::method_call(method, "_a0", "_b0", fty, fty.clone())),
                    ),
                    value_ty.clone(),
                ),
            ),
        };
        TFunction {
            name: mangled,
            ty: Ty::fun(&[value_ty.clone(), value_ty.clone()], result_ty),
            clauses: vec![TClause {
                span: None,
                patterns: vec![pat("_a0"), pat("_b0")],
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

    /// Every field a structural derive walks, as the requirement it makes
    /// of the field's type — the derived class at that type (GHC: "arising
    /// from the first field of 'P' (type 'A')"), see `DerivedObligation`.
    fn derived_field_demands(&self, constructors: &[Constructor]) -> Vec<DerivedDemand> {
        constructors.iter()
            .flat_map(|c| self.derived_field_tys(c).into_iter().map(move |t| DerivedDemand {
                con: c.name.clone(),
                field_ty: t.clone(),
                at: t,
            }))
            .collect()
    }

    /// The first constructor a structural derive cannot cover, with the
    /// reason: one with existential variables or a context, or one whose result type is
    /// not the data type applied to its own distinct parameters (a GADT
    /// refinement such as `IntE :: Int -> Expr Int`).
    fn non_vanilla_constructor(
        &self,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Option<(String, &'static str)> {
        for con in constructors {
            let key = &con.name;
            let Some(ci) = self.constructors.get(key) else { continue };
            if !ci.existential_vars.is_empty() {
                return Some((con.name.clone(), "has existential type variables"));
            }
            // A constructor with a context holds a dictionary no derived
            // instance head accounts for (GHC: "Constructor … has
            // existentials or constraints in its type").
            if !ci.context.is_empty() {
                return Some((con.name.clone(), "has constraints in its type"));
            }
            // Peel `T a b …` into its argument list.
            let mut args = Vec::new();
            let mut t = &ci.result_type;
            while let Ty::App(f, a) = t {
                args.push(a.as_ref());
                t = f;
            }
            args.reverse();
            let plain = args.len() == type_vars.len()
                && args.iter().all(|a| matches!(a, Ty::Var(_)))
                && {
                    let mut seen = HashSet::new();
                    args.iter().all(|a| match a { Ty::Var(v) => seen.insert(&v.name), _ => false })
                };
            if !plain {
                return Some((con.name.clone(), "refines the result type (a GADT constructor)"));
            }
        }
        None
    }

    /// `LuaDict` is an intrinsic deriving: it generates no instance methods but
    /// changes the runtime layout so the value is a Lua table keyed by field
    /// name (`{width = …}`) instead of a positional array. That representation
    /// only makes sense for a single record constructor whose fields all have
    /// names to use as keys, so we validate that here and reject anything else
    /// with an explanation of *why* rather than a bare "cannot derive".
    pub(super) fn derive_luadict(&mut self, type_name: &str, type_vars: &[String], constructors: &[Constructor]) {
        let reject = |checker: &mut Self, reason: String, note: &str| {
            checker.reject_derive("LuaDict", type_name, &reason, note);
        };

        // Existential and result-refining constructors are rejected up
        // front, for EVERY shape, through the registry-backed predicate the
        // structural derives use. A VANILLA GADT-syntax constructor passes:
        // the shape tests below are registry-driven where layout depends on
        // arity (`derived_is_nullary`), so an all-nullary GADT-syntax sum
        // registers as a string enum exactly like its Haskell-98 spelling,
        // and a fielded one falls to the record-syntax rejection (GADT
        // syntax declares no field names to key the table by).
        if let Some((con_name, why)) = self.non_vanilla_constructor(type_vars, constructors) {
            reject(self,
                format!("constructor '{}' {}", con_name, why),
                "LuaDict keys the table by record field name, which existential and result-refining constructors do not provide.");
            return;
        }

        // Shape 1: an all-nullary sum type (every constructor has zero fields).
        // Its runtime value at the Lua boundary is the constructor's string tag
        // — the `as "tag"` rename when present, the constructor name otherwise —
        // rather than a positional integer, so a Lua host reads and writes it as
        // a plain string. A single nullary constructor (`data T = T`) is the
        // degenerate one-variant case. Ordering (`Ord`/`Enum`/`Bounded`) still
        // follows declaration order; the tag is boundary-only.
        // Nullary AS REGISTERED (derived_is_nullary), not as parsed.
        // A type without constructors has nothing to lay out: LuaDict
        // names the Lua form of each constructor — one string per nullary
        // constructor, one table for a record — and no value of this type
        // can cross the boundary in either direction (a host string would
        // have no constructor to become). "Every constructor is nullary"
        // holds of it vacuously, which registered it as a string enum
        // with no strings (Q103); refused like its Generic and JSON
        // derives.
        if constructors.is_empty() {
            reject(self,
                "a type with no constructors has no Lua form".to_string(),
                "LuaDict gives each constructor its form at the Lua boundary (a string for a nullary constructor, a table keyed by field name for a record), and this type has none: no value of it can be passed to the host or received from it. LuaDict is a mata-ll deriving with no GHC counterpart.");
            return;
        }
        let all_nullary = constructors.iter().all(|c| self.derived_is_nullary(c));
        if all_nullary {
            // The effective tags become the wire values, so — exactly like the
            // record field keys below — each must be a non-empty string and no
            // two may collide, else two constructors would be indistinguishable
            // at the Lua boundary.
            let mut seen: HashMap<String, &str> = HashMap::new();
            for con in constructors {
                let tag = self.con_tag(con);
                if tag.is_empty() {
                    reject(self,
                        format!("constructor '{}' renames its Lua tag to the empty string", con.name),
                        "the constructor becomes a string at the Lua boundary, and an empty tag names nothing a Lua host could tell apart; give `as` a non-empty string.");
                    return;
                }
                if let Some(prev) = seen.insert(tag.clone(), &con.name) {
                    reject(self,
                        format!("constructors '{}' and '{}' both map to the Lua tag \"{}\"", prev, con.name, tag),
                        "each constructor becomes one string at the Lua boundary, so two sharing a tag would be indistinguishable there; rename one with `as \"otherTag\"`.");
                    return;
                }
            }
            self.luadict_types.insert(type_name.to_string());
            return;
        }

        // Shape 2: a single record constructor laid out as a name-keyed table.
        // Reaching here means the type is neither all-nullary nor a single
        // constructor: it has multiple constructors and at least one has fields.
        if constructors.len() != 1 {
            reject(self,
                format!("LuaDict needs one constructor (a record) or an all-nullary sum type, but '{}' has multiple constructors and at least one has fields", type_name),
                "a name-keyed Lua table needs a single record constructor to key by field name; a string enum needs every constructor to be nullary — a multi-constructor type with fields has no single Lua representation.");
            return;
        }

        // (GADT/existential shapes were rejected up front, for every arm.)
        let con = &constructors[0];
        match &con.fields {
            ConstructorFields::Named(fields) if !fields.is_empty() => {
                // Validate the *effective* Lua keys (the `as "key"` rename when
                // present, the field name otherwise): each must be a non-empty
                // string, and no two fields may share one — they become the keys
                // of a single Lua table.
                let mut seen: HashMap<String, &str> = HashMap::new();
                for field in fields {
                    let key = self.field_key(field);
                    if key.is_empty() {
                        reject(self,
                            format!("field '{}' renames its Lua key to the empty string", field.name),
                            "the field name becomes a key in the runtime Lua table, and an empty key names nothing a Lua host could sensibly read; give `as` a non-empty string.");
                        return;
                    }
                    if let Some(prev) = seen.insert(key.clone(), &field.name) {
                        reject(self,
                            format!("fields '{}' and '{}' both map to the Lua key \"{}\"", prev, field.name, key),
                            "each record field becomes one key in the runtime Lua table, so two fields sharing a key would silently overwrite each other; rename one with `as \"otherKey\"`.");
                        return;
                    }
                }
                self.luadict_types.insert(type_name.to_string());
                let keys: Vec<String> = fields.iter().map(|f| self.field_key(f)).collect();
                self.luadict_record_keys.insert(type_name.to_string(), keys);
            }
            ConstructorFields::Named(_) => {
                reject(self,
                    format!("constructor '{}' has no fields", con.name),
                    "LuaDict maps record fields to Lua table keys; there is nothing to key on an empty record.");
            }
            ConstructorFields::Positional(_) => {
                reject(self,
                    format!("constructor '{}' uses positional fields", con.name),
                    "LuaDict keys the Lua table by field name, so it requires record syntax: `data … = … { field :: T, … }`.");
            }
        }
    }

    /// How a derived `Show` writes constructor `con` (Haskell 2010 §11.4):
    /// between its two fields when the DECLARATION wrote it there — `a :+:
    /// b`, ``Int `Tag` String`` — and in front of them otherwise, a
    /// symbolic name in parentheses (`(:+:) 1 2`, `(:+) {re = 1, im = 2}`).
    /// A constructor of a GADT-style declaration has no infix declaration
    /// form; GHC counts it as declared infix when it is an operator of two
    /// arguments with a fixity declaration, and so does this.
    fn show_form(&self, con: &Constructor) -> ShowForm {
        let name = self.source_name(&con.name);
        let symbolic = name.starts_with(':');
        let positional = matches!(con.fields, ConstructorFields::Positional(_));
        let infix = con.declared_infix
            || (con.gadt_type.is_some()
                && symbolic
                && con.fixity.is_some()
                && self.derived_field_tys(con).len() == 2);
        if infix && positional {
            let (_, prec) = con.operator_fixity();
            let op = if symbolic { name.to_string() } else { format!("`{name}`") };
            ShowForm::Infix { op, prec: prec as i64 }
        } else if symbolic {
            ShowForm::Prefix { name: format!("({name})"), symbolic: true }
        } else {
            ShowForm::Prefix { name: name.to_string(), symbolic: false }
        }
    }

    /// Generate `show` for a data type.
    /// For each constructor, generates a clause that produces "Constructor field1 field2 ...".
    pub(super) fn derive_show(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        let (_, result_type) = Self::data_result_type(type_name, type_vars);

        let mangled = minted("show", type_name);
        let fn_ty = Ty::arrow(result_type.clone(), Ty::Con("String".into()));

        let mut clauses = Vec::new();
        if constructors.is_empty() {
            // `data Void deriving Show`: GHC's `showsPrec _ z = case z of {}`.
            clauses.push(Self::empty_type_clause(vec![], Ty::Con("String".into())));
        }
        for con in constructors {
            // TIR references use the constructor's canonical name; the
            // *displayed* name is the source name the user wrote.
            let con_key = con.name.clone();
            let field_tys = self.derived_field_tys(con);
            let field_count = field_tys.len();

            // Build patterns: Con p0 p1 p2 ...
            let param_names: Vec<String> = (0..field_count)
                .map(|i| format!("_s{}", i))
                .collect();

            let patterns = vec![
                TPattern::ctor(con_key, param_names.iter().enumerate().map(|(i, n)| {
                    let ty = field_tys.get(i).cloned().unwrap_or(Ty::Unit);
                    TPattern::Var(n.clone(), ty)
                }).collect())
            ];

            let str_ty = Ty::Con("String".into());
            let lit = |s: &str| TExpr::new(
                TExprKind::Lit(TLiteral::Str(s.as_bytes().to_vec())),
                Ty::Con("String".into()),
            );
            let concat = |lhs: TExpr, rhs: TExpr| TExpr::new(
                TExprKind::InfixApp {
                    op: "<>".into(),
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                Ty::Con("String".into()),
            );
            // show field_i — precedence depends on the syntax (see below).
            let show_field = |i: usize, pname: &String, prec: Option<i64>| {
                let field_ty = field_tys.get(i).cloned().unwrap_or(Ty::Unit);
                let Some(prec) = prec else {
                    // A record field's value is shown at precedence 0:
                    // `show`, which every lawful instance's `showsPrec 0`
                    // equals (GHC's derived code calls showsPrec 0 there).
                    return TExpr::new(
                        TExprKind::App(
                            Box::new(TExpr::new(
                                TExprKind::Var("show".into()),
                                Ty::arrow(field_ty.clone(), Ty::Con("String".into())),
                            )),
                            Box::new(TExpr::new(TExprKind::Var(pname.clone()), field_ty)),
                        ),
                        Ty::Con("String".into()),
                    );
                };
                // showsPrec p field_i "" — GHC's derived Show shows a
                // positional field at argument precedence (11), and each
                // operand of an infix constructor one above the
                // constructor's own precedence, through the
                // field type's OWN showsPrec: a builtin/derived instance
                // parenthesizes a constructor application or a negative
                // number, a hand-written showsPrec decides for itself, and
                // a hand-written show-only instance is never parenthesized
                // (its showsPrec is the precedence-ignoring default).
                TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(
                            TExprKind::App(
                                Box::new(TExpr::new(
                                    TExprKind::App(
                                        Box::new(TExpr::new(
                                            TExprKind::Var("showsPrec".into()),
                                            Ty::fun(
                                                &[Ty::Con("Int".into()), field_ty.clone(), str_ty.clone()],
                                                str_ty.clone(),
                                            ),
                                        )),
                                        Box::new(TExpr::new(
                                            TExprKind::Lit(TLiteral::Integer(prec)),
                                            Ty::Con("Int".into()),
                                        )),
                                    ),
                                    Ty::fun(&[field_ty.clone(), str_ty.clone()], str_ty.clone()),
                                )),
                                Box::new(TExpr::new(TExprKind::Var(pname.clone()), field_ty)),
                            ),
                            Ty::arrow(str_ty.clone(), str_ty.clone()),
                        )),
                        Box::new(TExpr::new(TExprKind::Lit(TLiteral::Str(Vec::new())), str_ty.clone())),
                    ),
                    Ty::Con("String".into()),
                )
            };

            let named_fields: Option<Vec<String>> = match &con.fields {
                ConstructorFields::Named(fs) if !fs.is_empty() =>
                    Some(fs.iter().map(|f| self.source_name(&f.name).to_string()).collect()),
                _ => None,
            };

            let form = self.show_form(con);
            let body = match (named_fields, &form) {
                // Record syntax shows as GHC does: `Con {f1 = v1, f2 = v2}`,
                // with ", " between fields and each value at precedence 0
                // (never parenthesized — `P {px = -1}` has no inner parens).
                (Some(fnames), ShowForm::Prefix { name, .. }) => {
                    let mut body = lit(&format!("{name} {{"));
                    for (i, (pname, fname)) in
                        param_names.iter().zip(fnames.iter()).enumerate()
                    {
                        if i > 0 {
                            body = concat(body, lit(", "));
                        }
                        body = concat(body, lit(&format!("{} = ", fname)));
                        body = concat(body, show_field(i, pname, None));
                    }
                    concat(body, lit("}"))
                }
                // Infix: `showsPrec (p+1) l . showString " :+: " . showsPrec
                // (p+1) r` — BOTH operands one above the constructor's
                // precedence, whatever its associativity (H2010 §11.4:
                // "associativity is not used"), so an `infixr 5 :&` chain
                // prints `1 :& ("x" :& True)`.
                (_, ShowForm::Infix { op, prec }) => {
                    let lhs = show_field(0, &param_names[0], Some(prec + 1));
                    let rhs = show_field(1, &param_names[1], Some(prec + 1));
                    concat(concat(lhs, lit(&format!(" {op} "))), rhs)
                }
                // Positional: "ConName" ++ " " ++ show p0 ++ " " ++ show p1 …
                // with each field at argument precedence (showsPrec 11).
                (_, ShowForm::Prefix { name, .. }) => {
                    let mut body = lit(name);
                    for (i, pname) in param_names.iter().enumerate() {
                        body = concat(body, lit(" "));
                        body = concat(body, show_field(i, pname, Some(11)));
                    }
                    body
                }
            };

            clauses.push(TClause {
                span: None,
                patterns,
                guards: vec![],
                body: Some(body),
                where_binds: vec![],
            });
        }

        // showsPrec_T d x s = __mll_shows_prec d (show x) s — GHC's derived
        // showsPrec (parenthesize a non-nullary constructor application at
        // precedence 11), decided by the runtime rule on the shown string:
        // a derived show yields "Con" for a nullary constructor and
        // "Con …"/"Con {…}" otherwise, which is exactly what the rule
        // reads. `show x` resolves to this type's own show at the concrete
        // argument types (mono specializes the instance method per use).
        //
        // The rule reads a constructor application off a leading capital
        // letter, so it cannot read what a constructor OPERATOR shows as —
        // `1 :& True`, ``3 `Tag` "t"``, `(:+) 1 2` — and the precedence an
        // infix constructor is parenthesized above is its own fixity's, not
        // 10. A type with such constructors decides those by constructor:
        //
        //   showsPrec d x s = case x of
        //     _ :+: _ -> if d > p then "(" <> show x <> ")" <> s else show x <> s
        //     …
        //     _       -> __mll_shows_prec d (show x) s
        //
        // with `p` the constructor's precedence for one shown infix (GHC:
        // `showParen (d > p)`) and 10 for a symbolic one shown prefix
        // (`showParen (d >= 11)`); the constructors the rule does read
        // keep it, in the last alternative.
        let operator_cons: Vec<(&Constructor, i64)> = constructors.iter()
            .filter_map(|con| match self.show_form(con) {
                ShowForm::Infix { prec, .. } => Some((con, prec)),
                ShowForm::Prefix { symbolic: true, .. } if !self.derived_is_nullary(con) => {
                    Some((con, 10))
                }
                ShowForm::Prefix { .. } => None,
            })
            .collect();
        let str_ty = Ty::Con("String".into());
        let int_ty = Ty::Con("Int".into());
        let shows_prec_mangled = minted("showsPrec", type_name);
        let shows_prec_ty = Ty::fun(&[int_ty.clone(), result_type.clone(), str_ty.clone()], str_ty.clone());
        let app = |f: TExpr, a: TExpr, t: Ty| TExpr::new(TExprKind::App(Box::new(f), Box::new(a)), t);
        let shown = app(
            TExpr::new(TExprKind::Var("show".into()), Ty::arrow(result_type.clone(), str_ty.clone())),
            TExpr::new(TExprKind::Var("_x".into()), result_type.clone()),
            str_ty.clone(),
        );
        let by_rule = app(
            app(
                app(
                    TExpr::new(
                        TExprKind::Var("__mll_shows_prec".into()),
                        Ty::fun(&[int_ty.clone(), str_ty.clone(), str_ty.clone()], str_ty.clone()),
                    ),
                    TExpr::new(TExprKind::Var("_d".into()), int_ty.clone()),
                    Ty::fun(&[str_ty.clone(), str_ty.clone()], str_ty.clone()),
                ),
                shown.clone(),
                Ty::arrow(str_ty.clone(), str_ty.clone()),
            ),
            TExpr::new(TExprKind::Var("_s".into()), str_ty.clone()),
            str_ty.clone(),
        );
        let shows_prec_body = if operator_cons.is_empty() {
            by_rule
        } else {
            let lit = |s: &str| TExpr::new(
                TExprKind::Lit(TLiteral::Str(s.as_bytes().to_vec())),
                str_ty.clone(),
            );
            let concat = |lhs: TExpr, rhs: TExpr| TExpr::new(
                TExprKind::InfixApp { op: "<>".into(), lhs: Box::new(lhs), rhs: Box::new(rhs) },
                str_ty.clone(),
            );
            let tail = || TExpr::new(TExprKind::Var("_s".into()), str_ty.clone());
            let mut branches: Vec<TCaseBranch> = operator_cons.iter().map(|(con, prec)| {
                let above = TExpr::new(
                    TExprKind::InfixApp {
                        op: ">".into(),
                        lhs: Box::new(TExpr::new(TExprKind::Var("_d".into()), int_ty.clone())),
                        rhs: Box::new(TExpr::new(
                            TExprKind::Lit(TLiteral::Integer(*prec)),
                            int_ty.clone(),
                        )),
                    },
                    Ty::Con("Bool".into()),
                );
                let parenthesized =
                    concat(concat(concat(lit("("), shown.clone()), lit(")")), tail());
                let bare = concat(shown.clone(), tail());
                TCaseBranch {
                    pattern: TPattern::ctor(
                        con.name.clone(),
                        self.derived_field_tys(con).iter().map(|_| TPattern::Wildcard).collect(),
                    ),
                    guards: vec![],
                    body: Some(TExpr::new(
                        TExprKind::If {
                            cond: Box::new(above),
                            then_branch: Box::new(parenthesized),
                            else_branch: Box::new(bare),
                        },
                        str_ty.clone(),
                    )),
                }
            }).collect();
            if operator_cons.len() < constructors.len() {
                branches.push(TCaseBranch {
                    pattern: TPattern::Wildcard,
                    guards: vec![],
                    body: Some(by_rule),
                });
            }
            TExpr::new(
                TExprKind::Case {
                    scrutinee: Box::new(TExpr::new(TExprKind::Var("_x".into()), result_type.clone())),
                    branches,
                },
                str_ty.clone(),
            )
        };
        let shows_prec_fn = TFunction {
            name: shows_prec_mangled.clone(),
            ty: shows_prec_ty,
            clauses: vec![TClause {
                span: None,
                patterns: vec![
                    TPattern::Var("_d".into(), int_ty),
                    TPattern::Var("_x".into(), result_type.clone()),
                    TPattern::Var("_s".into(), str_ty.clone()),
                ],
                guards: vec![],
                body: Some(shows_prec_body),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            // No claim: the value is shown and the tail concatenated on
            // every path, but the precedence is read only where a
            // parenthesis could be written — GHC's `showsPrec d Red` has
            // no `showParen` and never looks at `d` — so the analysis
            // reads the row off the body (the runtime rule's own row, and
            // the `d > p` of an operator constructor's alternative).
            derived_strict: false,
        };

        // Register the instance
        let mut method_fns = HashMap::new();
        method_fns.insert("show".to_string(), mangled.clone());
        method_fns.insert("showsPrec".to_string(), shows_prec_mangled);
        self.register_derived_instance("Show".to_string(), result_type.clone(), method_fns, type_name, self.derived_field_demands(constructors));

        vec![TFunction {
            name: mangled,
            ty: fn_ty,
            clauses,
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        }, shows_prec_fn]
    }

    /// Generate `==` for a data type.
    /// Two values are equal if they have the same constructor and all fields are equal.
    pub(super) fn derive_eq(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        let (_, result_type) = Self::data_result_type(type_name, type_vars);

        let mangled = minted("eq", type_name);
        let fn_ty = Ty::fun(&[result_type.clone(), result_type.clone()], Ty::Con("Bool".into()));

        if let Some((con, fty)) = self.newtype_field(type_name, constructors) {
            // A newtype's Eq is the wrapped type's Eq (see
            // `newtype_method`): `==` and `/=`, each the field's own.
            let ne_mangled = minted("ne", type_name);
            let bool_ty = Ty::Con("Bool".into());
            let functions = vec![
                Self::newtype_method(mangled.clone(), "==", con, &fty, &result_type, NewtypeResult::Plain(bool_ty.clone())),
                Self::newtype_method(ne_mangled.clone(), "/=", con, &fty, &result_type, NewtypeResult::Plain(bool_ty)),
            ];
            let mut method_fns = HashMap::new();
            method_fns.insert("==".to_string(), mangled);
            method_fns.insert("/=".to_string(), ne_mangled);
            self.register_derived_instance("Eq".to_string(), result_type, method_fns, type_name, self.derived_field_demands(constructors));
            return functions;
        }

        let mut clauses = Vec::new();

        // An enumeration of two or more constructors: there are no fields
        // to compare, so two values are equal exactly when their
        // constructors are — ONE clause, `conTag _a == conTag _b`, in
        // place of a clause per constructor (`K_i == K_i`) walked
        // linearly at every call. A one-constructor enum (`data U = U`)
        // has no tag to read and takes the structural form below.
        let is_enum = constructors.iter().all(|c| self.derived_is_nullary(c));
        let structural = if is_enum && constructors.len() > 1 {
            clauses.push(TClause {
                span: None,
                patterns: vec![
                    TPattern::Var("_a".into(), result_type.clone()),
                    TPattern::Var("_b".into(), result_type.clone()),
                ],
                guards: vec![],
                body: Some(Self::con_tag_compare(type_name, "==", &result_type)),
                where_binds: vec![],
            });
            &[][..]
        } else {
            constructors
        };

        for con in structural {
            let con_key = con.name.clone();
            let field_tys = self.derived_field_tys(con);
            let field_count = field_tys.len();

            let a_names: Vec<String> = (0..field_count).map(|i| format!("_a{}", i)).collect();
            let b_names: Vec<String> = (0..field_count).map(|i| format!("_b{}", i)).collect();

            let pat_a = TPattern::ctor(con_key.clone(), a_names.iter().enumerate().map(|(i, n)| {
                let ty = field_tys.get(i).cloned().unwrap_or(Ty::Unit);
                TPattern::Var(n.clone(), ty)
            }).collect());
            let pat_b = TPattern::ctor(con_key, b_names.iter().enumerate().map(|(i, n)| {
                let ty = field_tys.get(i).cloned().unwrap_or(Ty::Unit);
                TPattern::Var(n.clone(), ty)
            }).collect());

            // Build body: a0 == b0 && a1 == b1 && ...
            // The monomorphizer resolves == to the appropriate eq function
            // for each field type (including polymorphic types like Tree a
            // where the type constructor has a known Eq instance).
            let mut body = TExpr::new(
                TExprKind::Lit(TLiteral::Bool(true)),
                Ty::Con("Bool".into()),
            );

            for i in (0..field_count).rev() {
                let field_ty = field_tys.get(i).cloned().unwrap_or(Ty::Unit);
                let eq_expr = TExpr::new(
                    TExprKind::InfixApp {
                        op: "==".into(),
                        lhs: Box::new(TExpr::new(
                            TExprKind::Var(a_names[i].clone()),
                            field_ty.clone(),
                        )),
                        rhs: Box::new(TExpr::new(
                            TExprKind::Var(b_names[i].clone()),
                            field_ty,
                        )),
                    },
                    Ty::Con("Bool".into()),
                );
                body = TExpr::new(
                    TExprKind::InfixApp {
                        op: "&&".into(),
                        lhs: Box::new(eq_expr),
                        rhs: Box::new(body),
                    },
                    Ty::Con("Bool".into()),
                );
            }

            clauses.push(TClause {
                span: None,
                patterns: vec![pat_a, pat_b],
                guards: vec![],
                body: Some(body),
                where_binds: vec![],
            });
        }

        // A type without constructors: GHC derives `_ == _ = True`, which
        // evaluates neither operand (`(undefined :: Void) == undefined` is
        // True) — so the methods of this instance claim no strictness.
        let inhabited = !constructors.is_empty();
        if !inhabited {
            clauses.push(TClause {
                span: None,
                patterns: vec![TPattern::Wildcard, TPattern::Wildcard],
                guards: vec![],
                body: Some(TExpr::new(TExprKind::Lit(TLiteral::Bool(true)), Ty::Con("Bool".into()))),
                where_binds: vec![],
            });
        }

        // Add catch-all clause for different constructors: _ _ = False
        if structural.len() > 1 {
            clauses.push(TClause {
                span: None,
                patterns: vec![
                    TPattern::Wildcard,
                    TPattern::Wildcard,
                ],
                guards: vec![],
                body: Some(TExpr::new(TExprKind::Lit(TLiteral::Bool(false)), Ty::Con("Bool".into()))),
                where_binds: vec![],
            });
        }

        // ne_T a b = not (a == b) — GHC's class default for `/=`, generated
        // here as the derived instance's own method (the `==` dispatches to
        // eq_T; at a parameterized type it is specialized per use like the
        // field comparisons above).
        let bool_ty = Ty::Con("Bool".into());
        let ne_mangled = minted("ne", type_name);
        let ne_body = TExpr::new(
            TExprKind::App(
                Box::new(TExpr::new(
                    TExprKind::Var("not".into()),
                    Ty::arrow(bool_ty.clone(), bool_ty.clone()),
                )),
                Box::new(TExpr::new(
                    TExprKind::InfixApp {
                        op: "==".into(),
                        lhs: Box::new(TExpr::new(TExprKind::Var("_a".into()), result_type.clone())),
                        rhs: Box::new(TExpr::new(TExprKind::Var("_b".into()), result_type.clone())),
                    },
                    bool_ty.clone(),
                )),
            ),
            bool_ty,
        );
        let ne_fn = TFunction {
            name: ne_mangled.clone(),
            ty: fn_ty.clone(),
            clauses: vec![TClause {
                span: None,
                patterns: vec![
                    TPattern::Var("_a".into(), result_type.clone()),
                    TPattern::Var("_b".into(), result_type.clone()),
                ],
                guards: vec![],
                body: Some(ne_body),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            // `not` forces its argument, and the derived `==` is strict in
            // both operands (below) — of a type that has constructors.
            derived_strict: inhabited,
        };

        // Register the instance
        let mut method_fns = HashMap::new();
        method_fns.insert("==".to_string(), mangled.clone());
        method_fns.insert("/=".to_string(), ne_mangled);
        self.register_derived_instance("Eq".to_string(), result_type.clone(), method_fns, type_name, self.derived_field_demands(constructors));

        vec![TFunction {
            name: mangled,
            ty: fn_ty,
            clauses,
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            // Strict in both operands by construction: every per-constructor
            // clause matches a constructor pattern on BOTH positions, and the
            // `_ _ = False` catch-all is reachable only after clause dispatch
            // has forced both scrutinees (the first argument's constructor is
            // inspected by clause 1, and whichever constructor it is, that
            // constructor's own clause then inspects the second argument).
            // The enum form reads both constructor indices (`conTag` forces
            // its operand) before it compares them. The `_ == _ = True` of a
            // type without constructors inspects nothing.
            derived_strict: inhabited,
        }, ne_fn]
    }

    pub(super) fn derive_ord(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        let (_, result_type) = Self::data_result_type(type_name, type_vars);
        let bool_ty = Ty::Con("Bool".into());
        let ordering_ty = Ty::Con("Ordering".into());
        let compare_fn_ty = Ty::fun(&[result_type.clone(), result_type.clone()], ordering_ty.clone());
        let compare_name = minted("ord_compare_", type_name);
        let n = constructors.len();

        if let Some((con, fty)) = self.newtype_field(type_name, constructors) {
            // A newtype's Ord is the wrapped type's Ord (see
            // `newtype_method`): all seven methods, each the field's own.
            let mut functions = Vec::new();
            let mut method_fns = HashMap::new();
            for (method, base, result) in [
                ("compare", "ord_compare_", NewtypeResult::Plain(ordering_ty.clone())),
                ("<", "ord_lt_", NewtypeResult::Plain(bool_ty.clone())),
                (">", "ord_gt_", NewtypeResult::Plain(bool_ty.clone())),
                ("<=", "ord_le_", NewtypeResult::Plain(bool_ty.clone())),
                (">=", "ord_ge_", NewtypeResult::Plain(bool_ty.clone())),
                ("max", "ord_max_", NewtypeResult::Wrapped),
                ("min", "ord_min_", NewtypeResult::Wrapped),
            ] {
                let mangled = minted(base, type_name);
                functions.push(Self::newtype_method(mangled.clone(), method, con, &fty, &result_type, result));
                method_fns.insert(method.to_string(), mangled);
            }
            self.register_derived_instance("Ord".to_string(), result_type, method_fns, type_name, self.derived_field_demands(constructors));
            return functions;
        }

        // An enumeration (every constructor nullary) of two or more
        // constructors: the constructor index decides every method, so
        // each is ONE clause over `conTag _a` and `conTag _b` (a constant
        // amount of code, whatever the constructor count). A single-
        // constructor type has no tag and takes the structural form.
        let is_enum = n > 1 && constructors.iter().all(|c| self.derived_is_nullary(c));

        let mut functions = Vec::new();

        // compare. H2010 §11.1: constructors compare by declaration
        // position first; two values of the SAME constructor compare their
        // fields left to right, lexicographically, with each field type's
        // own `compare` (resolved by the monomorphizer exactly like the
        // per-field `==` in derive_eq); a nullary constructor is EQ to
        // itself. One clause per constructor for the same-constructor
        // pairs, then ONE fall-through clause for every cross-constructor
        // pair, deciding by the indices — never a clause per PAIR: that
        // quadratic form made a 66-constructor enum's `compare` thousands
        // of lines, which LuaJIT refuses to load (O10/M15), and walked the
        // pair chain linearly in n² at every call.
        let compare_clauses = if is_enum {
            // Same-constructor pairs are EQ, so the index comparison alone
            // is the whole method:
            //   compare a b | ta < tb = LT | ta == tb = EQ | otherwise = GT
            vec![TClause {
                span: None,
                patterns: vec![
                    TPattern::Var("_a".into(), result_type.clone()),
                    TPattern::Var("_b".into(), result_type.clone()),
                ],
                guards: vec![],
                body: Some(TExpr::new(
                    TExprKind::If {
                        cond: Box::new(Self::con_tag_compare(type_name, "<", &result_type)),
                        then_branch: Box::new(TExpr::new(TExprKind::Con("LT".into()), ordering_ty.clone())),
                        else_branch: Box::new(TExpr::new(
                            TExprKind::If {
                                cond: Box::new(Self::con_tag_compare(type_name, "==", &result_type)),
                                then_branch: Box::new(TExpr::new(TExprKind::Con("EQ".into()), ordering_ty.clone())),
                                else_branch: Box::new(TExpr::new(TExprKind::Con("GT".into()), ordering_ty.clone())),
                            },
                            ordering_ty.clone(),
                        )),
                    },
                    ordering_ty.clone(),
                )),
                where_binds: vec![],
            }]
        } else {
            let mut clauses = Vec::new();
            if n == 0 {
                // A type without constructors: GHC derives `compare _ _ =
                // EQ`, which evaluates neither operand; the other methods
                // are the class defaults over it, as below.
                clauses.push(TClause {
                    span: None,
                    patterns: vec![TPattern::Wildcard, TPattern::Wildcard],
                    guards: vec![],
                    body: Some(TExpr::new(TExprKind::Con("EQ".into()), ordering_ty.clone())),
                    where_binds: vec![],
                });
            }
            for con in constructors {
                let (pat_a, pat_b, fields) = self.same_constructor_patterns(con);

                // Lexicographic chain, built inside-out:
                //   case compare a0 b0 of { EQ -> <compare remaining>; o -> o }
                // The innermost step is the last field's bare `compare`;
                // zero fields is simply EQ.
                let mut body = match fields.last() {
                    None => TExpr::new(TExprKind::Con("EQ".into()), ordering_ty.clone()),
                    Some((a, b, fty)) => Self::field_compare(a, b, fty),
                };
                for (a, b, fty) in fields[..fields.len().saturating_sub(1)].iter().rev() {
                    body = TExpr::new(
                        TExprKind::Case {
                            scrutinee: Box::new(Self::field_compare(a, b, fty)),
                            branches: vec![
                                TCaseBranch {
                                    pattern: TPattern::ctor("EQ".into(), vec![]),
                                    guards: vec![],
                                    body: Some(body),
                                },
                                TCaseBranch {
                                    pattern: TPattern::Var("_o".into(), ordering_ty.clone()),
                                    guards: vec![],
                                    body: Some(TExpr::new(TExprKind::Var("_o".into()), ordering_ty.clone())),
                                },
                            ],
                        },
                        ordering_ty.clone(),
                    );
                }

                clauses.push(TClause {
                    span: None,
                    patterns: vec![pat_a, pat_b],
                    guards: vec![],
                    body: Some(body),
                    where_binds: vec![],
                });
            }

            // Different constructors — the fall-through, reached only when
            // no same-constructor clause matched, so the indices differ and
            // EQ is impossible:  compare a b = if ta < tb then LT else GT
            if n > 1 {
                clauses.push(TClause {
                    span: None,
                    patterns: vec![
                        TPattern::Var("_a".into(), result_type.clone()),
                        TPattern::Var("_b".into(), result_type.clone()),
                    ],
                    guards: vec![],
                    body: Some(TExpr::new(
                        TExprKind::If {
                            cond: Box::new(Self::con_tag_compare(type_name, "<", &result_type)),
                            then_branch: Box::new(TExpr::new(TExprKind::Con("LT".into()), ordering_ty.clone())),
                            else_branch: Box::new(TExpr::new(TExprKind::Con("GT".into()), ordering_ty.clone())),
                        },
                        ordering_ty.clone(),
                    )),
                    where_binds: vec![],
                });
            }
            clauses
        };
        functions.push(TFunction {
            name: compare_name.clone(),
            ty: compare_fn_ty.clone(),
            clauses: compare_clauses,
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            // Strict in both operands by construction: every
            // same-constructor clause matches a constructor pattern on BOTH
            // positions, so the fall-through is reached only after both
            // scrutinees were forced — and its body (like the whole enum
            // form) reads both constructor indices, which forces both. The
            // `compare _ _ = EQ` of a type without constructors forces
            // neither, and no method built on it does.
            derived_strict: n > 0,
        });

        // The methods beside `compare` are GHC's, call for call
        // (GHC.Tc.Deriv.Generate, gen_Ord_binds; max and min are never
        // generated and stay the class defaults). Which methods of a
        // FIELD's instance a derived method calls, and with which operand
        // first, is what a program sees wherever the field's instance is
        // not a lawful total order — a `Number` field holding a NaN, on
        // which `compare` answers GT in both directions and every operator
        // answers False, or a written instance whose methods disagree:
        //
        //   * an enumeration: the constructor index decides every method
        //     (no field, so no instance to call);
        //   * one to three constructors: `<` is generated field by field
        //     like `compare` — `compare` on every field but the last, the
        //     field's own `<` on the last — and
        //         a <= b = not (b < a)    a > b = b < a    a >= b = not (a < b)
        //   * four or more constructors (not an enumeration), and a type
        //     without constructors: `compare` alone is generated, and the
        //     class defaults apply —
        //         a <= b = case compare a b of { GT -> False; _ -> True }
        //         a >= b = b <= a    a > b = not (a <= b)    a < b = not (b <= a)
        //
        // Each body names the class method at this type (`<`, `<=`,
        // `compare`), never the generated function: method dispatch
        // resolves it to that function (and its specialization) on the
        // specialized path, and the dictionary form of this instance reads
        // it from the instance's own composed dictionary — a direct call
        // by name would reach the unspecialized original there.
        let few = (1..=3).contains(&n);
        let own_var = |name: &str| TExpr::new(TExprKind::Var(name.into()), result_type.clone());
        let own_op = |op: &str, l: &str, r: &str| TExpr::new(
            TExprKind::InfixApp {
                op: op.into(),
                lhs: Box::new(own_var(l)),
                rhs: Box::new(own_var(r)),
            },
            bool_ty.clone(),
        );
        let not = |e: TExpr| TExpr::new(
            TExprKind::App(
                Box::new(TExpr::new(
                    TExprKind::Var("not".into()),
                    Ty::arrow(bool_ty.clone(), bool_ty.clone()),
                )),
                Box::new(e),
            ),
            bool_ty.clone(),
        );
        let bool_lit = |v: bool| TExpr::new(TExprKind::Lit(TLiteral::Bool(v)), bool_ty.clone());
        let cmp_call = || TExpr::new(
            TExprKind::App(
                Box::new(TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(
                            TExprKind::Var("compare".into()),
                            compare_fn_ty.clone(),
                        )),
                        Box::new(own_var("_a")),
                    ),
                    Ty::fun(std::slice::from_ref(&result_type), ordering_ty.clone()),
                )),
                Box::new(own_var("_b")),
            ),
            ordering_ty.clone(),
        );

        // `<` of a type with one to three constructors: one clause per
        // constructor for the same-constructor pairs, then the index
        // comparison for every cross-constructor pair (GHC nests the same
        // decision as a case on the first operand, then the second).
        //   K a0 … ak < K b0 … bk =
        //     case compare a0 b0 of { LT -> True; GT -> False; EQ -> … ak < bk }
        // and a constructor without fields is not below itself.
        let lt_clauses = |slf: &Self| {
            let mut clauses = Vec::new();
            for con in constructors {
                let (pat_a, pat_b, fields) = slf.same_constructor_patterns(con);
                let fc = fields.len();
                let mut body = match fields.last() {
                    None => bool_lit(false),
                    Some((a, b, fty)) => TExpr::new(
                        TExprKind::InfixApp {
                            op: "<".into(),
                            lhs: Box::new(TExpr::new(TExprKind::Var(a.clone()), fty.clone())),
                            rhs: Box::new(TExpr::new(TExprKind::Var(b.clone()), fty.clone())),
                        },
                        bool_ty.clone(),
                    ),
                };
                for (a, b, fty) in fields[..fc.saturating_sub(1)].iter().rev() {
                    let branch = |con: &str, body: TExpr| TCaseBranch {
                        pattern: TPattern::ctor(con.into(), vec![]),
                        guards: vec![],
                        body: Some(body),
                    };
                    body = TExpr::new(
                        TExprKind::Case {
                            scrutinee: Box::new(Self::field_compare(a, b, fty)),
                            branches: vec![
                                branch("LT", bool_lit(true)),
                                branch("EQ", body),
                                branch("GT", bool_lit(false)),
                            ],
                        },
                        bool_ty.clone(),
                    );
                }
                clauses.push(TClause {
                    span: None,
                    patterns: vec![pat_a, pat_b],
                    guards: vec![],
                    body: Some(body),
                    where_binds: vec![],
                });
            }
            if n > 1 {
                clauses.push(TClause {
                    span: None,
                    patterns: vec![
                        TPattern::Var("_a".into(), result_type.clone()),
                        TPattern::Var("_b".into(), result_type.clone()),
                    ],
                    guards: vec![],
                    body: Some(Self::con_tag_compare(type_name, "<", &result_type)),
                    where_binds: vec![],
                });
            }
            clauses
        };

        for (op, op_name) in &[("<", "lt"), (">", "gt"), ("<=", "le"), (">=", "ge")] {
            let mangled = minted(&format!("ord_{}_", op_name), type_name);
            let body = if is_enum {
                // Enum: the constructor index fully decides every relational
                // op — the native Int comparison of the two indices, no
                // Ordering round-trip.
                Self::con_tag_compare(type_name, op, &result_type)
            } else if few {
                match *op {
                    "<" => {
                        // Strict in both operands like `compare`: every
                        // same-constructor clause matches a constructor on
                        // both positions, and the fall-through reads both
                        // indices.
                        functions.push(TFunction {
                            name: mangled,
                            ty: Ty::fun(&[result_type.clone(), result_type.clone()], bool_ty.clone()),
                            clauses: lt_clauses(self),
                            specialized: false,
                            spec_origin: None,
                            dict_params: vec![],
                            derived_strict: true,
                        });
                        continue;
                    }
                    "<=" => not(own_op("<", "_b", "_a")),
                    ">" => own_op("<", "_b", "_a"),
                    ">=" => not(own_op("<", "_a", "_b")),
                    _ => unreachable!(),
                }
            } else {
                match *op {
                    "<=" => TExpr::new(
                        TExprKind::Case {
                            scrutinee: Box::new(cmp_call()),
                            branches: vec![
                                TCaseBranch {
                                    pattern: TPattern::ctor("GT".into(), vec![]),
                                    guards: vec![],
                                    body: Some(bool_lit(false)),
                                },
                                TCaseBranch {
                                    pattern: TPattern::Wildcard,
                                    guards: vec![],
                                    body: Some(bool_lit(true)),
                                },
                            ],
                        },
                        bool_ty.clone(),
                    ),
                    ">=" => own_op("<=", "_b", "_a"),
                    ">" => not(own_op("<=", "_a", "_b")),
                    "<" => not(own_op("<=", "_b", "_a")),
                    _ => unreachable!(),
                }
            };
            // Strict in both operands in every shape of a type that has
            // constructors: the enum body reads both constructor indices,
            // and every other body ends in this instance's `<` or
            // `compare` on both operands, whose derived implementations
            // (above) force both.
            functions.push(Self::two_arg_fn(mangled, &result_type, bool_ty.clone(), body, n > 0));
        }

        // max/min: never generated by GHC, so the class defaults
        //   max x y = if x <= y then y else x   -- tie: SECOND argument
        //   min x y = if x <= y then x else y   -- tie: FIRST argument
        // over this instance's own `<=` (above). An enum spells `x <= y`
        // as the index comparison.
        for (method, on_le, otherwise) in &[("max", "_b", "_a"), ("min", "_a", "_b")] {
            let mangled = minted(&format!("ord_{}_", method), type_name);
            let cond = if is_enum {
                Self::con_tag_compare(type_name, "<=", &result_type)
            } else {
                own_op("<=", "_a", "_b")
            };
            let body = TExpr::new(
                TExprKind::If {
                    cond: Box::new(cond),
                    then_branch: Box::new(own_var(on_le)),
                    else_branch: Box::new(own_var(otherwise)),
                },
                result_type.clone(),
            );
            // Strict in both operands: the test reads both indices or is
            // this instance's `<=`, which forces both — exactly GHC's
            // `if x <= y then ...` strictness.
            functions.push(Self::two_arg_fn(mangled, &result_type, result_type.clone(), body, n > 0));
        }

        // Register the Ord instance
        let mut method_fns = HashMap::new();
        for (op, op_name) in &[("<", "lt"), (">", "gt"), ("<=", "le"), (">=", "ge")] {
            method_fns.insert(op.to_string(), minted(&format!("ord_{}_", op_name), type_name));
        }
        method_fns.insert("compare".to_string(), minted("ord_compare_", type_name));
        method_fns.insert("max".to_string(), minted("ord_max_", type_name));
        method_fns.insert("min".to_string(), minted("ord_min_", type_name));
        self.register_derived_instance("Ord".to_string(), result_type, method_fns, type_name, self.derived_field_demands(constructors));

        functions
    }

    pub(super) fn derive_enum(
        &mut self,
        type_name: &str,
        _type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        // Enum can only be derived for simple enums (all constructors have 0 fields)
        let is_enum = constructors.iter().all(|c| self.derived_is_nullary(c));
        if !is_enum || constructors.is_empty() {
            self.reject_derive(
                "Enum",
                type_name,
                "an enumeration is one or more constructors with no fields",
                "fromEnum/toEnum number the constructors in declaration order; a constructor with fields has no single number, and an empty type has none to number",
            );
            return vec![];
        }

        let result_type = Ty::Con(type_name.to_string());
        let int_ty = Ty::Con("Int".into());
        let list_ty = Ty::List(Box::new(result_type.clone()));
        let n = constructors.len();

        let mut functions = Vec::new();

        // fromEnum_T :: T -> Int
        let from_name = minted("fromEnum", type_name);
        {
            let clauses: Vec<TClause> = constructors.iter().enumerate().map(|(i, con)| {
                TClause {
                    span: None,
                    patterns: vec![TPattern::ctor(con.name.clone(), vec![])],
                    guards: vec![],
                    body: Some(TExpr::new(TExprKind::Lit(TLiteral::Integer(i as i64)), int_ty.clone())),
                    where_binds: vec![],
                }
            }).collect();
            functions.push(TFunction {
                name: from_name.clone(),
                ty: Ty::arrow(result_type.clone(), int_ty.clone()),
                clauses,
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // toEnum_T :: Int -> T
        let to_name = minted("toEnum", type_name);
        {
            let mut clauses: Vec<TClause> = constructors.iter().enumerate().map(|(i, con)| {
                TClause {
                    span: None,
                    patterns: vec![TPattern::LitPat(TLiteral::Integer(i as i64), Ty::Con("Int".into()))],
                    guards: vec![],
                    body: Some(TExpr::new(TExprKind::Con(con.name.clone()), result_type.clone())),
                    where_binds: vec![],
                }
            }).collect();
            // Error clause for out of range
            clauses.push(TClause {
                span: None,
                patterns: vec![TPattern::Wildcard],
                guards: vec![],
                body: Some(TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(TExprKind::Var("error".into()), Ty::Unit)),
                        Box::new(TExpr::new(TExprKind::Lit(TLiteral::Str(
                            format!("toEnum: index out of range for {}", self.source_name(type_name)).into_bytes()
                        )), Ty::Con("String".into()))),
                    ),
                    result_type.clone(),
                )),
                where_binds: vec![],
            });
            functions.push(TFunction {
                name: to_name.clone(),
                ty: Ty::arrow(int_ty.clone(), result_type.clone()),
                clauses,
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // succ_T :: T -> T  (toEnum (fromEnum x + 1))
        let succ_name = minted("succ", type_name);
        {
            let mut clauses: Vec<TClause> = Vec::new();
            for i in 0..n.saturating_sub(1) {
                clauses.push(TClause {
                    span: None,
                    patterns: vec![TPattern::ctor(constructors[i].name.clone(), vec![])],
                    guards: vec![],
                    body: Some(TExpr::new(TExprKind::Con(constructors[i+1].name.clone()), result_type.clone())),
                    where_binds: vec![],
                });
            }
            // succ of last = error
            clauses.push(TClause {
                span: None,
                patterns: vec![TPattern::Wildcard],
                guards: vec![],
                body: Some(TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(TExprKind::Var("error".into()), Ty::Unit)),
                        Box::new(TExpr::new(TExprKind::Lit(TLiteral::Str(
                            format!("succ: already at maxBound for {}", self.source_name(type_name)).into_bytes()
                        )), Ty::Con("String".into()))),
                    ),
                    result_type.clone(),
                )),
                where_binds: vec![],
            });
            functions.push(TFunction {
                name: succ_name.clone(),
                ty: Ty::arrow(result_type.clone(), result_type.clone()),
                clauses,
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // pred_T :: T -> T
        let pred_name = minted("pred", type_name);
        {
            let mut clauses: Vec<TClause> = Vec::new();
            for i in 1..n {
                clauses.push(TClause {
                    span: None,
                    patterns: vec![TPattern::ctor(constructors[i].name.clone(), vec![])],
                    guards: vec![],
                    body: Some(TExpr::new(TExprKind::Con(constructors[i-1].name.clone()), result_type.clone())),
                    where_binds: vec![],
                });
            }
            // pred of first = error
            clauses.push(TClause {
                span: None,
                patterns: vec![TPattern::Wildcard],
                guards: vec![],
                body: Some(TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(TExprKind::Var("error".into()), Ty::Unit)),
                        Box::new(TExpr::new(TExprKind::Lit(TLiteral::Str(
                            format!("pred: already at minBound for {}", self.source_name(type_name)).into_bytes()
                        )), Ty::Con("String".into()))),
                    ),
                    result_type.clone(),
                )),
                where_binds: vec![],
            });
            functions.push(TFunction {
                name: pred_name.clone(),
                ty: Ty::arrow(result_type.clone(), result_type.clone()),
                clauses,
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // Range functions: use direct pattern matching for enumFromTo,
        // and delegate others through fromEnum/toEnum.

        // enumFromTo_T :: T -> T -> [T]
        // Generate explicit clauses: for each constructor i, check if fromEnum a <= fromEnum b
        let enum_from_to_name = minted("enumFromTo", type_name);
        {
            // enumFromTo a b = if fromEnum a > fromEnum b then []
            //                  else a : enumFromTo (succ a) b
            // Generate as: single clause with if-expression
            let a_var = TExpr::new(TExprKind::Var("_a".into()), result_type.clone());
            let b_var = TExpr::new(TExprKind::Var("_b".into()), result_type.clone());
            let from_a = TExpr::new(TExprKind::App(
                Box::new(TExpr::new(TExprKind::Var(from_name.clone()), Ty::Unit)),
                Box::new(a_var.clone()),
            ), int_ty.clone());
            let from_b = TExpr::new(TExprKind::App(
                Box::new(TExpr::new(TExprKind::Var(from_name.clone()), Ty::Unit)),
                Box::new(b_var.clone()),
            ), int_ty.clone());
            // if fromEnum a > fromEnum b then []
            // else if fromEnum a == fromEnum b then [a]
            // else a : enumFromTo (succ a) b
            let cond_gt = TExpr::new(TExprKind::InfixApp {
                op: ">".into(),
                lhs: Box::new(from_a),
                rhs: Box::new(from_b.clone()),
            }, Ty::Con("Bool".into()));
            let nil = TExpr::new(TExprKind::Lit(TLiteral::Unit), list_ty.clone());
            let from_a2 = TExpr::new(TExprKind::App(
                Box::new(TExpr::new(TExprKind::Var(from_name.clone()), Ty::Unit)),
                Box::new(a_var.clone()),
            ), int_ty.clone());
            let cond_eq = TExpr::new(TExprKind::InfixApp {
                op: "==".into(),
                lhs: Box::new(from_a2),
                rhs: Box::new(from_b),
            }, Ty::Con("Bool".into()));
            let singleton = TExpr::new(TExprKind::InfixApp {
                op: ":".into(),
                lhs: Box::new(a_var.clone()),
                rhs: Box::new(nil.clone()),
            }, list_ty.clone());
            let succ_a = TExpr::new(TExprKind::App(
                Box::new(TExpr::new(TExprKind::Var(succ_name.clone()), Ty::Unit)),
                Box::new(a_var.clone()),
            ), result_type.clone());
            let recurse = TExpr::new(TExprKind::App(
                Box::new(TExpr::new(TExprKind::App(
                    Box::new(TExpr::new(TExprKind::Var(enum_from_to_name.clone()), Ty::Unit)),
                    Box::new(succ_a),
                ), Ty::Unit)),
                Box::new(b_var.clone()),
            ), list_ty.clone());
            let cons = TExpr::new(TExprKind::InfixApp {
                op: ":".into(),
                lhs: Box::new(a_var),
                rhs: Box::new(recurse),
            }, list_ty.clone());
            let inner_if = TExpr::new(TExprKind::If {
                cond: Box::new(cond_eq),
                then_branch: Box::new(singleton),
                else_branch: Box::new(cons),
            }, list_ty.clone());
            let body = TExpr::new(TExprKind::If {
                cond: Box::new(cond_gt),
                then_branch: Box::new(nil),
                else_branch: Box::new(inner_if),
            }, list_ty.clone());
            functions.push(TFunction {
                name: enum_from_to_name.clone(),
                ty: Ty::fun(&[result_type.clone(), result_type.clone()], list_ty.clone()),
                clauses: vec![TClause {
                    span: None,
                    patterns: vec![
                        TPattern::Var("_a".into(), result_type.clone()),
                        TPattern::Var("_b".into(), result_type.clone()),
                    ],
                    guards: vec![], body: Some(body), where_binds: vec![],
                }],
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // enumFrom_T :: T -> [T]  =>  enumFromTo a (last constructor)
        let enum_from_name = minted("enumFrom", type_name);
        {
            let a_var = TExpr::new(TExprKind::Var("_a".into()), result_type.clone());
            let last_con = TExpr::new(
                TExprKind::Con(constructors.last().unwrap().name.clone()),
                result_type.clone(),
            );
            let body = TExpr::new(TExprKind::App(
                Box::new(TExpr::new(TExprKind::App(
                    Box::new(TExpr::new(TExprKind::Var(enum_from_to_name.clone()), Ty::Unit)),
                    Box::new(a_var),
                ), Ty::Unit)),
                Box::new(last_con),
            ), list_ty.clone());
            functions.push(TFunction {
                name: enum_from_name.clone(),
                ty: Ty::arrow(result_type.clone(), list_ty.clone()),
                clauses: vec![TClause {
                    span: None,
                    patterns: vec![TPattern::Var("_a".into(), result_type.clone())],
                    guards: vec![], body: Some(body), where_binds: vec![],
                }],
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // The stepped ranges share one recursive helper over Int indices.
        // Recursing on T values (the enumFromTo approach) does not work here:
        // with step s, the successor pair needs toEnum (i + s), which can
        // overshoot the constructor range before the termination check runs.
        // On indices the check comes first, so toEnum only ever sees an index
        // between the start and the (in-range) limit.
        //
        // GHC semantics, matched exactly: ascending (step >= 0) stops past
        // the limit, descending stops below it, and step 0 with a reachable
        // limit is an infinite list of the start element — as for
        // [x, x ..] :: [Int]. The runtime is lazy, so the infinite case is as
        // representable here as it is in GHC.

        let int_var = |name: &str| TExpr::new(TExprKind::Var(name.into()), int_ty.clone());
        let int_lit = |v: i64| TExpr::new(TExprKind::Lit(TLiteral::Integer(v)), int_ty.clone());
        let int_op = |op: &str, lhs: TExpr, rhs: TExpr| TExpr::new(TExprKind::InfixApp {
            op: op.into(),
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        }, int_ty.clone());
        let cmp = |op: &str, lhs: TExpr, rhs: TExpr| TExpr::new(TExprKind::InfixApp {
            op: op.into(),
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        }, Ty::Con("Bool".into()));
        let apply = |fn_name: &str, args: Vec<TExpr>, ret: Ty| {
            let mut e = TExpr::new(TExprKind::Var(fn_name.into()), Ty::Unit);
            let last = args.len() - 1;
            for (i, arg) in args.into_iter().enumerate() {
                let ty = if i == last { ret.clone() } else { Ty::Unit };
                e = TExpr::new(TExprKind::App(Box::new(e), Box::new(arg)), ty);
            }
            e
        };
        let from_enum = |v: &str| apply(&from_name, vec![
            TExpr::new(TExprKind::Var(v.into()), result_type.clone()),
        ], int_ty.clone());

        // enumStep_T :: Int -> Int -> Int -> [T]
        // enumStep i step limit — the index walk behind both stepped ranges.
        let enum_step_name = minted("enumStep", type_name);
        {
            // if step >= 0 then (if i > limit then [] else toEnum i : go)
            //              else (if i < limit then [] else toEnum i : go)
            let step_branch = |stop_op: &str| {
                let stop = cmp(stop_op, int_var("_i"), int_var("_l"));
                let head = apply(&to_name, vec![int_var("_i")], result_type.clone());
                let tail = apply(&enum_step_name, vec![
                    int_op("+", int_var("_i"), int_var("_s")),
                    int_var("_s"),
                    int_var("_l"),
                ], list_ty.clone());
                let cons = TExpr::new(TExprKind::InfixApp {
                    op: ":".into(),
                    lhs: Box::new(head),
                    rhs: Box::new(tail),
                }, list_ty.clone());
                TExpr::new(TExprKind::If {
                    cond: Box::new(stop),
                    then_branch: Box::new(TExpr::new(TExprKind::Lit(TLiteral::Unit), list_ty.clone())),
                    else_branch: Box::new(cons),
                }, list_ty.clone())
            };
            let body = TExpr::new(TExprKind::If {
                cond: Box::new(cmp(">=", int_var("_s"), int_lit(0))),
                then_branch: Box::new(step_branch(">")),
                else_branch: Box::new(step_branch("<")),
            }, list_ty.clone());
            functions.push(TFunction {
                name: enum_step_name.clone(),
                ty: Ty::fun(&[int_ty.clone(), int_ty.clone(), int_ty.clone()], list_ty.clone()),
                clauses: vec![TClause {
                    span: None,
                    patterns: vec![
                        TPattern::Var("_i".into(), int_ty.clone()),
                        TPattern::Var("_s".into(), int_ty.clone()),
                        TPattern::Var("_l".into(), int_ty.clone()),
                    ],
                    guards: vec![], body: Some(body), where_binds: vec![],
                }],
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // enumFromThen_T :: T -> T -> [T]
        // enumFromThen a b = enumStep (fromEnum a) (fromEnum b - fromEnum a) limit
        //   where limit = maxBound index when ascending, 0 when descending
        // (GHC picks the limit from the step direction the same way.)
        let enum_from_then_name = minted("enumFromThen", type_name);
        {
            let limit = TExpr::new(TExprKind::If {
                cond: Box::new(cmp(">=", from_enum("_b"), from_enum("_a"))),
                then_branch: Box::new(int_lit(n as i64 - 1)),
                else_branch: Box::new(int_lit(0)),
            }, int_ty.clone());
            let body = apply(&enum_step_name, vec![
                from_enum("_a"),
                int_op("-", from_enum("_b"), from_enum("_a")),
                limit,
            ], list_ty.clone());
            functions.push(TFunction {
                name: enum_from_then_name.clone(),
                ty: Ty::fun(&[result_type.clone(), result_type.clone()], list_ty.clone()),
                clauses: vec![TClause {
                    span: None,
                    patterns: vec![
                        TPattern::Var("_a".into(), result_type.clone()),
                        TPattern::Var("_b".into(), result_type.clone()),
                    ],
                    guards: vec![], body: Some(body), where_binds: vec![],
                }],
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // enumFromThenTo_T :: T -> T -> T -> [T]
        // enumFromThenTo a b c = enumStep (fromEnum a) (fromEnum b - fromEnum a) (fromEnum c)
        let enum_from_then_to_name = minted("enumFromThenTo", type_name);
        {
            let body = apply(&enum_step_name, vec![
                from_enum("_a"),
                int_op("-", from_enum("_b"), from_enum("_a")),
                from_enum("_c"),
            ], list_ty.clone());
            functions.push(TFunction {
                name: enum_from_then_to_name.clone(),
                ty: Ty::fun(&[result_type.clone(), result_type.clone(), result_type.clone()], list_ty.clone()),
                clauses: vec![TClause {
                    span: None,
                    patterns: vec![
                        TPattern::Var("_a".into(), result_type.clone()),
                        TPattern::Var("_b".into(), result_type.clone()),
                        TPattern::Var("_c".into(), result_type.clone()),
                    ],
                    guards: vec![], body: Some(body), where_binds: vec![],
                }],
                specialized: false,
                spec_origin: None,
                dict_params: vec![],
                derived_strict: false,
            });
        }

        // Register the Enum instance
        let mut method_fns = HashMap::new();
        method_fns.insert("toEnum".to_string(), to_name);
        method_fns.insert("fromEnum".to_string(), from_name);
        method_fns.insert("succ".to_string(), succ_name);
        method_fns.insert("pred".to_string(), pred_name);
        method_fns.insert("enumFrom".to_string(), enum_from_name);
        method_fns.insert("enumFromThen".to_string(), enum_from_then_name);
        method_fns.insert("enumFromTo".to_string(), enum_from_to_name);
        method_fns.insert("enumFromThenTo".to_string(), enum_from_then_to_name);
        // An enumeration has no fields, so the derived context is empty.
        self.register_derived_instance("Enum".to_string(), result_type, method_fns, type_name, vec![]);

        functions
    }

    pub(super) fn derive_bounded(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        let is_enum = constructors.iter().all(|c| self.derived_is_nullary(c));
        // GHC's rule: Bounded derives for an ENUM (min/max are the first
        // and last constructors) OR a SINGLE-CONSTRUCTOR product (min/max
        // apply the constructor to each field's own minBound/maxBound).
        // The product path used to be rejected ("must be a simple enum").
        if constructors.len() == 1 && !is_enum {
            let con = &constructors[0];
            let field_tys = self.derived_field_tys(con);
            let con_key = con.name.clone();
            // The instance is `Bounded a => Bounded (P a)`: the methods
            // are typed at `P a` so a use at `P Bool` specializes each
            // field's `minBound`/`maxBound` at Bool (typed at the bare
            // `P`, they were monomorphic and the field methods fell to
            // the runtime's generic nil — `P Nothing Nothing`).
            let (_, result_type) = Self::data_result_type(type_name, type_vars);
            let mut functions = Vec::new();
            for (method, mangled) in [("minBound", minted("minBound", type_name)),
                                      ("maxBound", minted("maxBound", type_name))] {
                // Con applied to one `minBound`/`maxBound` per field, each
                // annotated at the field's type so monomorphization
                // resolves the method there (and rejects a field type
                // with no Bounded instance, as GHC's derived context does).
                let mut body = TExpr::new(TExprKind::Con(con_key.clone()), result_type.clone());
                for fty in &field_tys {
                    let bound = TExpr::new(TExprKind::Var(method.to_string()), fty.clone());
                    body = TExpr::new(
                        TExprKind::App(Box::new(body), Box::new(bound)),
                        result_type.clone(),
                    );
                }
                functions.push(TFunction {
                    name: mangled,
                    ty: result_type.clone(),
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
                });
            }
            let mut method_fns = HashMap::new();
            method_fns.insert("minBound".to_string(), minted("minBound", type_name));
            method_fns.insert("maxBound".to_string(), minted("maxBound", type_name));
            self.register_derived_instance("Bounded".to_string(), result_type, method_fns, type_name, self.derived_field_demands(constructors));
            return functions;
        }
        if !is_enum || constructors.is_empty() {
            self.reject_derive(
                "Bounded", type_name,
                "it is neither an enumeration nor a single-constructor product",
                "GHC's rule (Haskell 2010 §11.1): Bounded derives for a type \
                 whose constructors are all nullary (minBound/maxBound are the \
                 first and last constructors) or for a type with exactly one \
                 constructor whose every field is itself Bounded",
            );
            return vec![];
        }

        let result_type = Ty::Con(type_name.to_string());
        let mut functions = Vec::new();

        // minBound_T :: T
        let min_name = minted("minBound", type_name);
        functions.push(TFunction {
            name: min_name.clone(),
            ty: result_type.clone(),
            clauses: vec![TClause {
                span: None,
                patterns: vec![],
                guards: vec![],
                body: Some(TExpr::new(TExprKind::Con(constructors.first().unwrap().name.clone()), result_type.clone())),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        });

        // maxBound_T :: T
        let max_name = minted("maxBound", type_name);
        functions.push(TFunction {
            name: max_name.clone(),
            ty: result_type.clone(),
            clauses: vec![TClause {
                span: None,
                patterns: vec![],
                guards: vec![],
                body: Some(TExpr::new(TExprKind::Con(constructors.last().unwrap().name.clone()), result_type.clone())),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        });

        // Register Bounded instance
        let mut method_fns = HashMap::new();
        method_fns.insert("minBound".to_string(), min_name);
        method_fns.insert("maxBound".to_string(), max_name);
        // An enumeration has no fields, so the derived context is empty.
        self.register_derived_instance("Bounded".to_string(), result_type, method_fns, type_name, vec![]);

        functions
    }

    /// Check if a type mentions a specific type variable name
    pub(super) fn ty_mentions_var(ty: &Ty, var_name: &str) -> bool {
        match ty {
            Ty::Var(tv) => tv.name == var_name,
            Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => false,
            Ty::Arrow(a, b, _) | Ty::App(a, b) => {
                Self::ty_mentions_var(a, var_name) || Self::ty_mentions_var(b, var_name)
            }
            Ty::List(a) | Ty::IO(a) => Self::ty_mentions_var(a, var_name),
            Ty::LuaIO(_, a) => Self::ty_mentions_var(a, var_name),
            Ty::Forall(_, a) => Self::ty_mentions_var(a, var_name),
            Ty::Tuple(elems) => elems.iter().any(|e| Self::ty_mentions_var(e, var_name)),
        }
    }

    /// `ty` with the type variable named `var` replaced by `with` — the
    /// type a derived `fmap` gives a field once its elements are mapped.
    fn replace_ty_var(ty: &Ty, var: &str, with: &Ty) -> Ty {
        let go = |t: &Ty| Self::replace_ty_var(t, var, with);
        match ty {
            Ty::Var(tv) if tv.name == var => with.clone(),
            Ty::Var(_) | Ty::Con(_) | Ty::Unit | Ty::Promoted(_) | Ty::Skolem(..) => ty.clone(),
            Ty::Arrow(a, b, m) => Ty::Arrow(Box::new(go(a)), Box::new(go(b)), m.clone()),
            Ty::App(a, b) => Ty::App(Box::new(go(a)), Box::new(go(b))),
            Ty::List(a) => Ty::List(Box::new(go(a))),
            Ty::IO(a) => Ty::IO(Box::new(go(a))),
            Ty::LuaIO(x, a) => Ty::LuaIO(x.clone(), Box::new(go(a))),
            // A quantifier that rebinds the name hides it.
            Ty::Forall(v, _) if v.name == var => ty.clone(),
            Ty::Forall(v, a) => Ty::Forall(v.clone(), Box::new(go(a))),
            Ty::Tuple(es) => Ty::Tuple(es.iter().map(go).collect()),
        }
    }

    /// The expression that maps `value`, a field (or a part of one) of
    /// type `ty`, through the functor function `_f :: a -> b` — GHC's
    /// derived `fmap`, shape by shape (GHC.Tc.Deriv.Functor):
    ///
    ///   * a type without the parameter: the value itself;
    ///   * the parameter: `_f value`;
    ///   * a tuple: `case value of (y1, …, yn) -> (map y1, …, map yn)` —
    ///     a `case`, so the mapped field is as defined as the tuple is
    ///     (`fmap f (C undefined)` has an undefined tuple field; built
    ///     from projections it was a tuple of two undefined components);
    ///   * a function `s -> t`: `\b -> map_t (value (comap_s b))` — the
    ///     result mapped as it is, the argument mapped the OTHER way;
    ///   * a type constructor applied to the parameter in its last
    ///     argument (`[t]`, `Maybe t`, `T x t`, `f t`): `fmap (\y -> map
    ///     y) value` with the class method at that constructor, which
    ///     `demands` records — the instance the derived one needs.
    ///
    /// `contra` is the direction: false maps `ty` over `a` to `ty` over
    /// `b`, true maps it BACK (`ty` over `b` to `ty` over `a`), which is
    /// what the argument of a function needs. The direction flips at every
    /// function argument and nowhere else, so an occurrence under an even
    /// number of them is mapped forwards again (`(a -> Int) -> Int` hands
    /// its consumer `k . f`); mapping backwards is every shape above
    /// unchanged except the parameter itself, which `_f` cannot take back
    /// — the one occurrence no Functor exists for, and the one GHC
    /// rejects ("must not use the type variable in a function argument").
    #[allow(clippy::too_many_arguments)]
    pub(super) fn functor_map_value(
        &self,
        ty: &Ty,
        a: &str,
        b_ty: &Ty,
        value: TExpr,
        contra: bool,
        fresh: &mut usize,
        demands: &mut Vec<Ty>,
    ) -> Result<TExpr, String> {
        if !Self::ty_mentions_var(ty, a) {
            return Ok(value);
        }
        // The type of a part before and after mapping, in this direction.
        let over_b = |t: &Ty| Self::replace_ty_var(t, a, b_ty);
        let from = |t: &Ty, contra: bool| if contra { over_b(t) } else { t.clone() };
        let to = |t: &Ty, contra: bool| if contra { t.clone() } else { over_b(t) };
        let a_ty = Ty::Var(TyVar { name: a.to_string(), id: u32::MAX });
        let f_var = || TExpr::new(
            TExprKind::Var("_f".to_string()),
            Ty::arrow(a_ty.clone(), b_ty.clone()),
        );
        match ty {
            Ty::Var(_) if contra => Err(format!(
                "the type variable '{a}' appears in the argument of a function field. \
                 fmap can only transform values a structure CONTAINS (or hands to a \
                 consumer it is given); here it would have to transform values the \
                 structure CONSUMES, running the mapping backwards. GHC rejects this \
                 deriving for the same reason"
            )),
            Ty::Var(_) => Ok(TExpr::new(
                TExprKind::App(Box::new(f_var()), Box::new(value)),
                b_ty.clone(),
            )),
            Ty::Tuple(elems) => {
                *fresh += 1;
                let n = *fresh;
                let names: Vec<String> = (0..elems.len()).map(|i| format!("_t{n}_{i}")).collect();
                let mut mapped = Vec::new();
                for (name, ety) in names.iter().zip(elems) {
                    let part = TExpr::new(TExprKind::Var(name.clone()), from(ety, contra));
                    mapped.push(self.functor_map_value(ety, a, b_ty, part, contra, fresh, demands)?);
                }
                let result_ty = to(ty, contra);
                Ok(TExpr::new(
                    TExprKind::Case {
                        scrutinee: Box::new(value),
                        branches: vec![TCaseBranch {
                            pattern: TPattern::Tuple(names.iter().zip(elems)
                                .map(|(name, ety)| TPattern::Var(name.clone(), from(ety, contra)))
                                .collect()),
                            guards: vec![],
                            body: Some(TExpr::new(TExprKind::Tuple(mapped), result_ty.clone())),
                        }],
                    },
                    result_ty,
                ))
            }
            Ty::Arrow(arg, res, _) => {
                *fresh += 1;
                let b_name = format!("_b{}", fresh);
                // The mapped function's parameter is the argument AFTER
                // mapping; the original function wants it before.
                let param_ty = from(arg, !contra);
                let param = TExpr::new(TExprKind::Var(b_name.clone()), param_ty.clone());
                let arg_back = self.functor_map_value(arg, a, b_ty, param, !contra, fresh, demands)?;
                let applied = TExpr::new(
                    TExprKind::App(Box::new(value), Box::new(arg_back)),
                    from(res, contra),
                );
                let body = self.functor_map_value(res, a, b_ty, applied, contra, fresh, demands)?;
                Ok(TExpr::new(
                    TExprKind::Lambda { params: vec![(b_name, param_ty)], body: Box::new(body) },
                    to(ty, contra),
                ))
            }
            Ty::List(_) | Ty::IO(_) | Ty::App(_, _) => {
                // The constructor mapped through and its last argument:
                // `[] t`, `IO t`, `T x t`, `f t`. Every occurrence of the
                // parameter must be inside that argument (GHC's rule) —
                // the constructor's fmap reaches nothing else.
                let (ctor, elem) = match ty {
                    Ty::List(e) => (Ty::Con("[]".to_string()), e.as_ref()),
                    Ty::IO(e) => (Ty::Con("IO".to_string()), e.as_ref()),
                    Ty::App(f, e) => ((**f).clone(), e.as_ref()),
                    _ => unreachable!(),
                };
                if Self::ty_mentions_var(&ctor, a) {
                    return Err(format!(
                        "the type variable '{a}' is used in a position other than the \
                         last argument of '{ty}'. fmap can only map over a type \
                         constructor's last argument, so no lawful Functor exists for \
                         this shape. GHC rejects this deriving for the same reason"
                    ));
                }
                let (e_from, e_to) = (from(elem, contra), to(elem, contra));
                let mapper = if matches!(elem, Ty::Var(_)) && !contra {
                    f_var()
                } else {
                    *fresh += 1;
                    let y_name = format!("_y{}", fresh);
                    let y = TExpr::new(TExprKind::Var(y_name.clone()), e_from.clone());
                    let mapped = self.functor_map_value(elem, a, b_ty, y, contra, fresh, demands)?;
                    TExpr::new(
                        TExprKind::Lambda { params: vec![(y_name, e_from.clone())], body: Box::new(mapped) },
                        Ty::arrow(e_from.clone(), e_to.clone()),
                    )
                };
                demands.push(ctor);
                let (c_from, c_to) = (from(ty, contra), to(ty, contra));
                // The class method at the constructor's type: the
                // monomorphizer resolves it to the constructor's instance,
                // and inside this instance's dictionary form to the
                // dictionary the derived context provides for a parameter
                // `f` — as it resolves every other derived method's use of
                // its class at a field type.
                let fmap_f = TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(
                            TExprKind::Var("fmap".to_string()),
                            Ty::fun(&[Ty::arrow(e_from, e_to), c_from.clone()], c_to.clone()),
                        )),
                        Box::new(mapper),
                    ),
                    Ty::arrow(c_from, c_to.clone()),
                );
                Ok(TExpr::new(
                    TExprKind::App(Box::new(fmap_f), Box::new(value)),
                    c_to,
                ))
            }
            _ => Err(format!(
                "the type variable '{a}' occurs in a part of shape '{ty}' that fmap \
                 cannot map over"
            )),
        }
    }

    /// Generate `fmap` for a data type: for `data T p a = C1 s t | C2 u`,
    /// `fmap_T _f (C1 x0 x1) = C1 (map x0) (map x1)`, where `map` is
    /// `functor_map_value` at the field's type over the LAST type
    /// parameter. The instance is `Functor (T p)`; what it needs of `p`
    /// (and of every other type constructor a field maps through) is
    /// recorded as its demands, from which the context is inferred —
    /// `Functor f` for `data T f a = T (f a)`.
    pub(super) fn derive_functor(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        if type_vars.is_empty() {
            self.reject_derive(
                "Functor", type_name,
                "it has no type parameters",
                "a Functor maps over a type's last parameter (`fmap :: (a -> b) -> f a \
                 -> f b`), and this type has none; GHC rejects this too (\"Class \
                 'Functor' expects an argument of kind '* -> *'\")",
            );
            return vec![];
        }

        let last_tv_name = type_vars.last().unwrap().clone();

        let tvars: Vec<TyVar> = type_vars.iter()
            .map(|n| TyVar { name: n.clone(), id: u32::MAX })
            .collect();

        let a_tv = TyVar { name: last_tv_name.clone(), id: u32::MAX };
        let b_tv = TyVar { name: "__b".to_string(), id: u32::MAX };
        let b_ty = Ty::Var(b_tv.clone());

        // `T p… a` (input), `T p… b` (output) and the instance head `T p…`.
        let head_type = tvars[..tvars.len() - 1].iter().fold(
            Ty::Con(type_name.to_string()),
            |acc, tv| Ty::app(acc, Ty::Var(tv.clone())),
        );
        let input_type = Ty::app(head_type.clone(), Ty::Var(a_tv.clone()));
        let output_type = Ty::app(head_type.clone(), b_ty.clone());

        let f_ty = Ty::arrow(Ty::Var(a_tv.clone()), b_ty.clone());
        let fn_ty = Ty::fun(&[f_ty.clone(), input_type.clone()], output_type.clone());

        let mangled = minted("fmap", type_name);

        let mut demands: Vec<DerivedDemand> = Vec::new();
        let mut clauses = Vec::new();
        if constructors.is_empty() {
            // `data Proxy a deriving Functor`: GHC's `fmap _ z = case z of {}`.
            clauses.push(Self::empty_type_clause(
                vec![TPattern::Var("_f".to_string(), f_ty.clone())],
                output_type.clone(),
            ));
        }
        for con in constructors {
            let con_key = con.name.clone();
            let field_tys = self.derived_field_tys(con);

            let param_names: Vec<String> = (0..field_tys.len())
                .map(|i| format!("_x{}", i))
                .collect();

            // Pattern: _f (Con x0 x1 ...)
            let patterns = vec![
                TPattern::Var("_f".to_string(), f_ty.clone()),
                TPattern::ctor(con_key.clone(), param_names.iter().zip(&field_tys)
                    .map(|(n, ty)| TPattern::Var(n.clone(), ty.clone()))
                    .collect()),
            ];

            // Body: Con (mapped_x0) (mapped_x1) ...
            let mut body = TExpr::new(
                TExprKind::Con(con_key.clone()),
                output_type.clone(),
            );

            let mut fresh = 0usize;
            for (pname, field_ty) in param_names.iter().zip(&field_tys) {
                let value = TExpr::new(TExprKind::Var(pname.clone()), field_ty.clone());
                let mut through: Vec<Ty> = Vec::new();
                let mapped = match self.functor_map_value(
                    field_ty, &last_tv_name, &b_ty, value, false, &mut fresh, &mut through,
                ) {
                    Ok(m) => m,
                    Err(reason) => {
                        self.reject_derive(
                            "Functor", type_name,
                            &format!(
                                "in the field of type '{}' of constructor '{}', {}",
                                field_ty, self.source_name(&con.name), reason
                            ),
                            "a derived fmap rebuilds each constructor with the function \
                             applied wherever the last type parameter occurs; write the \
                             instance by hand if this type has a mapping of its own",
                        );
                        return vec![];
                    }
                };
                demands.extend(through.into_iter().map(|at| DerivedDemand {
                    con: con_key.clone(),
                    field_ty: field_ty.clone(),
                    at,
                }));
                body = TExpr::new(
                    TExprKind::App(Box::new(body), Box::new(mapped)),
                    output_type.clone(),
                );
            }

            clauses.push(TClause {
                span: None,
                patterns,
                guards: vec![],
                body: Some(body),
                where_binds: vec![],
            });
        }

        // Register the Functor instance at `T p…`: the mapped parameter is
        // not in the head, and what the head's own parameters must provide
        // is inferred from the constructors the fields map through.
        // `x <$ m = fmap (\_ -> x) m` — the class default for `<$` (base's
        // `fmap . const`), generated as the derived instance's own method
        // like `/=` beside a derived `==`: GHC's derived Functor defines
        // `<$` too, with the same meaning.
        let replace_mangled = minted("<$", type_name);
        let const_ty = Ty::arrow(b_ty.clone(), Ty::Var(a_tv.clone()));
        let replace_in = Ty::app(head_type.clone(), b_ty.clone());
        let replace_out = Ty::app(head_type.clone(), Ty::Var(a_tv.clone()));
        let replace_ty = Ty::fun(&[Ty::Var(a_tv.clone()), replace_in.clone()], replace_out.clone());
        let fmap_at = Ty::fun(&[const_ty.clone(), replace_in.clone()], replace_out.clone());
        let replace_body = TExpr::new(
            TExprKind::App(
                Box::new(TExpr::new(
                    TExprKind::App(
                        Box::new(TExpr::new(TExprKind::Var(mangled.clone()), fmap_at)),
                        Box::new(TExpr::new(
                            TExprKind::Lambda {
                                params: vec![("_u".to_string(), b_ty.clone())],
                                body: Box::new(TExpr::new(
                                    TExprKind::Var("_x".into()),
                                    Ty::Var(a_tv.clone()),
                                )),
                            },
                            const_ty,
                        )),
                    ),
                    Ty::arrow(replace_in.clone(), replace_out.clone()),
                )),
                Box::new(TExpr::new(TExprKind::Var("_m".into()), replace_in.clone())),
            ),
            replace_out,
        );
        let replace_fn = TFunction {
            name: replace_mangled.clone(),
            ty: replace_ty,
            clauses: vec![TClause {
                span: None,
                patterns: vec![
                    TPattern::Var("_x".into(), Ty::Var(a_tv.clone())),
                    TPattern::Var("_m".into(), replace_in),
                ],
                guards: vec![],
                body: Some(replace_body),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        };
        self.generated_names.insert(replace_mangled.clone(), "<$".to_string());

        let mut method_fns = HashMap::new();
        method_fns.insert("fmap".to_string(), mangled.clone());
        method_fns.insert("<$>".to_string(), mangled.clone());
        method_fns.insert("<$".to_string(), replace_mangled);
        self.register_derived_instance("Functor".to_string(), head_type, method_fns, type_name, demands);

        vec![TFunction {
            name: mangled,
            ty: fn_ty,
            clauses,
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        }, replace_fn]
    }

    // --- Generic deriving ---

    /// Register a compiler-synthesised metadata marker type: a nullary type
    /// constructor (kind `Type`) that carries no values, existing only so a
    /// `Datatype`/`Constructor`/`Selector` instance can be keyed on it. Each
    /// datatype, constructor and field gets its own marker, so the per-name
    /// instances never collide under head-keyed dispatch.
    ///
    /// `shown` is how a diagnostic spells the marker: it has no name in
    /// the program, and a type that contains it can be printed — the
    /// representation `Rep T` reduces to, in a mismatch or a missing
    /// instance. The spelling says what the marker stands for in the
    /// program's names (`(MetaData "T")`, after GHC's `'MetaData "T" …`),
    /// parenthesized because it is always an argument of `D1`/`C1`/`S1`.
    pub(super) fn register_meta_type(&mut self, name: &str, shown: String) {
        self.kinds.insert(name.to_string(), Kind::Type);
        self.generated_names.insert(name.to_string(), shown);
    }

    /// A metadata reflection function `\_ -> lit` returning a compile-time
    /// constant (a name, arity or record flag baked in at derive time). It
    /// ignores its argument, so its parameter type is a fresh variable.
    fn meta_const_fn(&self, fn_name: &str, lit: TLiteral, ret_ty: Ty) -> TFunction {
        let arg_ty = Ty::Var(TyVar { name: "_mw".into(), id: u32::MAX });
        TFunction {
            name: fn_name.to_string(),
            ty: Ty::arrow(arg_ty.clone(), ret_ty.clone()),
            clauses: vec![TClause {
                span: None,
                patterns: vec![TPattern::Var("_meta".into(), arg_ty)],
                guards: vec![],
                body: Some(TExpr::new(TExprKind::Lit(lit), ret_ty)),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        }
    }

    pub(super) fn meta_string_fn(&self, fn_name: &str, value: &str) -> TFunction {
        self.meta_const_fn(fn_name, TLiteral::Str(value.as_bytes().to_vec()), Ty::Con("String".into()))
    }

    fn meta_int_fn(&self, fn_name: &str, value: i64) -> TFunction {
        self.meta_const_fn(fn_name, TLiteral::Integer(value), Ty::Con("Int".into()))
    }

    fn meta_bool_fn(&self, fn_name: &str, value: bool) -> TFunction {
        self.meta_const_fn(fn_name, TLiteral::Bool(value), Ty::Con("Bool".into()))
    }

    /// Make sure `type_name` has its Generic substrate (Rep equation,
    /// from/to conversions, metadata markers and instances). The JSON
    /// derives are built on it, and a type may derive any combination of
    /// (Generic, ToJSON, FromJSON) in any order — the first derive that
    /// needs the substrate creates it; later ones find it present.
    pub(super) fn ensure_generic(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        let generic = self.library_class("Data.Generics", "Generic");
        if self.instances.contains_key(&(generic, InstHead::Con(type_name.to_string()))) {
            return vec![];
        }
        self.derive_generic(type_name, type_vars, constructors)
    }

    /// `deriving (Generic)`: synthesise the structural representation `Rep T`,
    /// the `from`/`to` conversions, and the datatype/constructor/selector
    /// metadata — the substrate every generic function (JSON codecs, …) runs
    /// on. Requires `Data.Generics` to be in scope (it declares `Generic`, the
    /// `Rep` family and the representation combinators).
    pub(super) fn derive_generic(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        if !self.classes.contains_key(&self.library_class("Data.Generics", "Generic")) {
            self.push_error_ctx(
                DiagnosticKind::Other(format!(
                    "Cannot derive 'Generic' for '{}': the Generic class is not in scope — add `import Data.Generics`",
                    type_name)),
                format!("data {}", type_name),
            );
            return vec![];
        }
        // The substrate is concrete-only (HASKDIFF, "Generics"): the Rep
        // family and the derived from/to are indexed by the bare type
        // constructor, so a parameterized type has no representation to
        // derive. Without this gate the failure surfaced downstream as an
        // internal-looking unification error ("Cannot unify 'Rep a' with
        // 'D1 __Meta_D_…'") at the first from/to use.
        if !type_vars.is_empty() {
            self.reject_derive(
                "Generic",
                type_name,
                "the type has type parameters",
                "mata-ll's Generic substrate is concrete-only: Rep and \
                 from/to are indexed by the type constructor alone, so a \
                 parameterized type has no derivable representation (see \
                 HASKDIFF, \"Generics\"). Derive Generic for concrete \
                 instantiations (e.g. a newtype of the applied type) \
                 instead.",
            );
            return vec![];
        }
        // Vanilla GADT-SYNTAX constructors (`MkW :: Int -> W`, no result
        // refinement, no existentials) are ordinary constructors in
        // different clothing — the six structural derives accept them
        // through the same registry-backed predicate. Only genuine
        // refinement or existentials have no structural representation.
        if let Some((con_name, why)) = self.non_vanilla_constructor(type_vars, constructors) {
            self.push_error_ctx(
                DiagnosticKind::Other(format!(
                    "Cannot derive 'Generic' for '{}': constructor '{}' {}, so the type has no structural representation",
                    type_name, con_name, why)),
                format!("data {}", type_name),
            );
            return vec![];
        }
        if constructors.is_empty() {
            self.push_error_ctx(
                DiagnosticKind::Other(format!(
                    "Cannot derive 'Generic' for '{}': a type with no constructors has no representation",
                    type_name)),
                format!("data {}", type_name),
            );
            return vec![];
        }

        let (_, result_type) = Self::data_result_type(type_name, type_vars);

        // Rep type builders.
        let rep_con = |name: &str| Ty::Con(self.library_type("Data.Generics", name));
        let (k1, sum, prod) = (rep_con("K1"), rep_con(":+:"), rep_con(":*:"));
        let (d1, c1, s1) = (rep_con("D1"), rep_con("C1"), rep_con("S1"));
        let k1_t = |t: Ty| Ty::app(k1.clone(), t);
        let sum_t = |a: Ty, b: Ty| Ty::app(Ty::app(sum.clone(), a), b);
        let prod_t = |a: Ty, b: Ty| Ty::app(Ty::app(prod.clone(), a), b);
        let d1_t = |d: Ty, f: Ty| Ty::app(Ty::app(d1.clone(), d), f);
        let c1_t = |c: Ty, f: Ty| Ty::app(Ty::app(c1.clone(), c), f);
        let s1_t = |s: Ty, f: Ty| Ty::app(Ty::app(s1.clone(), s), f);
        let u1_t = rep_con("U1");
        let rep_family = self.library_type("Data.Generics", "Rep");

        // Value/pattern helpers. The representation's constructors are the
        // library's, by their names in the program (`library_con`).
        let gcon: HashMap<&str, String> = ["U1", "K1", "S1", "Prod", "C1", "D1", "L1", "R1"]
            .into_iter()
            .map(|n| (n, self.library_con("Data.Generics", n)))
            .collect();
        let gname = |n: &str| -> String { gcon[n].clone() };
        let con_e = |name: &str, ty: Ty| TExpr::new(TExprKind::Con(gname(name)), ty);
        let app_e = |f: TExpr, a: TExpr, ty: Ty|
            TExpr::new(TExprKind::App(Box::new(f), Box::new(a)), ty);

        let mut out_fns: Vec<TFunction> = Vec::new();

        // Datatype metadata marker + instance (name + constructor count).
        let d_marker = meta_name("__Meta_D", &[type_name]);
        self.register_meta_type(&d_marker, format!("(MetaData \"{}\")", self.source_name(type_name)));
        let dt_fn = meta_name("__meta_datatypeName", &[type_name]);
        let dc_fn = meta_name("__meta_datatypeConCount", &[type_name]);
        // The name the program sees at runtime is the type's own, not
        // the canonical (module-qualified) one import resolution gave it.
        out_fns.push(self.meta_string_fn(&dt_fn, self.source_name(type_name)));
        out_fns.push(self.meta_int_fn(&dc_fn, constructors.len() as i64));
        let gmethod = |checker: &Self, n: &str| checker.library_value("Data.Generics", n);
        self.register_derived_instance(
            self.library_class("Data.Generics", "Datatype"),
            Ty::Con(d_marker.clone()),
            HashMap::from([
                (gmethod(self, "datatypeName"), dt_fn),
                (gmethod(self, "datatypeConCount"), dc_fn),
            ]),
            type_name, vec![],
        );

        // Per constructor: gather field info, meta markers, and the C1 rep type.
        struct ConRep { rep_ty: Ty, field_tys: Vec<Ty>, con_key: String,
                        s_markers: Vec<String> }
        let mut cons: Vec<ConRep> = Vec::new();

        for con in constructors {
            let con_key = con.name.clone();
            let field_tys: Vec<Ty> = self.constructors.get(&con_key)
                .map(|c| c.field_types.clone()).unwrap_or_default();
            let field_names: Vec<String> = match &con.fields {
                ConstructorFields::Named(fs) => fs.iter().map(|f| self.field_key(f)).collect(),
                ConstructorFields::Positional(_) => vec![String::new(); field_tys.len()],
            };

            // Constructor metadata marker + instance (name, arity, record-ness).
            let c_marker = meta_name("__Meta_C", &[type_name, &con.name]);
            self.register_meta_type(&c_marker, format!("(MetaCons \"{}\")", self.source_name(&con.name)));
            let cn_fn = meta_name("__meta_conName", &[type_name, &con.name]);
            let ca_fn = meta_name("__meta_conArity", &[type_name, &con.name]);
            let cr_fn = meta_name("__meta_conIsRecord", &[type_name, &con.name]);
            let is_record = matches!(&con.fields, ConstructorFields::Named(fs) if !fs.is_empty());
            // Arity from the REGISTRY: the parser's field list is empty for
            // a GADT-syntax constructor (its signature lives in gadt_type),
            // and conArity metadata must reflect the real field count.
            let arity = field_tys.len();
            out_fns.push(self.meta_string_fn(&cn_fn, &self.con_tag(con)));
            out_fns.push(self.meta_int_fn(&ca_fn, arity as i64));
            out_fns.push(self.meta_bool_fn(&cr_fn, is_record));
            self.register_derived_instance(
                self.library_class("Data.Generics", "Constructor"),
                Ty::Con(c_marker.clone()),
                HashMap::from([
                    (gmethod(self, "conName"), cn_fn),
                    (gmethod(self, "conArity"), ca_fn),
                    (gmethod(self, "conIsRecord"), cr_fn),
                ]),
                type_name, vec![],
            );

            // Selector metadata markers + instances, and each field's S1(K1 t).
            let mut s_markers = Vec::new();
            let mut field_reps: Vec<Ty> = Vec::new();
            for (fi, fty) in field_tys.iter().enumerate() {
                let s_marker = meta_name("__Meta_S", &[type_name, &con.name, &fi.to_string()]);
                self.register_meta_type(
                    &s_marker,
                    format!("(MetaSel \"{}\" {})", self.source_name(&con.name), fi),
                );
                let sn_fn = meta_name("__meta_selName", &[type_name, &con.name, &fi.to_string()]);
                out_fns.push(self.meta_string_fn(&sn_fn, &field_names[fi]));
                self.register_derived_instance(
                    self.library_class("Data.Generics", "Selector"),
                    Ty::Con(s_marker.clone()),
                    HashMap::from([(gmethod(self, "selName"), sn_fn)]),
                    type_name, vec![],
                );
                field_reps.push(s1_t(Ty::Con(s_marker.clone()), k1_t(fty.clone())));
                s_markers.push(s_marker);
            }

            // Product of the fields (right-nested), or U1 when there are none.
            let prod_ty = field_reps.into_iter().rev()
                .reduce(|acc, t| prod_t(t, acc))
                .unwrap_or_else(|| u1_t.clone());
            let rep_ty = c1_t(Ty::Con(c_marker.clone()), prod_ty);
            cons.push(ConRep { rep_ty, field_tys, con_key, s_markers });
        }

        let n = cons.len();
        // Sum suffixes: suffix[i] = rep_i :+: rep_{i+1} :+: … (full sum = suffix[0]).
        let mut suffix: Vec<Ty> = vec![Ty::Unit; n];
        suffix[n - 1] = cons[n - 1].rep_ty.clone();
        for i in (0..n - 1).rev() {
            suffix[i] = sum_t(cons[i].rep_ty.clone(), suffix[i + 1].clone());
        }
        let sum_ty = suffix[0].clone();
        let rep_type = d1_t(Ty::Con(d_marker.clone()), sum_ty.clone());

        // Extend the `Rep` family with `Rep <result_type> = rep_type`.
        self.ty_families.add_equation(&rep_family, vec![result_type.clone()], rep_type.clone());

        // Build `from` and `to` clauses per constructor.
        let mut from_clauses: Vec<TClause> = Vec::new();
        let mut to_clauses: Vec<TClause> = Vec::new();

        for (ci, cr) in cons.iter().enumerate() {
            let fc = cr.field_tys.len();
            let params: Vec<String> = (0..fc).map(|i| format!("_g{}", i)).collect();

            // ---- from: pattern `Con p0 p1 …`, body the wrapped rep value ----
            let from_pat = TPattern::ctor(cr.con_key.clone(), params.iter().enumerate()
                .map(|(i, nm)| TPattern::Var(nm.clone(), cr.field_tys[i].clone()))
                .collect());
            // product value
            let prod_val = if fc == 0 {
                con_e("U1", u1_t.clone())
            } else {
                let fields: Vec<TExpr> = params.iter().enumerate().map(|(i, nm)| {
                    let fty = cr.field_tys[i].clone();
                    let k1v = app_e(
                        con_e("K1", Ty::arrow(fty.clone(), k1_t(fty.clone()))),
                        TExpr::new(TExprKind::Var(nm.clone()), fty.clone()),
                        k1_t(fty.clone()));
                    let s1ty = s1_t(Ty::Con(cr.s_markers[i].clone()), k1_t(fty.clone()));
                    app_e(con_e("S1", Ty::arrow(k1v.ty.clone(), s1ty.clone())), k1v, s1ty)
                }).collect();
                fields.into_iter().rev().reduce(|acc, v| {
                    let pty = prod_t(v.ty.clone(), acc.ty.clone());
                    app_e(app_e(con_e("Prod", Ty::arrow(v.ty.clone(), Ty::arrow(acc.ty.clone(), pty.clone()))), v, Ty::arrow(acc.ty.clone(), pty.clone())), acc, pty)
                }).unwrap()
            };
            let c1_val = app_e(
                con_e("C1", Ty::arrow(prod_val.ty.clone(), cr.rep_ty.clone())),
                prod_val, cr.rep_ty.clone());
            // inject into the sum
            let injected = Self::inject_sum(ci, n, c1_val, &suffix, &con_e, &app_e);
            let from_body = app_e(
                con_e("D1", Ty::arrow(injected.ty.clone(), rep_type.clone())),
                injected, rep_type.clone());
            from_clauses.push(TClause {
                span: None, patterns: vec![from_pat], guards: vec![],
                body: Some(from_body), where_binds: vec![],
            });

            // ---- to: pattern the wrapped rep, body `Con p0 p1 …` ----
            let prod_pat = if fc == 0 {
                TPattern::ctor(gname("U1"), vec![])
            } else {
                let field_pats: Vec<TPattern> = params.iter().map(|nm| {
                    TPattern::ctor(gname("S1"), vec![
                        TPattern::ctor(gname("K1"), vec![TPattern::Var(nm.clone(), Ty::Unit)]),
                    ])
                }).collect();
                field_pats.into_iter().rev().reduce(|acc, p|
                    TPattern::ctor(gname("Prod"), vec![p, acc])
                ).unwrap()
            };
            let c1_pat = TPattern::ctor(gname("C1"), vec![prod_pat]);
            let inj_pat = Self::inject_sum_pat(ci, n, c1_pat, &gname);
            let to_pat = TPattern::ctor(gname("D1"), vec![inj_pat]);
            // body: Con p0 p1 …
            let mut to_body = TExpr::new(TExprKind::Con(cr.con_key.clone()),
                Ty::fun(&cr.field_tys, result_type.clone()));
            for (i, nm) in params.iter().enumerate() {
                let rest_ty = to_body.ty.clone();
                let res_ty = match &rest_ty { Ty::Arrow(_, r, _) => (**r).clone(), _ => result_type.clone() };
                to_body = app_e(to_body, TExpr::new(TExprKind::Var(nm.clone()), cr.field_tys[i].clone()), res_ty);
            }
            to_clauses.push(TClause {
                span: None, patterns: vec![to_pat], guards: vec![],
                body: Some(to_body), where_binds: vec![],
            });
        }

        let from_fn = meta_name("__generic_from", &[type_name]);
        let to_fn = meta_name("__generic_to", &[type_name]);
        out_fns.push(TFunction {
            name: from_fn.clone(),
            ty: Ty::arrow(result_type.clone(), rep_type.clone()),
            clauses: from_clauses, specialized: false, spec_origin: None,
            dict_params: vec![], derived_strict: false,
        });
        out_fns.push(TFunction {
            name: to_fn.clone(),
            ty: Ty::arrow(rep_type.clone(), result_type.clone()),
            clauses: to_clauses, specialized: false, spec_origin: None,
            dict_params: vec![], derived_strict: false,
        });
        // `Generic (T a)` has no context: from/to move the fields as they
        // are.
        self.register_derived_instance(
            self.library_class("Data.Generics", "Generic"),
            result_type,
            HashMap::from([
                (gmethod(self, "from"), from_fn),
                (gmethod(self, "to"), to_fn),
            ]),
            type_name, vec![],
        );

        out_fns
    }

    /// Inject a constructor's `C1` value at position `ci` of `n` into the sum
    /// spine: `L1`/`R1` nesting matching `derive_generic`'s right-nested sum
    /// (`rep0 :+: rep1 :+: …`). The last constructor is all `R1`s (no `L1`).
    fn inject_sum(
        ci: usize, n: usize, mut v: TExpr, suffix: &[Ty],
        con_e: &dyn Fn(&str, Ty) -> TExpr,
        app_e: &dyn Fn(TExpr, TExpr, Ty) -> TExpr,
    ) -> TExpr {
        if n == 1 {
            return v;
        }
        if ci < n - 1 {
            // L1 into suffix[ci], then R1 up through suffix[ci-1] … suffix[0].
            let sty = suffix[ci].clone();
            v = app_e(con_e("L1", Ty::arrow(v.ty.clone(), sty.clone())), v, sty);
            for j in (0..ci).rev() {
                let ty = suffix[j].clone();
                v = app_e(con_e("R1", Ty::arrow(v.ty.clone(), ty.clone())), v, ty);
            }
        } else {
            // Last constructor: R1 through suffix[n-2] … suffix[0].
            for j in (0..n - 1).rev() {
                let ty = suffix[j].clone();
                v = app_e(con_e("R1", Ty::arrow(v.ty.clone(), ty.clone())), v, ty);
            }
        }
        v
    }

    /// The `to`-side pattern mirror of `inject_sum`.
    fn inject_sum_pat(ci: usize, n: usize, inner: TPattern, gname: &dyn Fn(&str) -> String) -> TPattern {
        if n == 1 {
            return inner;
        }
        let mut p = inner;
        if ci < n - 1 {
            p = TPattern::ctor(gname("L1"), vec![p]);
            for _ in 0..ci {
                p = TPattern::ctor(gname("R1"), vec![p]);
            }
        } else {
            for _ in 0..n - 1 {
                p = TPattern::ctor(gname("R1"), vec![p]);
            }
        }
        p
    }

    // --- FromJSON deriving ---

    /// The name of type `name` of the bundled library module `module`, a
    /// type the compiler itself refers to (the derived JSON codecs and
    /// Generic representations are written in terms of the library's
    /// declarations). Import resolution names an imported module's
    /// declarations `Module.name`; the bare name is the type when the
    /// program compiled IS that module (or declares the type itself).
    pub(super) fn library_type(&self, module: &str, name: &str) -> String {
        let canonical = format!("{module}.{name}");
        if self.type_name_defined(&canonical) { canonical } else { name.to_string() }
    }

    /// The name of class `name` of the bundled library module `module`
    /// (see `library_type`).
    pub(super) fn library_class(&self, module: &str, name: &str) -> String {
        let canonical = format!("{module}.{name}");
        if self.classes.contains_key(&canonical) { canonical } else { name.to_string() }
    }

    /// The name of constructor `name` of the bundled library module
    /// `module` (see `library_type`).
    pub(super) fn library_con(&self, module: &str, name: &str) -> String {
        let canonical = format!("{module}.{name}");
        if self.constructors.contains_key(&canonical) { canonical } else { name.to_string() }
    }

    /// The name of value `name` — a function or a class method — of the
    /// bundled library module `module` (see `library_type`).
    pub(super) fn library_value(&self, module: &str, name: &str) -> String {
        let canonical = format!("{module}.{name}");
        if self.env.lookup(&canonical).is_some() { canonical } else { name.to_string() }
    }

    /// Which of the derivable classes the class `class` (as resolution
    /// bound it in the deriving module) is: the Prelude's `Show`, `Eq`,
    /// `Ord`, `Enum`, `Bounded`, `Functor`; the library's `ToJSON`,
    /// `FromJSON` (module `JSON`) and `Generic` (`Data.Generics`); the
    /// intrinsic `LuaDict`. `None` for any other class, a program's own
    /// class of one of these spellings included.
    pub(super) fn derivable(&self, class: &str) -> Option<&'static str> {
        const PRELUDE: [&str; 7] = ["Show", "Eq", "Ord", "Enum", "Bounded", "Functor", "LuaDict"];
        if let Some(k) = PRELUDE.iter().find(|k| **k == class) {
            return Some(k);
        }
        [("JSON", "ToJSON"), ("JSON", "FromJSON"), ("Data.Generics", "Generic")]
            .into_iter()
            .find(|(module, name)| self.library_class(module, name) == class)
            .map(|(_, name)| name)
    }

    pub(super) fn json_ty(&self) -> Ty { Ty::Con(self.library_type("JSON", "Json")) }

    /// The name of the codec method implementation of type `type_name` in
    /// direction `dir` — the `fromJSON`/`toJSON` of its FromJSON/ToJSON
    /// instance, derived or written: an instance method is named after
    /// the class method it implements (`minted`), and the library's method
    /// is `JSON.toJSON` in a program that imports the library.
    fn json_codec_name(&self, dir: JsonDir, type_name: &str) -> String {
        minted(&self.library_value("JSON", dir.prefix()), type_name)
    }

    /// The tag constructor `con` presents at an external boundary — the
    /// string a derived JSON codec writes and reads for it, the runtime
    /// value of a LuaDict enum constructor, its Generic `conName`: the
    /// `as "tag"` rename when present, the name its module declares it
    /// under otherwise (never the canonical name import resolution gave
    /// it).
    pub(super) fn con_tag(&self, con: &Constructor) -> String {
        con.external_name.clone().unwrap_or_else(|| self.source_name(&con.name).to_string())
    }

    /// The key record field `field` presents at an external boundary — the
    /// LuaDict table key, the JSON object key, its Generic `selName`: the
    /// `as "key"` rename when present, the field's source name otherwise.
    pub(super) fn field_key(&self, field: &RecordField) -> String {
        field.external_key.clone().unwrap_or_else(|| self.source_name(&field.name).to_string())
    }

    /// `Either String t`
    pub(super) fn estr_ty(t: &Ty) -> Ty {
        Ty::app(Ty::app(Ty::Con("Either".into()), Ty::Con("String".into())), t.clone())
    }

    pub(super) fn ty_maybe_inner(ty: &Ty) -> Option<&Ty> {
        if let Ty::App(f, inner) = ty
            && matches!(f.as_ref(), Ty::Con(n) if n == "Maybe") {
                return Some(inner);
            }
        None
    }

    /// The name of a JSON-module combinator the derived codecs call: the
    /// canonical `JSON.<name>` import resolution gives the library's
    /// declarations — whatever the deriving module itself can name, the
    /// derived codec refers to the library's own — or the bare name when
    /// the program compiled is the JSON module itself.
    pub(super) fn json_fn(&self, name: &str) -> String {
        let canonical = format!("JSON.{name}");
        if self.env.lookup(&canonical).is_some() { canonical } else { name.to_string() }
    }

    pub(super) fn jx_var(name: &str, ty: Ty) -> TExpr {
        TExpr::new(TExprKind::Var(name.to_string()), ty)
    }

    pub(super) fn jx_str(s: &str) -> TExpr {
        TExpr::new(TExprKind::Lit(TLiteral::Str(s.as_bytes().to_vec())), Ty::Con("String".into()))
    }

    pub(super) fn jx_int(i: i64) -> TExpr {
        TExpr::new(TExprKind::Lit(TLiteral::Integer(i)), Ty::Con("Int".into()))
    }

    pub(super) fn jx_app(f: TExpr, arg: TExpr, ty: Ty) -> TExpr {
        TExpr::new(TExprKind::App(Box::new(f), Box::new(arg)), ty)
    }

    /// `fname arg1 … argN` with the function type reconstructed from the
    /// argument types, so the monomorphizer sees fully concrete types.
    pub(super) fn jx_call(fname: &str, args: Vec<TExpr>, ret_ty: Ty) -> TExpr {
        let mut fty = ret_ty.clone();
        for a in args.iter().rev() {
            fty = Ty::arrow(a.ty.clone(), fty);
        }
        let mut e = Self::jx_var(fname, fty);
        for a in args {
            let next_ty = match &e.ty {
                Ty::Arrow(_, b, _) => (**b).clone(),
                _ => ret_ty.clone(),
            };
            e = Self::jx_app(e, a, next_ty);
        }
        e
    }

    /// `case scrut of { Left e -> Left e; Right ok -> ok_body }` — the
    /// Either-plumbing every derived decode step threads through.
    pub(super) fn jx_bind_either(scrut: TExpr, ok_name: &str, ok_ty: Ty, ok_body: TExpr, out_ty: Ty) -> TExpr {
        let str_ty = Ty::Con("String".into());
        let err_name = format!("{}e", ok_name);
        let rethrow = Self::jx_app(
            TExpr::new(TExprKind::Con("Left".into()), Ty::arrow(str_ty.clone(), out_ty.clone())),
            Self::jx_var(&err_name, str_ty.clone()),
            out_ty.clone(),
        );
        TExpr::new(TExprKind::Case {
            scrutinee: Box::new(scrut),
            branches: vec![
                TCaseBranch {
                    pattern: TPattern::ctor(
                        "Left".into(),
                        vec![TPattern::Var(err_name, str_ty)],
                    ),
                    guards: vec![],
                    body: Some(rethrow),
                },
                TCaseBranch {
                    pattern: TPattern::ctor(
                        "Right".into(),
                        vec![TPattern::Var(ok_name.to_string(), ok_ty)],
                    ),
                    guards: vec![],
                    body: Some(ok_body),
                },
            ],
        }, out_ty)
    }

    /// `Right (Con _f0 … _fN)`
    pub(super) fn jx_ok_con(con_name: &str, field_tys: &[Ty], result_ty: &Ty, estr: &Ty) -> TExpr {
        let mut built = TExpr::new(TExprKind::Con(con_name.to_string()), result_ty.clone());
        for (i, fty) in field_tys.iter().enumerate() {
            built = Self::jx_app(built, Self::jx_var(&format!("_f{}", i), fty.clone()), result_ty.clone());
        }
        Self::jx_app(
            TExpr::new(TExprKind::Con("Right".into()), Ty::arrow(result_ty.clone(), estr.clone())),
            built,
            estr.clone(),
        )
    }

    pub(super) fn fromjson_field_err(what: String, (reason, note): (String, String)) -> (String, String) {
        (format!("{} — {}", what, reason), note)
    }

    /// Build the decoder expression (of type `Json -> Either String field_ty`)
    /// for one field of a FromJSON-derived constructor. See
    /// `json_field_codec` — the decoder and the encoder are ONE resolution
    /// over the direction table, so everything the derived decoder can read
    /// the derived encoder writes, and vice versa.
    pub(super) fn fromjson_field_decoder(&self, field_ty: &Ty) -> Result<TExpr, (String, String)> {
        self.json_field_codec(JsonDir::Decode, field_ty)
    }

    /// Build the encoder expression (of type `field_ty -> Json`) for one
    /// field of a ToJSON-derived constructor (see `json_field_codec`).
    pub(super) fn tojson_field_encoder(&self, field_ty: &Ty) -> Result<TExpr, (String, String)> {
        self.json_field_codec(JsonDir::Encode, field_ty)
    }

    /// The codec expression for one field of a derived JSON instance, in
    /// either direction. Resolution is STRUCTURAL at derive time (mirroring
    /// derive_functor's fmap resolution): mata-ll cannot register class
    /// instances on library/container types, so primitives use the
    /// fromJSON*/toJSON* combinators, `[t]` and `Maybe t` route through the
    /// List/Maybe combinators, and a field of another FromJSON/ToJSON type
    /// calls that type's own `fromJSON_T`/`toJSON_T` codec — including self-
    /// and mutually-recursive types, via the prescan sets. `Err` carries
    /// (reason, note) for the rejection message. The two directions once
    /// lived as a 55-line pair differing only in the direction's words.
    fn json_field_codec(&self, dir: JsonDir, field_ty: &Ty) -> Result<TExpr, (String, String)> {
        let json = self.json_ty();
        let codec_ty = dir.codec_ty(&json, field_ty);
        let comb = |name: &str, ty: Ty| Self::jx_var(&self.json_fn(&format!("{}{}", dir.prefix(), name)), ty);
        match field_ty {
            Ty::Con(n) if n == "Int" => Ok(comb("Int", codec_ty)),
            Ty::Con(n) if n == "Integer" => Ok(comb("Integer", codec_ty)),
            Ty::Con(n) if n == "Number" => Ok(comb("Number", codec_ty)),
            Ty::Con(n) if n == "String" => Ok(comb("String", codec_ty)),
            Ty::Con(n) if n == "Bool" => Ok(comb("Bool", codec_ty)),
            Ty::Con(n) if Ty::Con(n.clone()) == json => Ok(comb("Value", codec_ty)),
            Ty::List(elem) => {
                let inner = self.json_field_codec(dir, elem)?;
                let list_fn_ty = Ty::arrow(inner.ty.clone(), codec_ty.clone());
                Ok(Self::jx_app(comb("List", list_fn_ty), inner, codec_ty))
            }
            _ if Self::ty_maybe_inner(field_ty).is_some() => {
                let inner_ty = Self::ty_maybe_inner(field_ty).unwrap();
                let inner = self.json_field_codec(dir, inner_ty)?;
                let maybe_fn_ty = Ty::arrow(inner.ty.clone(), codec_ty.clone());
                Ok(Self::jx_app(comb("Maybe", maybe_fn_ty), inner, codec_ty))
            }
            Ty::Con(n) => {
                let derived_here = match dir {
                    JsonDir::Decode => self.fromjson_types.contains(n),
                    JsonDir::Encode => self.tojson_types.contains(n),
                };
                if derived_here
                    || self.instances.contains_key(&(self.library_class("JSON", dir.class()), InstHead::Con(n.clone()))) {
                    Ok(Self::jx_var(&self.json_codec_name(dir, n), codec_ty))
                } else {
                    Err((
                        format!("the type '{}' has no {} instance", n, dir.class()),
                        format!("every field of a derived {} needs its own {}; add `deriving ({})` to '{}' or write `instance {} {}` in the module that defines it.",
                            dir.noun(), dir.noun(), dir.class(), n, dir.class(), n),
                    ))
                }
            }
            Ty::Arrow(..) => Err((
                "it is a function type".to_string(),
                format!("a function has no JSON representation, so no {} can {} one; store data instead of behavior, or write the {} instance by hand for an encoding you define.",
                    dir.noun(), dir.produce(), dir.class()),
            )),
            Ty::Tuple(_) => Err((
                format!("the tuple type '{}' has no JSON {} convention in mata-ll", field_ty, dir.gerund()),
                format!("GHC's aeson {}; mata-ll does not — wrap the tuple in a small record type deriving ({}), which also gives the components names in the JSON.",
                    dir.tuple_convention(), dir.class()),
            )),
            Ty::App(..) => Err((
                format!("the type '{}' is parameterized", field_ty),
                format!("a derived {} resolves one concrete {} per field at compile time, and mata-ll instances cannot cover a parameterized type at every instantiation; wrap the concrete instantiation in its own data type deriving ({}).",
                    dir.noun(), dir.noun(), dir.class()),
            )),
            Ty::IO(_) | Ty::LuaIO(..) => Err((
                "it is an effectful action type".to_string(),
                "an IO action has no JSON representation.".to_string(),
            )),
            Ty::Var(v) => Err((
                format!("its type is the type parameter '{}'", v.name),
                format!("a type parameter has no {} the compiler can pick at derive time.", dir.noun()),
            )),
            other => Err((
                format!("the type '{}' cannot be {}", other, dir.past()),
                format!("derived {} supports Int, Number, String, Bool, Json, lists, Maybe, and types that themselves have a {} instance.",
                    dir.class(), dir.class()),
            )),
        }
    }

    /// Decode a record constructor's fields from the object in `_j`
    /// (effective keys — the `as "key"` rename when present, the field name
    /// otherwise — as JSON keys; Maybe fields optional via jOptFieldWith).
    pub(super) fn fromjson_named_body(
        &self,
        con_name: &str,
        fields: &[RecordField],
        field_tys: &[Ty],
        estr: &Ty,
        result_ty: &Ty,
    ) -> Result<TExpr, (String, String)> {
        let json = self.json_ty();
        // The constructed value uses the constructor's canonical name; every
        // *string* below is a source name.
        let mut body = Self::jx_ok_con(con_name, field_tys, result_ty, estr);
        for i in (0..fields.len()).rev() {
            let fty = &field_tys[i];
            let fname = &fields[i].name;
            // Derive-time errors name the Haskell field; runtime decode
            // errors name the JSON key, because that is what the document
            // actually contains.
            let key = self.field_key(&fields[i]);
            let key = key.as_str();
            let err_what = || format!("field '{}' of constructor '{}' cannot be decoded", fname, con_name);
            let step = if let Some(inner) = Self::ty_maybe_inner(fty) {
                // Maybe field: a missing key and an explicit null both → Nothing.
                let dec = self.fromjson_field_decoder(inner)
                    .map_err(|e| Self::fromjson_field_err(err_what(), e))?;
                Self::jx_call(
                    &self.json_fn("jOptFieldWith"),
                    vec![dec, Self::jx_str(key), Self::jx_var("_j", json.clone())],
                    Self::estr_ty(fty),
                )
            } else {
                let dec = self.fromjson_field_decoder(fty)
                    .map_err(|e| Self::fromjson_field_err(err_what(), e))?;
                Self::jx_call(
                    &self.json_fn("jFieldWith"),
                    vec![dec, Self::jx_str(key), Self::jx_var("_j", json.clone())],
                    Self::estr_ty(fty),
                )
            };
            body = Self::jx_bind_either(step, &format!("_f{}", i), fty.clone(), body, estr.clone());
        }
        Ok(body)
    }

    /// Decode positional arguments, argument i taken from `elem_exprs[i]`,
    /// finishing with `Right (Con _f0 …)`. `json_name` is the name runtime
    /// decode errors use for the constructor — the effective TAG in a tagged
    /// type (that is what the document contains), the source name in an
    /// untagged one (where the two never differ: a rename on an untagged
    /// constructor is rejected). Derive-time errors keep the source name.
    pub(super) fn fromjson_positional_chain(
        &self,
        con_name: &str,
        json_name: &str,
        field_tys: &[Ty],
        elem_exprs: Vec<TExpr>,
        estr: &Ty,
        result_ty: &Ty,
    ) -> Result<TExpr, (String, String)> {
        let mut body = Self::jx_ok_con(con_name, field_tys, result_ty, estr);
        for i in (0..field_tys.len()).rev() {
            let fty = &field_tys[i];
            let dec = self.fromjson_field_decoder(fty).map_err(|e| Self::fromjson_field_err(
                format!("argument {} of constructor '{}' cannot be decoded", i + 1, con_name), e))?;
            let step = Self::jx_call(
                &self.json_fn("jArgWith"),
                vec![
                    dec,
                    Self::jx_str(json_name),
                    Self::jx_int((i + 1) as i64),
                    elem_exprs[i].clone(),
                ],
                Self::estr_ty(fty),
            );
            body = Self::jx_bind_either(step, &format!("_f{}", i), fty.clone(), body, estr.clone());
        }
        Ok(body)
    }

    /// Decode one constructor from the tagged object bound to `_j`:
    /// record fields inline in the object, positional arguments under
    /// "contents" (the value itself for one argument, an array for several),
    /// nothing needed for a nullary constructor.
    pub(super) fn fromjson_tagged_con_body(
        &self,
        con: &Constructor,
        field_tys: &[Ty],
        estr: &Ty,
        result_ty: &Ty,
    ) -> Result<TExpr, (String, String)> {
        let json = self.json_ty();
        match &con.fields {
            ConstructorFields::Named(fields) if !fields.is_empty() => {
                self.fromjson_named_body(&con.name, fields, field_tys, estr, result_ty)
            }
            _ if field_tys.is_empty() => Ok(Self::jx_ok_con(&con.name, &[], result_ty, estr)),
            _ => {
                let contents = Self::jx_call(
                    &self.json_fn("jField"),
                    vec![Self::jx_str("contents"), Self::jx_var("_j", json.clone())],
                    Self::estr_ty(&json),
                );
                let inner = if field_tys.len() == 1 {
                    self.fromjson_positional_chain(
                        &con.name, &self.con_tag(con), field_tys,
                        vec![Self::jx_var("_c", json.clone())],
                        estr, result_ty,
                    )?
                } else {
                    let arr_ty = Ty::list(json.clone());
                    let elems: Vec<TExpr> = (0..field_tys.len()).map(|i| {
                        Self::jx_call(
                            &self.json_fn("jNth"),
                            vec![Self::jx_int(i as i64), Self::jx_var("_xs", arr_ty.clone())],
                            json.clone(),
                        )
                    }).collect();
                    let chain = self.fromjson_positional_chain(&con.name, &self.con_tag(con), field_tys, elems, estr, result_ty)?;
                    let arrn = Self::jx_call(
                        &self.json_fn("jExpectArrN"),
                        vec![
                            Self::jx_str(&self.con_tag(con)),
                            Self::jx_int(field_tys.len() as i64),
                            Self::jx_var("_c", json.clone()),
                        ],
                        Self::estr_ty(&arr_ty),
                    );
                    Self::jx_bind_either(arrn, "_xs", arr_ty, chain, estr.clone())
                };
                Ok(Self::jx_bind_either(contents, "_c", json, inner, estr.clone()))
            }
        }
    }

    /// Validate the effective JSON keys (the `as "key"` rename when present,
    /// the field name otherwise) of every record constructor of a
    /// ToJSON/FromJSON-derived type: within one constructor each key must be
    /// a non-empty string, no two fields may share one, and in a tagged type
    /// no key may be "tag". This is the JSON-side twin of the LuaDict key
    /// validation — a type that derives only a JSON codec (no LuaDict) still
    /// needs it, because the keys become the keys of one JSON object.
    ///
    /// Also validates the effective TAGS (the constructor-level `as "name"`
    /// rename when present, the constructor name otherwise): in a tagged
    /// type each must be non-empty and no two constructors may share one —
    /// the tag is the only thing the decoder has to tell constructors apart,
    /// so a shared tag would make every decode of it ambiguous (and two
    /// values encode identically). This also catches a rename colliding with
    /// another constructor's unrenamed source name. In an UNTAGGED type
    /// (single non-nullary constructor) no tag ever appears in the JSON, so
    /// a rename there is rejected rather than silently ignored.
    ///
    /// `class` names the derive being rejected in the message. Returns false
    /// after reporting when validation fails.
    pub(super) fn validate_json_keys(
        &mut self,
        class: &str,
        type_name: &str,
        constructors: &[Constructor],
        tagged: bool,
    ) -> bool {
        let reject = |checker: &mut Self, reason: String, note: &str| {
            checker.reject_derive(class, type_name, &reason, note);
        };
        if tagged {
            let mut seen_tags: HashMap<String, &str> = HashMap::new();
            for con in constructors {
                let tag = self.con_tag(con);
                if tag.is_empty() {
                    reject(self,
                        format!("constructor '{}' renames its JSON tag to the empty string", con.name),
                        "the tag is the string the codec writes and reads to tell the constructors apart, and an empty one identifies nothing; give `as` a non-empty string.");
                    return false;
                }
                if let Some(prev) = seen_tags.insert(tag.clone(), &con.name) {
                    reject(self,
                        format!("constructors '{}' and '{}' both map to the JSON tag \"{}\"", prev, con.name, tag),
                        "the tag is the only thing the decoder has to tell the constructors apart, so two constructors sharing one would encode identically and decode ambiguously; rename one with `as \"otherName\"`.");
                    return false;
                }
            }
        } else {
            for con in constructors {
                if let Some(ext) = &con.external_name {
                    reject(self,
                        format!("constructor '{}' is renamed with `as \"{}\"`, but a single-constructor type encodes untagged", con.name, ext),
                        "a lone non-nullary constructor encodes as its bare contents — an object of its record fields, or its positional argument(s) — with no tag anywhere in the JSON, so there is nothing the rename could apply to; drop the rename (only the constructors of a multi-constructor type, or a lone nullary constructor, carry a tag).");
                    return false;
                }
            }
        }
        for con in constructors {
            let ConstructorFields::Named(fields) = &con.fields else { continue };
            let mut seen: HashMap<String, &str> = HashMap::new();
            for field in fields {
                let key = self.field_key(field);
                if key.is_empty() {
                    reject(self,
                        format!("field '{}' of constructor '{}' renames its JSON key to the empty string", field.name, con.name),
                        "the field name becomes the field's key in the JSON object, and mata-ll keeps one shared, non-empty external name per field (the LuaDict table key and the JSON key); give `as` a non-empty string.");
                    return false;
                }
                if tagged && key == "tag" {
                    reject(self,
                        format!("field '{}' of constructor '{}' has the JSON key \"tag\", which collides with the \"tag\" key the codec uses to tell constructors apart", field.name, con.name),
                        "a multi-constructor type maps to {\"tag\":\"Con\", …} with record fields inline in the same object; rename the field, or rename its key with `as \"otherKey\"`.");
                    return false;
                }
                if let Some(prev) = seen.insert(key.clone(), &field.name) {
                    reject(self,
                        format!("fields '{}' and '{}' of constructor '{}' both map to the JSON key \"{}\"", prev, field.name, con.name, key),
                        "each record field becomes one key in the JSON object, so two fields sharing a key would silently overwrite each other; rename one with `as \"otherKey\"`.");
                    return false;
                }
            }
        }
        true
    }

    /// The checks every derived JSON instance shares — the class and its
    /// combinators in scope, no type parameters, no GADT/existential
    /// constructors, valid keys/tags — reporting the first failure through
    /// reject_derive. Returns whether the encoding is TAGGED (a multi-
    /// constructor type, or a lone nullary constructor whose NAME is the
    /// payload; the two directions must agree on this) and each
    /// constructor's registered field types.
    fn json_derive_preamble(
        &mut self,
        dir: JsonDir,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Option<(bool, Vec<Vec<Ty>>)> {
        let class = dir.class();
        // The class and every combinator the generated codec calls live in
        // the JSON library module; without the import nothing can resolve.
        // The probe goes through json_fn: the combinators exist under their
        // canonical `JSON.<name>` whenever some module of the program
        // imports JSON (bare when the program IS the JSON module).
        let probe = self.json_fn(dir.scope_probe());
        if !self.classes.contains_key(&self.library_class("JSON", class)) || self.env.lookup(&probe).is_none() {
            self.reject_derive(class, type_name,
                &format!("the {} class and its {} combinators are not in scope", class, dir.noun()),
                &format!("the {} class and the codec combinators the derived {} calls ({}) live in the JSON library module; add `import JSON` at the top of this file.",
                    class, dir.noun(), dir.scope_examples()));
            return None;
        }
        if !type_vars.is_empty() {
            self.reject_derive(class, type_name,
                &format!("'{}' has type parameters", type_name),
                &format!("a derived {n} must pick one concrete {n} per field at compile time, and a field whose type is a type parameter has none. GHC's aeson handles this with a `{c} a` constraint on the instance; mata-ll does not derive constrained codecs, so derive {c} for concrete types only (wrap each instantiation you need in its own data type).",
                    n = dir.noun(), c = class));
            return None;
        }
        // Registry-backed vanilla check, exactly like the structural
        // derives: a plain GADT-SYNTAX constructor is fine (its field
        // types come from the registry), only result refinement or
        // existentials have no per-field types to pick codecs by.
        if let Some((con_name, why)) = self.non_vanilla_constructor(type_vars, constructors) {
            self.reject_derive(class, type_name,
                &format!("constructor '{}' {}", con_name, why),
                &format!("{} must name every field's type to choose how to {} it, which existential and result-refining constructors do not allow.",
                    dir.a_noun(), dir.verb()));
            return None;
        }
        // A codec is a convention for writing each constructor as JSON; a
        // type without constructors has no value to encode and no JSON
        // text that decodes to one. Rejected like its `Generic` derive
        // (the representation has no `V1`), not given an invented form.
        if constructors.is_empty() {
            self.reject_derive(class, type_name,
                "a type with no constructors has no JSON form",
                &format!("a derived codec maps each constructor to a JSON value, and '{}' has none. Write the {} instance by hand if the type must be a field of a derived codec.",
                    self.source_name(type_name), class));
            return None;
        }
        let single_nullary = constructors.len() == 1 && self.derived_is_nullary(&constructors[0]);
        let tagged = constructors.len() > 1 || single_nullary;
        if !self.validate_json_keys(class, type_name, constructors, tagged) {
            return None;
        }
        // Constructor field types as registered in pass 1.
        let con_field_tys: Vec<Vec<Ty>> =
            constructors.iter().map(|con| self.derived_field_tys(con)).collect();
        Some((tagged, con_field_tys))
    }

    /// Generate `fromJSON` for a data type: `fromJSON_T :: Json -> Either String T`
    /// built from the JSON module's decoder combinators, plus the FromJSON
    /// instance registration.
    ///
    /// Decoding convention (mirrors aeson's defaultOptions where mata-ll can):
    /// - a single-constructor record decodes from an object keyed by the
    ///   fields' effective keys (the `as "key"` rename when present, the
    ///   Haskell field name otherwise): `data P = P { x :: Int }` ⇐ `{"x":1}`
    /// - a single positional constructor decodes from its argument directly
    ///   (one field) or from an array of its arguments (several)
    /// - a multi-constructor type (or a lone nullary constructor) is tagged:
    ///   the value is either the bare constructor name as a string (nullary
    ///   constructors only) or an object with "tag":"Con" — record fields
    ///   inline in the same object, positional arguments under "contents"
    /// - a `Maybe t` record field decodes a missing key, null, or the value
    /// - unknown object keys are ignored (as aeson does)
    ///
    /// note: aeson encodes only ALL-nullary sum types as bare strings; this
    /// decoder accepts both the bare string and the tagged-object form for any
    /// nullary constructor, since a reasonable encoder may emit either.
    /// note: `Maybe (Maybe a)` cannot round-trip under the null-is-Nothing
    /// convention — `Just Nothing` has no JSON form distinct from `Nothing`
    /// (the same collapse the "Just injective" codegen note documents).
    pub(super) fn derive_fromjson(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        let reject = |checker: &mut Self, reason: String, note: &str| {
            checker.reject_derive("FromJSON", type_name, &reason, note);
        };
        let Some((tagged, con_field_tys)) =
            self.json_derive_preamble(JsonDir::Decode, type_name, type_vars, constructors)
        else {
            return vec![];
        };

        let result_ty = Ty::Con(type_name.to_string());
        let estr = Self::estr_ty(&result_ty);
        let json = self.json_ty();
        let str_ty = Ty::Con("String".into());
        let bool_ty = Ty::Con("Bool".into());
        let mangled = self.json_codec_name(JsonDir::Decode, type_name);

        let body_inner: TExpr = if tagged {
            // "'A', 'B' or 'C'" for the unknown-tag message — the effective
            // tags (the `as "name"` rename when present): a runtime decode
            // error names what the document must contain, and the document
            // carries the external tag, not the source constructor name.
            let names: Vec<String> = constructors.iter().map(|c| format!("'{}'", self.con_tag(c))).collect();
            let expected = match names.len() {
                1 => names[0].clone(),
                _ => format!("{} or {}", names[..names.len() - 1].join(", "), names[names.len() - 1]),
            };

            // Per-constructor decode bodies for the tagged-object form; report
            // every unsupported field before bailing out.
            let mut con_bodies: Vec<TExpr> = Vec::new();
            let mut failed = false;
            for (con, ftys) in constructors.iter().zip(&con_field_tys) {
                match self.fromjson_tagged_con_body(con, ftys, &estr, &result_ty) {
                    Ok(e) => con_bodies.push(e),
                    Err((reason, note)) => {
                        reject(self, reason, &note);
                        failed = true;
                    }
                }
            }
            if failed { return vec![]; }

            // Bare-string form: only a nullary constructor may be a bare string.
            let mut str_chain = Self::jx_call(
                &self.json_fn("jBadTag"),
                vec![Self::jx_str(&expected), Self::jx_var("_s", str_ty.clone())],
                estr.clone(),
            );
            for (con, ftys) in constructors.iter().zip(&con_field_tys).rev() {
                let then_branch = if ftys.is_empty() {
                    // TIR construction uses the canonical name; the compared
                    // JSON tag strings are the effective tags (the `as
                    // "name"` rename when present, the source name otherwise).
                    Self::jx_ok_con(&con.name, &[], &result_ty, &estr)
                } else {
                    Self::jx_call(&self.json_fn("jTagNeedsObject"), vec![Self::jx_str(&self.con_tag(con))], estr.clone())
                };
                str_chain = TExpr::new(TExprKind::If {
                    cond: Box::new(TExpr::new(TExprKind::InfixApp {
                        op: "==".into(),
                        lhs: Box::new(Self::jx_var("_s", str_ty.clone())),
                        rhs: Box::new(Self::jx_str(&self.con_tag(con))),
                    }, bool_ty.clone())),
                    then_branch: Box::new(then_branch),
                    else_branch: Box::new(str_chain),
                }, estr.clone());
            }

            // Tagged-object form: dispatch on the decoded "tag" field.
            let mut tag_chain = Self::jx_call(
                &self.json_fn("jBadTag"),
                vec![Self::jx_str(&expected), Self::jx_var("_tag", str_ty.clone())],
                estr.clone(),
            );
            for (con, con_body) in constructors.iter().zip(con_bodies).rev() {
                tag_chain = TExpr::new(TExprKind::If {
                    cond: Box::new(TExpr::new(TExprKind::InfixApp {
                        op: "==".into(),
                        lhs: Box::new(Self::jx_var("_tag", str_ty.clone())),
                        rhs: Box::new(Self::jx_str(&self.con_tag(con))),
                    }, bool_ty.clone())),
                    then_branch: Box::new(con_body),
                    else_branch: Box::new(tag_chain),
                }, estr.clone());
            }
            let obj_body = Self::jx_bind_either(
                Self::jx_call(
                    &self.json_fn("jFieldWith"),
                    vec![
                        Self::jx_var(&self.json_fn("fromJSONString"), Ty::arrow(json.clone(), Self::estr_ty(&str_ty))),
                        Self::jx_str("tag"),
                        Self::jx_var("_j", json.clone()),
                    ],
                    Self::estr_ty(&str_ty),
                ),
                "_tag", str_ty.clone(), tag_chain, estr.clone(),
            );

            TExpr::new(TExprKind::Case {
                scrutinee: Box::new(Self::jx_var("_j", json.clone())),
                branches: vec![
                    TCaseBranch {
                        pattern: TPattern::ctor(
                            self.library_con("JSON", "JStr"),
                            vec![TPattern::Var("_s".into(), str_ty.clone())],
                        ),
                        guards: vec![],
                        body: Some(str_chain),
                    },
                    TCaseBranch {
                        pattern: TPattern::ctor(
                            self.library_con("JSON", "JObj"),
                            vec![TPattern::Wildcard],
                        ),
                        guards: vec![],
                        body: Some(obj_body),
                    },
                    TCaseBranch {
                        pattern: TPattern::Wildcard,
                        guards: vec![],
                        body: Some(Self::jx_call(
                            &self.json_fn("jExpectTagged"),
                            vec![Self::jx_var("_j", json.clone())],
                            estr.clone(),
                        )),
                    },
                ],
            }, estr.clone())
        } else {
            // Single non-nullary constructor: untagged.
            let con = &constructors[0];
            let ftys = &con_field_tys[0];
            let built = match &con.fields {
                ConstructorFields::Named(fields) if !fields.is_empty() => {
                    self.fromjson_named_body(&con.name, fields, ftys, &estr, &result_ty)
                }
                _ if ftys.len() == 1 => {
                    self.fromjson_positional_chain(
                        &con.name, self.source_name(&con.name), ftys,
                        vec![Self::jx_var("_j", json.clone())],
                        &estr, &result_ty,
                    )
                }
                _ => {
                    let arr_ty = Ty::list(json.clone());
                    let elems: Vec<TExpr> = (0..ftys.len()).map(|i| {
                        Self::jx_call(
                            &self.json_fn("jNth"),
                            vec![Self::jx_int(i as i64), Self::jx_var("_xs", arr_ty.clone())],
                            json.clone(),
                        )
                    }).collect();
                    self.fromjson_positional_chain(&con.name, self.source_name(&con.name), ftys, elems, &estr, &result_ty)
                        .map(|chain| {
                            let arrn = Self::jx_call(
                                &self.json_fn("jExpectArrN"),
                                vec![
                                    Self::jx_str(self.source_name(&con.name)),
                                    Self::jx_int(ftys.len() as i64),
                                    Self::jx_var("_j", json.clone()),
                                ],
                                Self::estr_ty(&arr_ty),
                            );
                            Self::jx_bind_either(arrn, "_xs", arr_ty, chain, estr.clone())
                        })
                }
            };
            match built {
                Ok(e) => e,
                Err((reason, note)) => {
                    reject(self, reason, &note);
                    return vec![];
                }
            }
        };

        // Tag every failure with the type being decoded.
        let body = Self::jx_call(
            &self.json_fn("jContext"),
            vec![Self::jx_str(self.source_name(type_name)), body_inner],
            estr.clone(),
        );

        // The class's defaulted fromJSONField, specialized to this type's
        // decoder. register_instance bypasses the default-method fill that
        // source instances get, so the derive must provide it itself — the
        // generic decoder (genericFromJSON) reads every record field through
        // fromJSONField, including fields of natively-derived types.
        let field_fn = minted(&self.library_value("JSON", "fromJSONField"), type_name);
        let dec_ty = Ty::arrow(json.clone(), estr.clone());
        let field_body = Self::jx_call(
            &self.json_fn("jFieldWith"),
            vec![
                Self::jx_var(&mangled, dec_ty),
                Self::jx_var("_k", str_ty.clone()),
                Self::jx_var("_j", json.clone()),
            ],
            estr.clone(),
        );

        // Register the instance
        let mut method_fns = HashMap::new();
        method_fns.insert(self.library_value("JSON", "fromJSON"), mangled.clone());
        method_fns.insert(self.library_value("JSON", "fromJSONField"), field_fn.clone());
        // A codec derives for a type without parameters only
        // (`json_derive_preamble`), so the context is empty.
        self.register_derived_instance(
            self.library_class("JSON", "FromJSON"), result_ty.clone(), method_fns, type_name, vec![]);

        vec![TFunction {
            name: mangled,
            ty: Ty::arrow(json.clone(), estr.clone()),
            clauses: vec![TClause {
                span: None,
                patterns: vec![TPattern::Var("_j".into(), self.json_ty())],
                guards: vec![],
                body: Some(body),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        },
        TFunction {
            name: field_fn,
            ty: Ty::arrow(str_ty, Ty::arrow(json, estr.clone())),
            clauses: vec![TClause {
                span: None,
                patterns: vec![
                    TPattern::Var("_k".into(), Ty::Con("String".into())),
                    TPattern::Var("_j".into(), self.json_ty()),
                ],
                guards: vec![],
                body: Some(field_body),
                where_binds: vec![],
            }],
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        }]
    }

    // --- ToJSON deriving ---

    /// `("key", val)` — one pair of a JSON object, of type `(String, Json)`.
    pub(super) fn jx_pair(&self, key: &str, val: TExpr) -> TExpr {
        let ty = Ty::Tuple(vec![Ty::Con("String".into()), self.json_ty()]);
        TExpr::new(TExprKind::Tuple(vec![Self::jx_str(key), val]), ty)
    }

    /// A literal cons list `e0 : e1 : … : []` of the given element type.
    pub(super) fn jx_list(elems: Vec<TExpr>, elem_ty: Ty) -> TExpr {
        let list_ty = Ty::list(elem_ty);
        let mut out = TExpr::new(TExprKind::Con("[]".into()), list_ty.clone());
        for e in elems.into_iter().rev() {
            out = TExpr::new(TExprKind::InfixApp {
                op: ":".into(),
                lhs: Box::new(e),
                rhs: Box::new(out),
            }, list_ty.clone());
        }
        out
    }

    /// `JObj [pair0, pair1, …]`
    pub(super) fn jx_obj(&self, pairs: Vec<TExpr>) -> TExpr {
        let pair_ty = Ty::Tuple(vec![Ty::Con("String".into()), self.json_ty()]);
        let list = Self::jx_list(pairs, pair_ty);
        let con_ty = Ty::arrow(list.ty.clone(), self.json_ty());
        Self::jx_app(TExpr::new(TExprKind::Con(self.library_con("JSON", "JObj")), con_ty), list, self.json_ty())
    }

    /// `JStr "s"`
    pub(super) fn jx_jstr(&self, s: &str) -> TExpr {
        let con_ty = Ty::arrow(Ty::Con("String".into()), self.json_ty());
        Self::jx_app(TExpr::new(TExprKind::Con(self.library_con("JSON", "JStr")), con_ty), Self::jx_str(s), self.json_ty())
    }

    /// `JArr [e0, e1, …]`
    pub(super) fn jx_jarr(&self, elems: Vec<TExpr>) -> TExpr {
        let list = Self::jx_list(elems, self.json_ty());
        let con_ty = Ty::arrow(list.ty.clone(), self.json_ty());
        Self::jx_app(TExpr::new(TExprKind::Con(self.library_con("JSON", "JArr")), con_ty), list, self.json_ty())
    }

    /// Encode constructor argument #i: the resolved encoder applied to the
    /// pattern variable `_x{i}` the clause binds it to.
    pub(super) fn tojson_arg(&self, i: usize, fty: &Ty) -> Result<TExpr, (String, String)> {
        let enc = self.tojson_field_encoder(fty)?;
        Ok(Self::jx_app(enc, Self::jx_var(&format!("_x{}", i), fty.clone()), self.json_ty()))
    }

    /// The `("key", encoded value)` pairs of a record constructor, keyed by
    /// the fields' effective keys — the same keys `fromjson_named_body`
    /// decodes, and the same shared external name LuaDict uses as the Lua
    /// table key. A Maybe field encodes Nothing as null (via toJSONMaybe in
    /// the field encoder); the decoder's jOptFieldWith reads null back as
    /// Nothing, so the pair round-trips.
    pub(super) fn tojson_named_pairs(
        &self,
        con_name: &str,
        fields: &[RecordField],
        field_tys: &[Ty],
    ) -> Result<Vec<TExpr>, (String, String)> {
        let mut pairs = Vec::new();
        for (i, field) in fields.iter().enumerate() {
            let val = self.tojson_arg(i, &field_tys[i]).map_err(|e| Self::fromjson_field_err(
                format!("field '{}' of constructor '{}' cannot be encoded", field.name, con_name), e))?;
            pairs.push(self.jx_pair(&self.field_key(field), val));
        }
        Ok(pairs)
    }

    /// Encode one constructor's value (its arguments are bound to `_x0` …):
    /// - record fields → a JSON object keyed by the effective keys, with
    ///   `"tag":"Con"` prepended in a tagged type;
    /// - a nullary constructor → the bare string `"Con"` (only reachable
    ///   tagged: a lone nullary constructor is tagged by definition);
    /// - positional arguments → the encoded argument itself (one) or an
    ///   array (several), under `"contents"` in a tagged type.
    ///
    /// Every emitted tag string is the constructor's effective tag (the
    /// `as "name"` rename when present, the source name otherwise) — the
    /// same string the derived decoder dispatches on. Derive-time error
    /// messages keep the source name.
    pub(super) fn tojson_con_body(
        &self,
        con: &Constructor,
        field_tys: &[Ty],
        tagged: bool,
    ) -> Result<TExpr, (String, String)> {
        match &con.fields {
            ConstructorFields::Named(fields) if !fields.is_empty() => {
                let mut pairs = self.tojson_named_pairs(&con.name, fields, field_tys)?;
                if tagged {
                    pairs.insert(0, self.jx_pair("tag", self.jx_jstr(&self.con_tag(con))));
                }
                Ok(self.jx_obj(pairs))
            }
            _ if field_tys.is_empty() => Ok(self.jx_jstr(&self.con_tag(con))),
            _ => {
                let args: Vec<TExpr> = field_tys.iter().enumerate().map(|(i, fty)| {
                    self.tojson_arg(i, fty).map_err(|e| Self::fromjson_field_err(
                        format!("argument {} of constructor '{}' cannot be encoded", i + 1, con.name), e))
                }).collect::<Result<_, _>>()?;
                let contents = if field_tys.len() == 1 {
                    args.into_iter().next().unwrap()
                } else {
                    self.jx_jarr(args)
                };
                if tagged {
                    Ok(self.jx_obj(vec![
                        self.jx_pair("tag", self.jx_jstr(&self.con_tag(con))),
                        self.jx_pair("contents", contents),
                    ]))
                } else {
                    Ok(contents)
                }
            }
        }
    }

    /// Generate `toJSON` for a data type: `toJSON_T :: T -> Json` built from
    /// the JSON module's encoder combinators, plus the ToJSON instance
    /// registration. The exact mirror of `derive_fromjson`, so
    /// `fromJSON (parseJSON (encodeToJSON x)) == Right x` round-trips.
    ///
    /// Encoding convention (mirrors aeson's defaultOptions where mata-ll can):
    /// - a single-constructor record encodes to an object keyed by the
    ///   fields' effective keys (the `as "key"` rename when present, the
    ///   Haskell field name otherwise): `data P = P { x :: Int }` ⇒ `{"x":1}`
    /// - a single positional constructor encodes to its argument directly
    ///   (one field) or an array of its arguments (several)
    /// - a multi-constructor type (or a lone nullary constructor) is tagged:
    ///   a nullary constructor is the bare constructor name as a string, and
    ///   a constructor with fields is an object with "tag":"Con" — record
    ///   fields inline in the same object, positional arguments under
    ///   "contents"
    /// - a `Maybe t` record field encodes Nothing as null (the key stays
    ///   present, as aeson's defaultOptions does)
    ///
    /// note: aeson emits `{"tag":"A"}` for a nullary constructor of a MIXED
    /// sum and the bare string only for all-nullary sums; mata-ll emits the
    /// bare string for every nullary constructor. The derived decoder accepts
    /// both forms, so mata-ll round-trips and aeson-encoded data both decode.
    pub(super) fn derive_tojson(
        &mut self,
        type_name: &str,
        type_vars: &[String],
        constructors: &[Constructor],
    ) -> Vec<TFunction> {
        let reject = |checker: &mut Self, reason: String, note: &str| {
            checker.reject_derive("ToJSON", type_name, &reason, note);
        };
        let Some((tagged, con_field_tys)) =
            self.json_derive_preamble(JsonDir::Encode, type_name, type_vars, constructors)
        else {
            return vec![];
        };

        let result_ty = Ty::Con(type_name.to_string());
        let json = self.json_ty();
        let mangled = self.json_codec_name(JsonDir::Encode, type_name);

        // One clause per constructor; report every unsupported field before
        // bailing out.
        let mut clauses = Vec::new();
        let mut failed = false;
        for (con, ftys) in constructors.iter().zip(&con_field_tys) {
            match self.tojson_con_body(con, ftys, tagged) {
                Ok(body) => {
                    let args = ftys.iter().enumerate()
                        .map(|(i, t)| TPattern::Var(format!("_x{}", i), t.clone()))
                        .collect();
                    clauses.push(TClause {
                        span: None,
                        patterns: vec![TPattern::ctor(con.name.clone(), args)],
                        guards: vec![],
                        body: Some(body),
                        where_binds: vec![],
                    });
                }
                Err((reason, note)) => {
                    reject(self, reason, &note);
                    failed = true;
                }
            }
        }
        if failed { return vec![]; }

        // Register the instance
        let mut method_fns = HashMap::new();
        method_fns.insert(self.library_value("JSON", "toJSON"), mangled.clone());
        // A codec derives for a type without parameters only
        // (`json_derive_preamble`), so the context is empty.
        self.register_derived_instance(
            self.library_class("JSON", "ToJSON"), result_ty.clone(), method_fns, type_name, vec![]);

        vec![TFunction {
            name: mangled,
            ty: Ty::arrow(result_ty, json),
            clauses,
            specialized: false,
            spec_origin: None,
            dict_params: vec![],
            derived_strict: false,
        }]
    }
}

/// What a method of a newtype's derived `Eq`/`Ord` yields from the wrapped
/// type's method: its result as it is (`Bool`, `Ordering`), or the wrapped
/// value put back under the constructor (`max`, `min`).
enum NewtypeResult {
    Plain(Ty),
    Wrapped,
}

/// The two derived JSON codecs differ only in these words and types; the
/// field-codec resolution and the derive preamble are written once over
/// this table.
#[derive(Clone, Copy)]
enum JsonDir {
    Decode,
    Encode,
}

impl JsonDir {
    fn class(self) -> &'static str {
        match self { JsonDir::Decode => "FromJSON", JsonDir::Encode => "ToJSON" }
    }
    /// The combinator/function prefix — `fromJSONInt`, … — and the name of
    /// the class's codec method.
    fn prefix(self) -> &'static str {
        match self { JsonDir::Decode => "fromJSON", JsonDir::Encode => "toJSON" }
    }
    /// A decoder maps `Json -> Either String t`; an encoder `t -> Json`.
    fn codec_ty(self, json: &Ty, field_ty: &Ty) -> Ty {
        match self {
            JsonDir::Decode => Ty::arrow(json.clone(), Checker::estr_ty(field_ty)),
            JsonDir::Encode => Ty::arrow(field_ty.clone(), json.clone()),
        }
    }
    /// A library name whose presence shows the JSON module is imported.
    fn scope_probe(self) -> &'static str {
        match self { JsonDir::Decode => "jContext", JsonDir::Encode => "toJSONList" }
    }
    fn scope_examples(self) -> &'static str {
        match self {
            JsonDir::Decode => "jContext, jFieldWith, …",
            JsonDir::Encode => "toJSONList, toJSONMaybe, …",
        }
    }
    fn noun(self) -> &'static str {
        match self { JsonDir::Decode => "decoder", JsonDir::Encode => "encoder" }
    }
    fn a_noun(self) -> &'static str {
        match self { JsonDir::Decode => "a decoder", JsonDir::Encode => "an encoder" }
    }
    fn verb(self) -> &'static str {
        match self { JsonDir::Decode => "decode", JsonDir::Encode => "encode" }
    }
    fn gerund(self) -> &'static str {
        match self { JsonDir::Decode => "decoding", JsonDir::Encode => "encoding" }
    }
    fn produce(self) -> &'static str {
        match self { JsonDir::Decode => "produce", JsonDir::Encode => "serialize" }
    }
    fn past(self) -> &'static str {
        match self { JsonDir::Decode => "decoded from JSON", JsonDir::Encode => "encoded to JSON" }
    }
    fn tuple_convention(self) -> &'static str {
        match self {
            JsonDir::Decode => "decodes tuples from fixed-length arrays",
            JsonDir::Encode => "encodes tuples as fixed-length arrays",
        }
    }
}

/// How a derived `Show` writes one constructor (`Checker::show_form`).
enum ShowForm {
    /// Between its two fields: `l op r`, with `op` as it is written in
    /// infix position (`:+:`, `` `Tag` ``) and `prec` the constructor's
    /// precedence — the operands are shown one above it, and the whole is
    /// parenthesized above it.
    Infix { op: String, prec: i64 },
    /// In front of its fields, under `name` as it is written in prefix
    /// position: the identifier, or the operator in parentheses
    /// (`symbolic`).
    Prefix { name: String, symbolic: bool },
}

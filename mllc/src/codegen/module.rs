//! Module-level emission: data-type registration and the layout of the
//! generated file's body.
//!
//! `register_data_type` records constructor tags, newtypes, record accessors
//! and the LuaDict layouts (string-tagged enums, name-keyed records) so that
//! construction, pattern matching, accessors and the FFI decoder all agree on
//! one representation. `module_stmts` builds the body as one statement list:
//! provenance locals, forward declarations packed into `__mll_fn` slots to
//! stay under Lua's 200-local limit, constructors
//! (`data_constructor_stmts`), functions, and the export table
//! (`Stmt::ReturnTable`). Boundary template lines (the accessor wrapper, the
//! export runner's box-unwrapping, the entry-point condition) stay as
//! `Stmt::Raw` bridges.

use crate::embed;
use crate::tir::*;
use crate::types::Ty;
use super::CodeGen;
use super::lua::{Block, Expr, FuncBody, Item, Stmt};
use super::names::{lua_field_assign, lua_field_index, lua_quoted_string, sanitize_name};

/// First line of the entry-point section. `generate` (codegen/mod.rs) locates
/// this exact `Stmt::Raw` in the finished statement list to compute
/// `CompileResult::entry_point_start`, so the section boundary is defined
/// once, here, at emission — front-ends must consume the published offset,
/// never rediscover the boundary by scanning the rendered text.
pub(super) const ENTRY_POINT_COMMENT: &str =
    "-- Entry point (run main unless this file was loaded via require)";

/// Runtime prelude names seeded as KNOWN and CONCRETE (never thunks —
/// plain locals of the runtime chunk), so references skip `__force`
/// throughout user code. `undefined` must NOT be here: the runtime binds
/// it to a THUNK (`local undefined = __thunk(...)`), and concreteness
/// feeds is_cheap_to_force / pure_value_bare_is_safe — seeding it claimed
/// forcing `undefined` is a harmless no-op, so `pure undefined` escaped
/// BARE and the consumer's `__mll_run` forced it, raising where GHC binds
/// the bottom unforced (case_pure_bottom / if_pure_bottom). Every name
/// here is pinned to a binding in the runtime text by the prelude-name
/// check (codegen::contract_tests).
pub(super) const RUNTIME_VALUE_SEEDS: &[&str] = &[
            "__force", "__thunk", "__mll_seq", "__mll_cons", "__mll_lazy_cons", "__mll_head",
            "__mll_tail", "__mll_tail_lazy", "__mll_run", "__mll_run_tail", "__mll_run_st",
            "__mll_ffi_decode",
            "not_", "engage", "liftIO", "show", "error_", "fail_IO", "fail_LuaIO",
            "pure", "return_", "Just",
            "minBound_Int", "maxBound_Int", "minBound_Bool", "maxBound_Bool",
            "show_Int", "show_Number", "show_String", "show_Bool",
            "show_ByteString",
            "show_Unit",
            "showsPrec", "showsPrec_Int", "showsPrec_Number", "showsPrec_String",
            "showsPrec_Bool",
            "showsPrec_ByteString", "showsPrec_Unit",
            "__mll_shows_prec",
            "eq_Int", "eq_Number", "eq_String", "eq_Bool", "eq_ByteString",
            "eq_Unit",
            "ne_Int", "ne_Number", "ne_String", "ne_Bool", "ne_ByteString",
            "ne_Unit",
            "ord_lt__Unit", "ord_gt__Unit", "ord_le__Unit", "ord_ge__Unit",
            "ord_compare__Unit",
            "ord_lt__Int", "ord_lt__Number", "ord_lt__String",
            "ord_gt__Int", "ord_gt__Number", "ord_gt__String",
            "ord_le__Int", "ord_le__Number", "ord_le__String",
            "ord_ge__Int", "ord_ge__Number", "ord_ge__String",
            "ord_compare__Int", "ord_compare__Number", "ord_compare__String",
            "ord_lt__ByteString", "ord_gt__ByteString", "ord_le__ByteString",
            "ord_ge__ByteString", "ord_compare__ByteString",
            "ord_max__Int", "ord_max__Number", "ord_max__String",
            "ord_max__ByteString", "ord_max__Unit",
            "ord_min__Int", "ord_min__Number", "ord_min__String",
            "ord_min__ByteString", "ord_min__Unit",
            "__mll_bool_n", "ord_lt__Bool", "ord_gt__Bool", "ord_le__Bool",
            "ord_ge__Bool", "ord_compare__Bool", "ord_max__Bool", "ord_min__Bool",
            "head", "tail", "map", "filter", "take", "drop", "zipWith",
            "foldr", "foldl", "foldl_prime",
            "__mll_hashstr", "__mll_hm_lt", "hashmap_empty", "hashmap_insert", "hashmap_lookup", "__mll_hm_slot",
            "hashmap_delete", "hashmap_size", "hashmap_keys", "hashmap_values",
            "hashmap_member", "hashmap_fromList", "hashmap_toList",
            "__mll_list_append", "__mll_list_index", "semigroup_String",
            "string_mconcat_prim",
            "__mll_show_list", "__mll_show_arg", "__mll_show_maybe", "__mll_list_eq", "__mll_maybe_eq", "__mll_eq",
            "__mll_try", "__mll_pcall", "__mll_iter", "getArgs", "exit_",
            "try_", "catch_",
            "__mll_bxor", "__mll_band", "__mll_bor", "__mll_bnot",
            "__mll_shl", "__mll_shr", "__mll_math_type",
            "__mll_div", "__mll_mod", "__mll_div_fn", "__mll_mod_fn",
            "__mll_quot", "__mll_rem", "__mll_quot_fn", "__mll_rem_fn",
            "negate_Int", "negate_Number", "abs_Int", "abs_Number",
            "signum_Int", "signum_Number", "fromInteger_Int", "fromInteger_Number",
            "recip_Number", "fromRational_Number",
            "quotRem_Int", "divMod_Int",
            "__mll_array_from_list", "__mll_array_index", "__mll_array_length",
            "__mll_bs_empty", "__mll_bs",
];

/// Source names seeded as known top-level functions THROUGH
/// `sanitize_name` (so has_unknown_call recognizes them): every runtime
/// rename's source (names.rs RUNTIME_RENAMES), every ST array /
/// IORef intrinsic (crate::intrinsics), and the Prelude names that
/// sanitize to themselves.
pub(super) fn builtin_source_seeds() -> impl Iterator<Item = &'static str> {
    super::names::RUNTIME_RENAMES
        .iter()
        .map(|(source, _)| *source)
        .chain(crate::intrinsics::ST_INTRINSICS.iter().map(|i| i.source))
        .chain(["pure", "show", "undefined"].iter().copied())
}

impl CodeGen {
    pub(super) fn register_data_type(&mut self, def: &TDataDef) {
        let is_enum = def.constructors.iter().all(|c| matches!(&c.fields, TConFields::Positional(f) if f.is_empty()));
        for (i, con) in def.constructors.iter().enumerate() {
            // `constructor_info` resolves by first match, so a second
            // registration of the same name with a different tag would be
            // silently ignored while the typechecker (last-writer-wins map)
            // used the other one — the exact split-brain that produced silent
            // miscompiles before constructor shadowing/duplicate detection.
            // The typechecker guarantees unique names here; enforce it.
            if let Some((prev_ty, prev_idx, prev_total, prev_enum)) = self.constructors.iter()
                .find(|(cn, ..)| cn == &con.name)
                .map(|(_, tn, idx, total, en)| (tn.clone(), *idx, *total, *en))
                && (prev_ty.as_str(), prev_idx, prev_total, prev_enum)
                    != (def.name.as_str(), i + 1, def.constructors.len(), is_enum) {
                    panic!(
                        "internal compiler error: constructor '{}' of '{}' reached codegen \
                         under the same name as a constructor of '{}' with a different tag — \
                         the typechecker's duplicate/shadowing handling should have prevented this",
                        con.name, def.name, prev_ty,
                    );
                }
            self.constructors.push((con.name.clone(), def.name.clone(), i + 1, def.constructors.len(), is_enum));
        }
        // A LuaDict type is one of two shapes (validated by the typechecker's
        // derive_luadict): an all-field-less sum type laid out as Lua strings,
        // or a single record constructor laid out as a name-keyed table.
        // Distinguish them the same way the typechecker does — by whether every
        // constructor is field-less — so construction and pattern matching
        // agree, including on the degenerate empty-record case.
        let all_field_less = def.constructors.iter().all(|c| match &c.fields {
            TConFields::Positional(fs) => fs.is_empty(),
            TConFields::Named(fs) => fs.is_empty(),
        });
        if def.is_luadict && all_field_less {
            // LuaDict all-nullary sum type: each constructor is a Lua string at
            // runtime (its `as "tag"` rename, or its name). Record the tag so
            // construction and pattern matching agree on the string.
            for con in &def.constructors {
                self.luadict_enum_tag.insert(con.name.clone(), con.effective_tag().to_string());
            }
        } else if def.is_luadict
            && let Some(con) = def.constructors.first()
                && let TConFields::Named(fields) = &con.fields {
                    // Every map stores the *effective* Lua key — the `as "key"`
                    // rename when present, the Haskell field name otherwise —
                    // so construction, pattern matching, accessors, record
                    // update and the FFI decoder all agree on the table layout.
                    let keys: Vec<String> = fields.iter()
                        .map(|f| f.effective_key().to_string())
                        .collect();
                    for field in fields {
                        self.luadict_field_key.insert(
                            sanitize_name(&field.name),
                            field.effective_key().to_string(),
                        );
                    }
                    self.luadict_con_fields.insert(con.name.clone(), keys);
                }
    }

    /// Fill `deferring_actions`: the module-level action definitions whose
    /// slot holds a closure that only performs — a nullary IO value
    /// (`is_nullary_action_value`) or a performer / action-builder pair
    /// (`splits_performer`) whose body has nothing to evaluate before its
    /// first effect (`action_eval_total`).
    ///
    /// The LEAST fixed point, grown from the empty set: a definition whose
    /// body is a call of another (`main = run 10`, `greet s = emit (s <>
    /// "!")`) defers exactly when the callee does, and one that reaches
    /// itself without a bind chain in between (`spin n = spin (n + 1)`)
    /// never enters — evaluating `spin 0` diverges in GHC, and so does its
    /// evaluating builder. A name counts only when EVERY definition of it
    /// classifies (duplicates in the merged module share one slot), and a
    /// reference counts only where no binder of the clause shadows the
    /// name (the clause-wide shadow set the demand analysis uses).
    fn classify_deferring_actions(&mut self, module: &TModule) {
        // Each definition as `function_stmts` emits it: a guarded value
        // binding is its guard chain (`desugar_guarded_value`).
        let views: Vec<std::borrow::Cow<'_, TFunction>> = module
            .functions
            .iter()
            .chain(module.instance_fns.iter())
            .map(|f| match Self::desugar_guarded_value(f, &f.name) {
                Some(d) => std::borrow::Cow::Owned(d),
                None => std::borrow::Cow::Borrowed(f),
            })
            .collect();
        let mut candidates: std::collections::HashMap<&str, (usize, Vec<&TFunction>)> =
            std::collections::HashMap::new();
        let mut excluded: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for f in views.iter().map(|f| f.as_ref()) {
            if f.clauses.is_empty() {
                continue;
            }
            if Self::is_nullary_action_value(f) || Self::splits_performer(f) {
                let arity = Self::emitted_value_arity(f);
                let entry = candidates.entry(f.name.as_str()).or_insert((arity, Vec::new()));
                if entry.0 != arity {
                    excluded.insert(f.name.as_str());
                }
                entry.1.push(f);
            } else {
                excluded.insert(f.name.as_str());
            }
        }
        let no_local_rows = std::collections::HashMap::new();
        let mut deferring: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        loop {
            let mut grew = false;
            for (name, (arity, defs)) in &candidates {
                if excluded.contains(name) || deferring.contains_key(name) {
                    continue;
                }
                let all_total = defs.iter().all(|f| {
                    let clause = &f.clauses[0];
                    let shadow = crate::demand::clause_shadow_set(clause, &no_local_rows);
                    Self::action_eval_total(
                        clause.plain_body(),
                        &|n| shadow.contains(n),
                        // The count is of VALUE arguments: a
                        // dictionary-taking definition is reached by a
                        // dictionary call, which carries its dictionaries
                        // apart. (An inline candidate's call site re-emits
                        // its body; `action_eval_is_total` tests that
                        // against the live tables at an emission site.)
                        &|n, n_args| deferring.get(n) == Some(&n_args),
                    )
                });
                if all_total {
                    deferring.insert(name, *arity);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        self.deferring_actions = deferring.keys().map(|n| n.to_string()).collect();
    }

    pub(super) fn module_stmts(&mut self, module: &TModule) -> Vec<Stmt> {
        // Compiler provenance stamped into every module: the mllc crate version
        // and the full git commit it was built from (see mllc/build.rs). Emitted
        // as top-level locals so they are present in every compiled file, and
        // surfaced through the export table below when the module has exports.
        let mut stmts = vec![
            Stmt::Raw("-- Generated by the mata-ll compiler (https://matall.org/)".into()),
            Stmt::Local(
                vec!["__MLLC_VERSION".into()],
                Some(Expr::lit(lua_quoted_string(env!("CARGO_PKG_VERSION").as_bytes()))),
            ),
            Stmt::Local(
                vec!["__MLLC_COMMIT".into()],
                Some(Expr::lit(lua_quoted_string(env!("MLLC_GIT_COMMIT").as_bytes()))),
            ),
            Stmt::Raw(String::new()),
        ];

        // All Prelude runtime names are plain local functions — never thunks.
        // Seed concrete_vars so references skip __force throughout user code.
        // `undefined` must NOT be seeded: the runtime binds it to a THUNK
        // (`local undefined = __thunk(...)`), and concreteness here feeds
        // is_cheap_to_force / pure_value_bare_is_safe — seeding it claimed
        // forcing `undefined` is a harmless no-op, so `pure undefined`
        // escaped BARE and the consumer's `__mll_run` forced it, raising
        // where GHC binds the bottom unforced (`r <- g 0` with
        // `g n = ... pure undefined ...` must not raise until r is
        // demanded; runghc-confirmed, pinned as case_pure_bottom /
        // if_pure_bottom).
        for name in RUNTIME_VALUE_SEEDS {
            self.concrete_vars.insert(name.to_string());
            self.top_level_names.insert(name.to_string());
        }
        // The ST array / IORef action closures (crate::intrinsics).
        for i in crate::intrinsics::ST_INTRINSICS {
            self.concrete_vars.insert(i.closure.to_string());
            self.top_level_names.insert(i.closure.to_string());
        }

        // Also register builtin names that go through sanitize_name mapping
        // (ByteString, MutArray, HashMap ops, etc.) so has_unknown_call
        // recognizes them as known top-level functions.
        for name in builtin_source_seeds() {
            self.top_level_names.insert(sanitize_name(name));
        }

        // Register EVERY data definition — including the ones constructor-DCE
        // dropped from emission. A dropped type's values can still flow
        // through live code (an FFI result read only via accessors, a raw
        // `try`-built Either), so its metadata (tags, LuaDict string tags and
        // field keys, FFI-decoder field types) must stay available; only its
        // constructor functions are omitted (no `__mll_fn` slots, no
        // emission — see the two `module.data_defs`-only loops below).
        for def in module.data_defs.iter().chain(module.dropped_data_defs.iter()) {
            self.register_data_type(def);
        }
        // Every newtype constructor, emitted or not (dce.rs drops the
        // function of one no kept code names; the name is a newtype
        // constructor all the same).
        self.newtypes = module.newtypes.iter().chain(module.dropped_newtypes.iter()).cloned().collect();
        self.newtype_types = module.newtype_types.clone();
        self.boundary = module.boundary.clone();

        // Record field accessors: inline as direct table indexing instead of
        // emitting local functions (saves Lua local variable slots)
        for (name, idx) in &module.record_accessors {
            self.record_accessors.insert(sanitize_name(name), *idx);
        }

        // Forward-declare ALL module-level names in a single table to avoid
        // Lua's 200-local-variable limit. Constructors, newtypes, instance
        // methods, and user functions all get __mll_fn[N] slots.
        let mut all_fn_names: Vec<String> = Vec::new();

        // One slot per name. `sanitize_name` is injective, so two entries
        // of the slot table meet only when two definitions carry the same
        // mata-ll name, and import resolution and the type checker give
        // every constructor, accessor, function and generated definition
        // a name of its own. A pair that still meets here would let the
        // later definition silently serve both names; that is a compiler
        // bug, reported as one instead of emitted.
        {
            let mut by_lua_name: std::collections::HashMap<String, &str> =
                std::collections::HashMap::new();
            let sources = module
                .data_defs
                .iter()
                .flat_map(|d| d.constructors.iter().map(|c| c.name.as_str()))
                .chain(module.functions.iter().map(|f| f.name.as_str()))
                .chain(module.instance_fns.iter().map(|f| f.name.as_str()))
                .chain(module.newtypes.iter().map(|n| n.as_str()))
                .chain(module.record_accessors.iter().map(|(n, _)| n.as_str()));
            for src in sources {
                let n = sanitize_name(src);
                if let Some(prev) = by_lua_name.insert(n, src)
                    && prev != src
                    && self.internal_error.is_none()
                {
                    self.internal_error = Some(format!(
                        "internal compiler error: the definitions '{}' and '{}' were \
                         given one Lua name; the name mapping must keep distinct \
                         names apart",
                        prev, src,
                    ));
                }
            }
        }

        // Data constructors
        for def in &module.data_defs {
            for con in &def.constructors {
                let n = sanitize_name(&con.name);
                if !self.concrete_vars.contains(&n) {
                    all_fn_names.push(n);
                }
            }
        }
        // Newtype constructors
        for name in &module.newtypes {
            let n = sanitize_name(name);
            if !self.concrete_vars.contains(&n) {
                all_fn_names.push(n);
            }
        }
        // The string-to-index tables of the LuaDict string enums whose
        // constructor index a body reads (see `luadict_tag_index_types`):
        // module-level values like the constructors, in a slot like them.
        self.luadict_tag_index_types = Self::con_tag_types(module)
            .into_iter()
            .filter(|t| self.is_luadict_string_enum(t))
            .collect();
        let mut tag_index_types: Vec<&String> = self.luadict_tag_index_types.iter().collect();
        tag_index_types.sort();
        for t in tag_index_types {
            all_fn_names.push(Self::luadict_tag_index_name(t));
        }
        // Instance functions
        for f in &module.instance_fns {
            let n = sanitize_name(&f.name);
            if !n.starts_with("__mll_") && !self.concrete_vars.contains(&n) {
                all_fn_names.push(n);
            }
        }
        // User functions
        for f in &module.functions {
            let n = sanitize_name(&f.name);
            if !n.starts_with("__mll_") {
                all_fn_names.push(n);
            }
        }
        // Record field accessors also get a real first-class function (in
        // addition to the inline fast-path), so they work as values
        // (`map field xs`) and when over-applied (`fnField r x`).
        for (name, _idx) in &module.record_accessors {
            let n = sanitize_name(name);
            if !self.fn_table.contains_key(&n) && !all_fn_names.contains(&n) {
                all_fn_names.push(n);
            }
        }

        // Which action definitions defer their evaluation into their
        // performance — before the slots are seeded: a slot's concreteness
        // (slot_always_whnf) and every later classification read it.
        self.classify_deferring_actions(module);

        // Performer slots (see splits_performer), numbered past the name
        // slots: one per name, shared by duplicate definitions.
        let mut performer_names: Vec<String> = Vec::new();
        for f in module.functions.iter().chain(module.instance_fns.iter()) {
            if Self::splits_performer(f) && !performer_names.contains(&f.name) {
                performer_names.push(f.name.clone());
            }
        }
        if !all_fn_names.is_empty() || !performer_names.is_empty() {
            // A slot that will be assigned a THUNKED value binding must not
            // be seeded concrete: a reference emitted before the binding
            // (forward reference, or any earlier-emitted body) consults
            // concrete_vars to decide its `__force`, and a missed force
            // hands strict positions a raw thunk — a False Bool CAF defined
            // after its user read as a truthy table in an `if`. The
            // prediction mirrors function_stmts' own concreteness outcome
            // (debug_asserted there); constructors, newtypes and record
            // accessors are always function values.
            let thunked_slots: std::collections::HashSet<String> = module
                .functions
                .iter()
                .chain(module.instance_fns.iter())
                .filter(|f| !self.slot_always_whnf(f))
                .map(|f| sanitize_name(&f.name))
                .collect();
            stmts.push(Stmt::Local(vec!["__mll_fn".into()], Some(Expr::Table(vec![]))));
            for (i, name) in all_fn_names.iter().enumerate() {
                let slot = i + 1; // 1-based Lua indexing
                self.fn_table.insert(name.clone(), slot);
                if !thunked_slots.contains(name) {
                    self.concrete_vars.insert(name.clone());
                }
                self.top_level_names.insert(name.clone());
            }
            for (i, name) in performer_names.into_iter().enumerate() {
                self.performer_slots.insert(name, all_fn_names.len() + i + 1);
            }
        }

        // Fixed value arities, whole-module and BEFORE any body is emitted:
        // a call site consults them for callees defined later in the file.
        // See `fixed_arity` / `known_callee_arity` — this is what keeps a
        // use at an arity-widening instantiation (`const inc "x" 3`) from
        // passing the emitted Lua function more arguments than it declares.
        // A name defined twice with DIFFERENT arities is dropped: all such
        // definitions write one slot, and a call cannot know which one it
        // reaches, so it keeps the type-derived flat call. Dictionary-taking
        // definitions are dropped for the same reason — their value spine is
        // built by the DictCall lowering, which saturates it itself.
        {
            let mut conflicts: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            for f in module.functions.iter().chain(module.instance_fns.iter()) {
                self.module_fn_names.insert(f.name.clone());
                if let Some(origin) = &f.spec_origin {
                    self.spec_origins.insert(f.name.clone(), origin.clone());
                }
                if !f.dict_params.is_empty() {
                    conflicts.insert(f.name.clone());
                    continue;
                }
                let arity = Self::emitted_value_arity(f);
                match self.fixed_arity.entry(f.name.clone()) {
                    std::collections::hash_map::Entry::Vacant(v) => {
                        v.insert(arity);
                    }
                    std::collections::hash_map::Entry::Occupied(o) => {
                        if *o.get() != arity {
                            conflicts.insert(f.name.clone());
                        }
                    }
                }
            }
            for name in &conflicts {
                self.fixed_arity.remove(name);
            }
        }

        // Direct-perform classification, whole-module and BEFORE any body is
        // emitted: a tail terminal that saturates a call to any of these
        // functions returns bare (see action_run_ast), and the callee may be
        // defined later in the file (mutual recursion). The predicate
        // mirrors function_stmts' arms, which debug_assert agreement at
        // emission — the same discipline as the concreteness prediction
        // above. A name may be defined MORE THAN ONCE in the merged module
        // (a definition reached along two import paths, or a user
        // redefinition of an imported name — the documented user-wins case);
        // all such definitions write the same slot and the last-emitted one
        // is the one calls reach. When the duplicates classify identically
        // the prediction is unambiguous and stays; when they disagree the
        // name is excluded (every call keeps its runner, which is always
        // sound) and exempted from the emission-time agreement assert.
        {
            let mut classified: std::collections::HashMap<&str, Option<usize>> =
                std::collections::HashMap::new();
            for f in module.functions.iter().chain(module.instance_fns.iter()) {
                let arity = self.direct_perform_arity(f);
                match classified.entry(f.name.as_str()) {
                    std::collections::hash_map::Entry::Vacant(v) => {
                        v.insert(arity);
                    }
                    std::collections::hash_map::Entry::Occupied(o) => {
                        if *o.get() != arity {
                            self.direct_perform_conflicts.insert(f.name.clone());
                        }
                    }
                }
            }
            for (name, arity) in classified {
                if let Some(arity) = arity
                    && !self.direct_perform_conflicts.contains(name)
                {
                    self.direct_perform_fns.insert(name.to_string(), arity);
                }
            }
        }

        // Emit constructors (now using fn_table slots)
        for def in &module.data_defs {
            stmts.extend(self.data_constructor_stmts(def));
        }

        // Emit newtype constructors as FIRST-CLASS values (`map N xs`,
        // `N . f`): the identity — but a forcing one. A saturated `N e` is
        // erased to `e` before codegen (newtype_erase.rs), so this function
        // is only ever CALLED by generic code (`map`'s `f x`, a callback),
        // which relies on the runtime's WHNF-return invariant: every call
        // returns a value, never a raw thunk. `return _v` handed a lazy
        // argument straight back — a thunk in a cons head, a thunk where a
        // number was due. Forcing here is exactly GHC's semantics (demanding
        // `N x` to WHNF demands `x`), and the call itself only runs when the
        // context demands the result.
        for name in &module.newtypes {
            if let Some(&slot) = self.fn_table.get(&sanitize_name(name)) {
                stmts.push(Stmt::Assign(
                    format!("__mll_fn[{}]", slot),
                    Expr::Func(
                        vec!["_v".into()],
                        FuncBody::Inline(vec![Stmt::Return(Expr::force(Expr::name("_v")))]),
                    ),
                ));
            } else {
                stmts.push(Stmt::Raw(format!(
                    "local function {}(_v) return __force(_v) end",
                    sanitize_name(name)
                )));
            }
        }

        // Emit record field accessors as real functions (the inline fast-path
        // at the application site handles the common `field r` case; this makes
        // the accessor first-class for higher-order and over-applied uses).
        // Extra args are forwarded so an over-applied function-typed field
        // (`fnField r x`) applies the projected function to them.
        for (name, idx) in &module.record_accessors {
            let n = sanitize_name(name);
            let index = match self.luadict_field_key.get(&n) {
                Some(key) => lua_field_index(key),
                None => format!("[{}]", idx),
            };
            if let Some(&slot) = self.fn_table.get(&n) {
                stmts.push(Stmt::Raw(format!(
                    "__mll_fn[{}] = function(_v, ...) local _f = __force(__force(_v){}); if select(\"#\", ...) == 0 then return _f else return _f(...) end end",
                    slot, index)));
            }
        }
        if !module.newtypes.is_empty() {
            stmts.push(Stmt::Raw(String::new()));
        }

        // Identify small pure functions eligible for inlining. Must run before
        // analyze_call_sites: cheapness of a call argument depends on whether
        // the callee is inlinable (a saturated call to an inlinable function is
        // cheap to evaluate eagerly).
        self.find_inline_candidates(module);

        // Whole-program call-site analysis: determine which function params
        // are always passed cheap (non-thunk) arguments at every call site,
        // and each parameter's calling convention. Must run before ANY
        // function emission — instance methods included: emitted ahead of
        // the analysis they had no rows, so they never saw always-cheap and,
        // once the convention rows arrived, defaulted to lazy per-use
        // forcing instead of their entry force.
        self.analyze_call_sites(module);

        // Emit instance method functions
        if !module.instance_fns.is_empty() {
            stmts.push(Stmt::Raw("-- Typeclass instances".into()));
        }
        for func in &module.instance_fns {
            stmts.extend(self.function_stmts(func));
        }

        // Emit functions (main last, so specializations are defined before use)
        let mut main_fn = None;
        for func in &module.functions {
            if func.name == "main" {
                main_fn = Some(func);
            } else {
                stmts.extend(self.function_stmts(func));
            }
        }
        if let Some(func) = main_fn {
            stmts.extend(self.function_stmts(func));
        }

        if module.has_main {
            stmts.push(Stmt::Raw(String::new()));
            // Entry point: run main() only when this file is the program being
            // executed, not when a Lua host `require`s it for its exports.
            //
            // A standalone interpreter (`lua prog.lua a b c`) passes the command
            // -line arguments as the chunk's varargs AND in the global `arg`
            // table, so the first vararg equals arg[1]. With no arguments the
            // first vararg is nil. `require "prog"` instead calls the chunk with
            // the MODULE NAME as its first vararg, which won't match arg[1]. So
            // testing only `... == nil` (as we used to) misfired the moment the
            // program was run standalone WITH arguments: the CLI arg looked like
            // a require modname and main was wrongly skipped.
            stmts.push(Stmt::Raw(ENTRY_POINT_COMMENT.into()));
            stmts.push(Stmt::Local(vec!["__mll_arg1".into()], Some(Expr::name("..."))));
            let run_ref = self.lua_ref(&sanitize_name("main"));
            // `main`'s slot holds its action closure when the body has
            // nothing to evaluate before its first effect — spelled as the
            // call, on whose result the runner is the identity — and a
            // suspension of its action value otherwise (`main = if debug
            // then a else b`), which the runner forces and performs.
            let run = if self.direct_perform_fns.contains_key("main") {
                format!("{}()", run_ref)
            } else {
                run_ref
            };
            stmts.push(Stmt::Raw(format!(
                "if __mll_arg1 == nil or (arg ~= nil and __mll_arg1 == arg[1]) then __mll_run({}) end",
                run
            )));
        }

        // Generate module return table for exports
        // Wrap each export so return values are deep-forced for Lua consumption
        if !module.exports.is_empty() || self.embed_var_export {
            // Collect export function types for type-directed FFI conversion
            let export_types: std::collections::HashMap<String, Ty> = module.functions.iter()
                .filter(|f| module.exports.contains(&f.name))
                .map(|f| (f.name.clone(), f.ty.clone()))
                .collect();

            stmts.push(Stmt::Raw(String::new()));
            stmts.push(Stmt::Raw("-- Exports".into()));
            let mut entries: Vec<(String, Expr)> = Vec::new();
            // Compiler provenance, exposed as module properties.
            entries.push(("__MLLC_VERSION".into(), Expr::name("__MLLC_VERSION")));
            entries.push(("__MLLC_COMMIT".into(), Expr::name("__MLLC_COMMIT")));
            if self.embed_var_export {
                // The embedded original source (a plain Lua string bound at
                // the very top of the file — see embed.rs).
                entries.push((embed::SOURCE_VAR.into(), Expr::name(embed::SOURCE_VAR)));
            }
            for name in &module.exports {
                let sname = sanitize_name(name);
                // The key the Lua host knows the export by: the name the
                // declaration has in its own module, not its canonical one.
                let host = module.source_names.get(name).unwrap_or(name);
                // The export's boundary: the form of every argument and
                // of the result, from the function's type — the question
                // the typechecker asked of the same type when it accepted
                // the declaration (`validate_export_types`).
                let Some(ty) = export_types.get(name).cloned() else {
                    if self.internal_error.is_none() {
                        self.internal_error = Some(format!(
                            "internal compiler error: the export '{}' has no function to take its type from",
                            name
                        ));
                    }
                    continue;
                };
                let (arg_tys, payload, is_action) = {
                    let (a, p, act) = crate::boundary::export_positions(&ty);
                    (a.into_iter().cloned().collect::<Vec<Ty>>(), p.clone(), act)
                };
                let n_args = arg_tys.len();
                let res_form = self.closed_form(host, &payload, crate::boundary::Dir::Out);
                // The result crosses mata-ll→Lua by its form's marshal
                // descriptor — the one an import argument of the type gets,
                // so e.g. an empty list is a fresh {} and a `Nothing` nil
                // wherever they stand. A form without a descriptor (a
                // scalar, a (), an opaque host value) is the value itself,
                // forced: the host must never see a thunk, and an opaque
                // value handed back is the host's own object, not a copy.
                let res_return = |slf: &Self| match slf.marshal_desc(&res_form) {
                    Some(desc) => Stmt::Return(Expr::call_named(
                        "__mll_arg_marshal",
                        vec![Expr::name("__result"), Expr::raw(desc)],
                    )),
                    None => Stmt::Return(Expr::force(Expr::name("__result"))),
                };

                // The export's TYPE decides its emitted form:
                //   * arrow type            → a calling wrapper (below).
                //   * IO / LuaIO action     → a calling wrapper that PERFORMS
                //                             the action when the host calls it.
                //   * anything else (a pure value: scalar, tuple, record/
                //     LuaDict, Maybe, finite list, …) → the FORCED VALUE
                //     marshalled directly, with NO call — `exports.foo = 123`,
                //     a record as a keyed table, a tuple as a positional table.
                //
                // A value must not be routed through the calling wrapper: the
                // wrapper emits `__force(fn_ref)(args)`, and for a value
                // `__force(fn_ref)` is the value itself (e.g. the number 123),
                // so calling it raises "attempt to call a number/table value".
                // A value reuses the EXACT result-marshalling contract a
                // function's *return value* uses, so a value export supports
                // precisely the types a function result does. As with a
                // function result, a lazy/infinite structure cannot cross the
                // strict Lua boundary — that is the inherent one-way boundary
                // property, not a case to detect or reject.
                if n_args == 0 && !is_action {
                    let fn_ref = self.lua_ref(&sname);
                    let body = vec![
                        Stmt::Local(vec!["__result".into()], Some(Expr::force(Expr::name(fn_ref)))),
                        res_return(self),
                    ];
                    entries.push((
                        sanitize_name(host),
                        Expr::call(
                            Expr::paren(Expr::Func(vec![], FuncBody::Block(Block(body)))),
                            vec![],
                        ),
                    ));
                    continue;
                }

                let params: Vec<String> = (0..n_args).map(|i| format!("a{}", i + 1)).collect();
                let mut body = Vec::new();

                // Every host-supplied argument crosses the Lua→mata-ll
                // boundary here and is decoded by the descriptor of its
                // form — the one an FFI result of the type gets: a `Maybe`
                // gets its tagged wrapper, a list becomes a cons list at
                // every depth, structure nested inside tuples/records/maps
                // is decoded in place, and shape mismatches fail with a
                // localized error instead of corrupting silently.
                for (i, aty) in arg_tys.iter().enumerate() {
                    let arg = params[i].clone();
                    let env = self.boundary.clone();
                    let form = match crate::boundary::Cx::closed(&env).export_arg(aty) {
                        Ok(f) => f,
                        Err(_) => crate::boundary::ArgForm::Value(self.boundary_ice(host, aty)),
                    };
                    match form {
                        crate::boundary::ArgForm::Callback(cb) => {
                            // A host callback: mata-ll code will call it, so
                            // its arguments cross mata-ll→Lua (marshalled by
                            // their forms) and its result crosses Lua→mata-ll,
                            // received by the decision every host call's
                            // result is (`ffi_result`), counted by the
                            // callback's declared result type.
                            let out_descs: Vec<String> = cb.args.iter()
                                .map(|f| self.marshal_desc(f).unwrap_or_else(|| "false".into()))
                                .collect();
                            let root = format!(
                                "in the result of a callback passed to the exported function '{}'",
                                host
                            );
                            let [ret_n, ret_desc, root] = self
                                .ffi_result(&cb.ret, cb.ret_tuple, root)
                                .runtime_args();
                            body.push(Stmt::Raw(format!(
                                "if type({arg}) == \"function\" then {arg} = __mll_wrap_callback_in({arg}, {}, {{{}}}, {}, {}, {}) end",
                                cb.args.len(), out_descs.join(", "), ret_n, ret_desc, root)));
                        }
                        crate::boundary::ArgForm::Value(form) | crate::boundary::ArgForm::Optional(form) => {
                            if let Some((desc, _)) = self.decode_desc(&form, None) {
                                let root = format!(
                                    "in argument {} of the exported function '{}'",
                                    i + 1, host
                                );
                                body.push(Stmt::Assign(
                                    arg.clone(),
                                    Expr::call_named(
                                        "__mll_ffi_decode",
                                        vec![
                                            Expr::raw(desc),
                                            Expr::name(arg),
                                            Expr::raw(format!("{:?}", root)),
                                            Expr::raw("\"argument\""),
                                        ],
                                    ),
                                ));
                            }
                        }
                    }
                }

                let fn_ref = self.lua_ref(&sname);
                let call_args: Vec<Expr> = params.iter().map(|p| Expr::name(p.clone())).collect();
                // The export's function is called with exactly its declared
                // arguments — none for an action export without parameters,
                // whose wrapper takes and ignores whatever the host passes.
                body.push(Stmt::Local(
                    vec!["__result".into()],
                    Some(Expr::call(Expr::force(Expr::name(fn_ref)), call_args)),
                ));
                // An action-typed export's call yields an ACTION VALUE — an
                // action closure, a pure box, or a thunk computing either — so
                // the wrapper performs it with the consuming runner, which
                // dispatches over every one of those forms and strips the one
                // pending box (a body ending in `pure e` hands back its result
                // boxed, and the marshalling below must see the value). The
                // type decides, not the value's Lua type: a pure result is
                // never run.
                if is_action {
                    body.push(Stmt::Assign(
                        "__result".into(),
                        Expr::call_named("__mll_run", vec![Expr::name("__result")]),
                    ));
                }
                body.push(res_return(self));
                let wrapper_params: Vec<String> =
                    if n_args > 0 { params.clone() } else { vec!["...".into()] };
                entries.push((
                    sanitize_name(host),
                    Expr::Func(wrapper_params, FuncBody::Block(Block(body))),
                ));
            }
            stmts.push(Stmt::ReturnTable(entries));
        }
        stmts
    }

    pub(super) fn data_constructor_stmts(&mut self, def: &TDataDef) -> Vec<Stmt> {
        let is_enum = def.constructors.iter().all(|c| matches!(&c.fields, TConFields::Positional(f) if f.is_empty()));
        let single = def.constructors.len() == 1;
        let mut stmts = Vec::new();

        for (i, con) in def.constructors.iter().enumerate() {
            let tag = i + 1;
            let field_count = match &con.fields {
                TConFields::Positional(f) => f.len(),
                TConFields::Named(f) => f.len(),
            };

            let sname = sanitize_name(&con.name);

            if field_count == 0 {
                if let Some(str_tag) = self.luadict_enum_tag.get(&con.name) {
                    // LuaDict enum: the constructor *is* its Lua string tag.
                    let tag_lit = Expr::lit(lua_quoted_string(str_tag.as_bytes()));
                    stmts.push(self.var_decl_stmt(&sname, tag_lit));
                } else if is_enum {
                    stmts.push(self.var_decl_stmt(&sname, Expr::lit(tag.to_string())));
                } else {
                    stmts.push(self.var_decl_stmt(
                        &sname,
                        Expr::Table(vec![Item::Pos(Expr::lit(tag.to_string()))]),
                    ));
                }
            } else if field_count > super::frame::PARAM_BUDGET
                && !self.luadict_con_fields.contains_key(&con.name)
            {
                // A positional layout stores the arguments in order, so a
                // constructor of more fields than a Lua function may name
                // as parameters (the frame budget, frame.rs) is the vararg
                // builder `function(...) return {tag, ...} end` — the
                // table constructor's trailing `...` places argument k at
                // slot k past the tag, nil arguments included, exactly
                // where `{_p0, …}` would have put them, and the host flushes
                // a long constructor fifty items at a time. The N-ary
                // calling convention is unchanged: a saturated call still
                // passes every field as an argument (packed through
                // `__unpack` by the frame budget when it is wider than a
                // frame holds), and a partial application's closure, built
                // with the remaining positions as its own parameters, is
                // routed by the same pass. The named (LuaDict) layout keys
                // its table by field name and has no positional spelling;
                // the frame budget routes its parameters through a table
                // like any other function's.
                let mut items = Vec::new();
                if !single {
                    items.push(Item::Pos(Expr::lit(tag.to_string())));
                }
                items.push(Item::Pos(Expr::name("...")));
                let ctor = Expr::Func(
                    vec!["...".to_string()],
                    FuncBody::Inline(vec![Stmt::Return(Expr::Table(items))]),
                );
                stmts.push(self.var_decl_stmt(&sname, ctor));
            } else {
                let params: Vec<String> = (0..field_count).map(|i| format!("_p{}", i)).collect();
                let table = if let Some(field_names) = self.luadict_con_fields.get(&con.name).cloned() {
                    // LuaDict: build a table keyed by field name for Lua interop,
                    // `function(_p0, _p1) return {width = _p0, height = _p1} end`.
                    Expr::Table(
                        field_names.iter().zip(params.iter())
                            .map(|(fname, p)| Item::KV(lua_field_assign(fname), Expr::name(p.clone())))
                            .collect(),
                    )
                } else if single {
                    Expr::Table(params.iter().map(|p| Item::Pos(Expr::name(p.clone()))).collect())
                } else {
                    let mut items = vec![Item::Pos(Expr::lit(tag.to_string()))];
                    items.extend(params.iter().map(|p| Item::Pos(Expr::name(p.clone()))));
                    Expr::Table(items)
                };
                let ctor = Expr::Func(params, FuncBody::Inline(vec![Stmt::Return(table)]));
                stmts.push(self.var_decl_stmt(&sname, ctor));
            }
        }
        if self.luadict_tag_index_types.contains(&def.name) {
            // The LuaDict string enum's declaration index, keyed by its
            // runtime string: `{ ["tagA"] = 1, ["tagB"] = 2 }`. The only
            // place that order is recoverable from the string at runtime
            // (`con_tag_ast`); the integer enum and the tagged sum carry
            // theirs in the value. The string is the one construction and
            // pattern matching agreed on (`luadict_enum_tag`, filled for
            // every constructor of the type by `register_data_type`).
            let items = def.constructors.iter().enumerate().map(|(i, con)| {
                let tag = self.luadict_enum_tag.get(&con.name).unwrap_or_else(|| panic!(
                    "internal compiler error: LuaDict string enum '{}' has no registered tag for '{}'",
                    def.name, con.name,
                ));
                Item::KV(
                    format!("[{}] = ", lua_quoted_string(tag.as_bytes())),
                    Expr::lit((i + 1).to_string()),
                )
            }).collect();
            stmts.push(self.var_decl_stmt(
                &Self::luadict_tag_index_name(&def.name),
                Expr::Table(items),
            ));
        }
        stmts.push(Stmt::Raw(String::new()));
        stmts
    }

    /// The Lua name of a LuaDict string enum's string-to-index table.
    fn luadict_tag_index_name(type_name: &str) -> String {
        format!("__mll_tagidx_{}", sanitize_name(type_name))
    }

    /// Is `type_name` laid out as a LuaDict string enum — every constructor
    /// a Lua string (`register_data_type`)?
    fn is_luadict_string_enum(&self, type_name: &str) -> bool {
        self.constructors.iter()
            .any(|(cn, tn, ..)| tn == type_name && self.luadict_enum_tag.contains_key(cn))
    }

    /// Every type whose constructor index some body of the module reads
    /// (`SpecKind::ConTag`), over every expression of every function and
    /// instance method: clause bodies, guards and where-bindings.
    fn con_tag_types(module: &TModule) -> std::collections::HashSet<String> {
        fn walk(e: &TExpr, out: &mut std::collections::HashSet<String>) {
            if let TExprKind::SpecCall { specialized: SpecKind::ConTag { type_name }, .. } = &e.kind {
                out.insert(type_name.clone());
            }
            e.for_each_child(&mut |c| walk(c, out));
        }
        let mut out = std::collections::HashSet::new();
        for f in module.functions.iter().chain(module.instance_fns.iter()) {
            for c in &f.clauses {
                for g in &c.guards {
                    walk(&g.condition, &mut out);
                    walk(&g.body, &mut out);
                }
                if let Some(b) = &c.body {
                    walk(b, &mut out);
                }
                for wb in &c.where_binds {
                    walk(&wb.body, &mut out);
                }
            }
        }
        out
    }

    /// `SpecKind::ConTag`: the declaration index (1-based) of `value`'s
    /// constructor, read from the representation `data_constructor_stmts`
    /// gives the type — the mirror of its three arms, in the same order of
    /// decision. A LuaDict string enum's value IS its string tag, mapped
    /// back through the type's index table; an integer enum's value IS its
    /// index; a tagged sum keeps the index in slot 1 of the value table.
    /// The value is forced to WHNF first (a thunk has no tag). A
    /// single-constructor type never reaches here: its values carry no tag
    /// (the derives build no `ConTag` for one), so asking is a compiler
    /// bug, reported as one.
    pub(super) fn con_tag_ast(&mut self, type_name: &str, value: &TExpr) -> Expr {
        let Some((_, _, _, total, is_enum)) = self.constructors.iter()
            .find(|(_, tn, ..)| tn == type_name)
            .cloned()
        else {
            self.internal_error.get_or_insert_with(|| format!(
                "internal compiler error: the constructor index of '{}' was asked for, \
                 but codegen registered no constructor of that type",
                type_name,
            ));
            return Expr::lit("nil");
        };
        if total < 2 {
            self.internal_error.get_or_insert_with(|| format!(
                "internal compiler error: the constructor index of '{}' was asked for, \
                 but a type with one constructor keeps no tag in its values",
                type_name,
            ));
            return Expr::lit("nil");
        }
        let forced = self.forced_prefix_ast(value);
        if self.is_luadict_string_enum(type_name) {
            let table = self.lua_ref(&Self::luadict_tag_index_name(type_name));
            let mut key = String::new();
            forced.render(0, &mut key);
            Expr::index(Expr::name(table), format!("[{}]", key))
        } else if is_enum {
            forced
        } else {
            Expr::index(forced, "[1]")
        }
    }
}

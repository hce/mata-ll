//! The runnable-case registries: the mll_test!/mll_lib_test!/ghc_test!
//! case lists that compile-and-run every .mll under tests/cases/ and
//! tests/ghc/.

use super::*;

macro_rules! mll_test {
    ($name:ident, $file:expr) => {
        #[test]
        fn $name() {
            run_mll_file(Path::new(concat!("tests/cases/", $file)), &[]);
        }
    };
}

macro_rules! mll_lib_test {
    ($name:ident, $file:expr) => {
        #[test]
        fn $name() {
            run_mll_file(
                Path::new(concat!("tests/cases/", $file)),
                &[Path::new("../lib")],
            );
        }
    };
}

mll_test!(basics, "basics.mll");
mll_test!(lists, "lists.mll");
mll_test!(local_spill_scopes, "local_spill_scopes.mll");
mll_test!(data_types, "data_types.mll");
mll_test!(records, "records.mll");
mll_test!(luadict, "luadict.mll");
mll_test!(newtypes, "newtypes.mll");
mll_test!(newtype_forms, "newtype_forms.mll");
mll_test!(typeclasses, "typeclasses.mll");
mll_test!(superclass, "superclass.mll");
mll_test!(superclass_context, "superclass_context.mll");
mll_test!(where_clauses, "where_clauses.mll");
mll_test!(where_io_types, "where_io_types.mll");
mll_test!(bind_first_class, "bind_first_class.mll");
mll_test!(show_ghc_parity, "show_ghc_parity.mll");
mll_test!(prefix_minus, "prefix_minus.mll");
mll_test!(default_methods, "default_methods.mll");
mll_test!(default_methods_ops, "default_methods_ops.mll");
mll_test!(do_in_nested_positions, "do_in_nested_positions.mll");
mll_test!(empty_layout_blocks, "empty_layout_blocks.mll");
mll_test!(do_let_tuple_group, "do_let_tuple_group.mll");
mll_test!(qualified_import_instances, "qualified_import_instances.mll");
mll_test!(operator_line_start, "operator_line_start.mll");
mll_test!(block_closers, "block_closers.mll");
mll_test!(gadt_syntax_derives, "gadt_syntax_derives.mll");
mll_test!(local_shadows_poly_global, "local_shadows_poly_global.mll");
mll_test!(negate_min_int_fold, "negate_min_int_fold.mll");
mll_test!(where_clause_order_laziness, "where_clause_order_laziness.mll");
mll_test!(inline_compose_non_strict, "inline_compose_non_strict.mll");
mll_test!(st_modify_repeated_action, "st_modify_repeated_action.mll");
mll_test!(bytestring_fold_nil_result, "bytestring_fold_nil_result.mll");
mll_test!(bytestring_fold_function_accumulator, "bytestring_fold_function_accumulator.mll");
mll_test!(num_polymorphic, "num_polymorphic.mll");
mll_test!(num_user_instance, "num_user_instance.mll");
mll_test!(integral_semantics, "integral_semantics.mll");
mll_test!(datakinds, "datakinds.mll");
mll_test!(kinds_hkt, "kinds_hkt.mll");
mll_test!(type_level_nats, "type_level_nats.mll");
mll_test!(vec_nat, "vec_nat.mll");
mll_test!(type_family_arithmetic, "type_family_arithmetic.mll");
mll_test!(type_family_clause_priority, "type_family_clause_priority.mll");
mll_test!(promoted_nat_kind, "promoted_nat_kind.mll");
mll_test!(operator_sections, "operator_sections.mll");
mll_test!(section_composition, "section_composition.mll");
mll_test!(guards, "guards.mll");
mll_test!(guarded_caf, "guarded_caf.mll");
mll_test!(guard_strict_entry, "guard_strict_entry.mll");
mll_test!(lambdas, "lambdas.mll");
mll_test!(maybe, "maybe.mll");
mll_test!(monomorphization, "monomorphization.mll");
mll_test!(strings, "strings.mll");
mll_test!(operators, "operators.mll");
mll_test!(let_exprs, "let_exprs.mll");
mll_test!(ffi, "ffi.mll");
mll_test!(ffi_maybe_args, "ffi_maybe_args.mll");
mll_test!(ffi_multi_return, "ffi_multi_return.mll");
mll_test!(luacatch, "luacatch.mll");
mll_test!(lua_iterator_method, "lua_iterator_method.mll");
mll_test!(tuple_ctor, "tuple_ctor.mll");
mll_test!(lua_keywords, "lua_keywords.mll");
mll_test!(prelude_ghc_extras, "prelude_ghc_extras.mll");
mll_test!(applicative_sequencing_map_value_types, "applicative_sequencing_map_value_types.mll");
mll_test!(monadfail_list_maybe, "monadfail_list_maybe.mll");
mll_test!(monadfail_user_instance, "monadfail_user_instance.mll");
mll_test!(monadfail_irrefutable_binds, "monadfail_irrefutable_binds.mll");
mll_test!(monadfail_io_try, "monadfail_io_try.mll");
mll_test!(qualified_prelude_reexports, "qualified_prelude_reexports.mll");
mll_test!(mapm, "mapm.mll");
mll_test!(mapm_underscore, "mapm_underscore.mll");
mll_test!(mapm_return_position, "mapm_return_position.mll");
mll_test!(result_only_monad, "result_only_monad.mll");
mll_test!(show_required, "show_required.mll");
mll_test!(either_ordering, "either_ordering.mll");
mll_test!(show_either, "show_either.mll");
mll_test!(case_guards, "case_guards.mll");
mll_test!(infix_def, "infix_def.mll");
mll_test!(seq_tco, "seq_tco.mll");
mll_test!(tco_case_let, "tco_case_let.mll");
mll_test!(tailloop_deep, "tailloop_deep.mll");
mll_test!(tailloop_capture, "tailloop_capture.mll");
mll_test!(tailloop_swap, "tailloop_swap.mll");
mll_test!(ioloop_deep, "ioloop_deep.mll");
mll_test!(ioloop_capture, "ioloop_capture.mll");
mll_test!(ioloop_mixed, "ioloop_mixed.mll");
mll_test!(ioloop_box, "ioloop_box.mll");
mll_test!(ioloop_seq_parity, "ioloop_seq_parity.mll");
mll_test!(ioloop_rerun, "ioloop_rerun.mll");
mll_test!(performloop_deep, "performloop_deep.mll");
mll_test!(performloop_dispatch, "performloop_dispatch.mll");
mll_test!(performloop_pure_bottom, "performloop_pure_bottom.mll");
mll_test!(case_pure_bottom, "case_pure_bottom.mll");
// Integer/ByteString joined ty_never_lua_function: a cheap pure payload of
// those types escapes bare (no __mll_pure box) — must be indistinguishable
mll_test!(pure_scalar_bare_escape, "pure_scalar_bare_escape.mll");
mll_test!(if_pure_bottom, "if_pure_bottom.mll");
mll_test!(first_class_pure_bottom, "first_class_pure_bottom.mll");
mll_test!(perform_bare_tco_deep, "perform_bare_tco_deep.mll");

/// Compile a tests/cases/ program with every loop pass disabled — via
/// `CompileOptions::disable_opt_passes`, which is per-compile and cannot
/// race concurrently compiling tests the way mutating `MLL_OPT_DISABLE`
/// would — and run it, so raw tail-call elimination alone must carry it.
fn run_with_loop_passes_disabled(file: &str) {
    with_compiler_stack(|| {
        let path = Path::new("tests/cases").join(file);
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
        let opts = mllc::CompileOptions {
            disable_opt_passes: Some("tailloop,ioloop".into()),
            ..Default::default()
        };
        let lua_code =
            mllc::compile_with_options(&source, Path::new("tests/cases"), &[], &opts)
                .unwrap_or_else(|e| panic!("{} compiles: {}", file, e))
                .lua_code;
        let lua = mlua::Lua::new();
        lua.load(&lua_code)
            .set_name(format!("{} (loop passes disabled)", file))
            .exec()
            .unwrap_or_else(|e| panic!("{} runs in constant stack: {}", file, e));
    });
}

/// Raw tail-call elimination alone must carry a deep direct-perform
/// self-recursion: the 2e6-deep bare-name-terminal case with every loop
/// pass disabled. This pins the bare `return self(...)` direct-perform
/// self-tail emission (action.rs) independently of the tailloop conversion
/// the normal build applies.
#[test]
fn perform_bare_tco_deep_unoptimized() {
    run_with_loop_passes_disabled("perform_bare_tco_deep.mll");
}
mll_test!(perform_bare_tco_mutual, "perform_bare_tco_mutual.mll");

/// The interprocedural twin of perform_bare_tco_deep_unoptimized: two
/// direct-perform functions tail-calling EACH OTHER, 2e6 deep, with every
/// loop pass disabled (no pass can loop mutual recursion anyway). This pins
/// the module-level direct-perform classification (direct_perform_fns): a
/// saturated tail call to a KNOWN direct-perform callee — not just self —
/// emits the bare `return callee(...)` Lua tail call.
#[test]
fn perform_bare_tco_mutual_unoptimized() {
    run_with_loop_passes_disabled("perform_bare_tco_mutual.mll");
}
mll_test!(seq_forms, "seq_forms.mll");
mll_test!(self_referential_caf, "self_referential_caf.mll");
mll_test!(lazy_take_zip, "lazy_take_zip.mll");
mll_test!(dict, "dict.mll");
mll_test!(dict_passing_first_class, "dict_passing_first_class.mll");
// Dictionary-passing at structural element types (F6a/F6d): `/=` routes
// through the dict's `==` (not Lua `~=`), and [a]/Maybe a/tuple dicts are
// composed from the element dictionary instead of a raw method name.
mll_test!(dict_structural_eq, "dict_structural_eq.mll");
// F6b: a class variable that occurs only in the RESULT binds from the node
// type at every arity (dictify_use + the dict-body App arm) — the `_`
// placeholder built dictionaries that resolved no method, and the body's
// saturated recursion handed the enclosing dict to a deeper level.
mll_test!(dict_result_position, "dict_result_position.mll");
// F6e probe (kept as a pin): partial application of a dict-passing
// function inside its own dictionary-form body saturates correctly.
mll_test!(dict_partial_self, "dict_partial_self.mll");
// F23: nullary class methods through parameterized-instance dictforms.
mll_test!(dict_nullary_method, "dict_nullary_method.mll");
mll_test!(dict_nullary_field_thunk, "dict_nullary_field_thunk.mll");
// W47 (N1/H4): a Number is an IEEE double on every host — integer-syntax
// literals at Number, the folder, read/fromIntegral, the FFI boundary, the
// JSON parser and Number map keys all deliver the float subtype.
mll_test!(number_double_invariant, "number_double_invariant.mll");
mll_test!(int_sign_of_zero, "int_sign_of_zero.mll");
mll_test!(int_sign_of_zero_boundary, "int_sign_of_zero_boundary.mll");
mll_test!(number_map_keys, "number_map_keys.mll");
mll_test!(number_host_boundary, "number_host_boundary.mll");
mll_test!(ffi_result_forms, "ffi_result_forms.mll");
mll_test!(ffi_nil_convention, "ffi_nil_convention.mll");
// W86 (review U10-U12, Q25, Q37, Q64, Q65, Q68, Q69): one boundary form per
// type — newtypes, recursive types, path:method names, holes, nil forms and
// the threaded state, import side on both hosts.
mll_test!(ffi_boundary_forms, "ffi_boundary_forms.mll");
// W87 (review Q41, Q125, Q15, Q63): an IO action is a value. Bind hands
// its continuation the action's result (the monad laws, with effectful,
// lazy and bottom operands); evaluating an action runs the computation
// that selects it and none of its effects — and forces no argument that
// only a statement of the action reads; a do-bind binder is in scope
// after its statement, not in its own right-hand side.
mll_test!(monad_bind_result, "monad_bind_result.mll");
mll_test!(action_evaluation, "action_evaluation.mll");
mll_test!(do_binder_scope, "do_binder_scope.mll");
mll_test!(action_run_strictness, "action_run_strictness.mll");
// G1: locals shadow dict-passing globals in the dictionary rewrite passes
// (clause/lambda/let/case/where binders); a function named `f` no longer
// collides with Prelude parameters of the same name.
mll_test!(dict_shadowed_callsites, "dict_shadowed_callsites.mll");
// G4: the SPEC_LIMIT-fallback corpus. Wide route — more distinct
// instantiations than the cap, so specializations are purged and reverted
// mid-compilation.
mll_test!(spec_limit_wide, "spec_limit_wide.mll");
mll_test!(spec_limit_arity_widening, "spec_limit_arity_widening.mll");
// T13: a ground type's dictionary is decided after the fixpoint (the static
// tables), a dictionary-passing method at a ground type resolves to a stub
// (the structural threads' element functions), and a two-variable instance
// context names its dictionaries as the body spells the variables.
mll_test!(spec_limit_dict_tables, "spec_limit_dict_tables.mll");
mll_test!(spec_limit_thread_elems, "spec_limit_thread_elems.mll");
mll_test!(dict_context_two_vars, "dict_context_two_vars.mll");
// G4: mutual class-constrained polymorphic recursion (the discovery walk
// drags the sibling into dictionary passing), a two-constraint fallback
// (Show + Eq dicts in declaration order), and an outside partial
// application of a dict-passing function at a concrete type.
mll_test!(dict_mutual_fallback, "dict_mutual_fallback.mll");
// G9: eta padding is consumed — multi-clause/guarded clause results are
// applied to the padding parameters, and local functions are padded to
// their full arrow count like top-level ones (Lua discards arguments
// beyond the parameter list, so a saturated flat call lost them).
mll_test!(eta_padding_consumed, "eta_padding_consumed.mll");
// G7: a first-class dict-passing reference in a DEAD generic original no
// longer rejects the program — the diagnosis defers to DCE reachability.
mll_test!(dict_dead_generic, "dict_dead_generic.mll");
// T4: two constraints of one class get two dictionary parameters (named
// by position), instead of one name that the second shadowed.
mll_test!(dict_two_constraints_one_class, "dict_two_constraints_one_class.mll");
// T12: the dictionary-form instance method is rewritten with the scoped
// walk, so a binder named like a class method stays the binder.
mll_test!(dictform_method_named_binders, "dictform_method_named_binders.mll");
// T1: every dictionary convention is built from the superclass closure of
// the declared context, so `==` under `Ord a` (and `show` under a class
// with a Show superclass, fmap/pure under Monad) reads a dictionary.
mll_test!(dict_superclass_closure, "dict_superclass_closure.mll");
// T14: an instance declaration's superclass requirement is decided by
// instance resolution under the instance's context, so `instance Eq a =>
// Container [a]` (a structural superclass instance), a context-carrying
// or derived witness and `Ord a` providing `Eq a` are accepted and run
// as GHC, specialized and through dictionaries alike.
mll_test!(superclass_structural, "superclass_structural.mll");
// T15: a class method's own context (`describeWith :: Show b => …`) is
// part of the method's type — emitted at a use, assumed by an instance or
// default body, discharged by a caller's context or a superclass, carried
// through an existential.
mll_test!(method_context, "method_context.mll");
// T15: the same context in the monomorphizer's worlds — the instance
// method past the specialization limit takes a dictionary (not a
// type-erased copy), the dictionary forms take the method's dictionaries
// after the context's, a concrete-head instance with monomorphic and CAF
// siblings has a dictionary form, a nullary method with its own context
// is a closure, a context instance at a ground type is composed.
mll_test!(method_context_dict, "method_context_dict.mll");
// Q26: a method's own context on the class variable (`eqm :: Eq a => a
// -> a -> Bool`) and at a compound type (`showIt :: Show (f a) => …`):
// a wanted at each use, a given at the instance's type in each instance
// body, a dictionary parameter of the method in the dictionary world; an
// instance whose type lacks the class is still an instance.
mll_test!(method_context_flexible, "method_context_flexible.mll");
// Q158: a signature's context at a compound type (`Size (Pair a b) =>`,
// `Show [a] =>`) is a given at that type, looked up before any instance
// is tried, in the specialized and the dictionary-passing world.
mll_test!(signature_context_compound, "signature_context_compound.mll");
// T2: a derived instance of a parameterized type records GHC's derived
// context and has a dictionary form, so it stays correct past the
// specialization limit and inside dictionary-passing bodies; a phantom
// parameter demands no instance.
mll_test!(derived_dictform, "derived_dictform.mll");
// W83: derived instances are the instances GHC derives (U1, U3, U16,
// U17, Q27, Q104) — each case's header says what it pins.
mll_test!(derive_functor_shapes, "derive_functor_shapes.mll");
mll_test!(derive_functor_strictness, "derive_functor_strictness.mll");
mll_test!(derived_context_dictform, "derived_context_dictform.mll");
mll_test!(derived_newtype_classes, "derived_newtype_classes.mll");
mll_test!(derived_newtype_strictness, "derived_newtype_strictness.mll");
mll_test!(derived_context_phantom, "derived_context_phantom.mll");
mll_test!(derived_context_written, "derived_context_written.mll");
mll_test!(derived_context_recursive, "derived_context_recursive.mll");
mll_test!(showsprec_precedence, "showsprec_precedence.mll");
// W85: type families and kinds (U4, U14, U21) — each case's header says
// what it pins.
mll_test!(type_family_equation_patterns, "type_family_equation_patterns.mll");
mll_test!(type_family_class_constraints, "type_family_class_constraints.mll");
mll_test!(type_family_function_types, "type_family_function_types.mll");
// W92: an equality with a family application waits until it can be
// decided (Q90, Q130).
mll_test!(type_family_deferred_equalities, "type_family_deferred_equalities.mll");
mll_test!(kind_dependency_groups, "kind_dependency_groups.mll");
mll_test!(kind_fixed_by_later_use, "kind_fixed_by_later_use.mll");
mll_test!(derived_strictness_audit, "derived_strictness_audit.mll");
mll_test!(empty_type_derived_methods, "empty_type_derived_methods.mll");
mll_test!(derive_shapes_gadt_recursive, "derive_shapes_gadt_recursive.mll");
mll_test!(derived_applied_context, "derived_applied_context.mll");
mll_test!(instance_context_applied_variable, "instance_context_applied_variable.mll");
mll_test!(instance_context_applied_concrete, "instance_context_applied_concrete.mll");
// T5/X1/X2/L14: one dispatch decision for every method form in the
// dictionary-passing fallback — structural operators and named methods
// over a polymorphic element, first-class operators, prefix negation,
// literals at an existential type, an operator whose class variable sits
// in the right operand, the builtin monads' bind as a dictionary value,
// and `traverse`'s own Applicative dictionary.
mll_test!(dict_dispatch_forms, "dict_dispatch_forms.mll");
// First-class ($)/(.) sections emit real function values (the OpFunc
// fallback wrote the operator verbatim into Lua — a syntax error); the
// iife flattener declines vararg lambdas.
mll_test!(opfunc_dollar_compose, "opfunc_dollar_compose.mll");
mll_test!(hashmap, "hashmap.mll");
mll_test!(gadts, "gadts.mll");
mll_test!(tuples, "tuples.mll");
mll_test!(trees, "trees.mll");
mll_test!(mutual_recursion, "mutual_recursion.mll");
mll_test!(higher_order, "higher_order.mll");
mll_test!(fizzbuzz, "fizzbuzz.mll");
mll_test!(purehashmap, "purehashmap.mll");
mll_test!(poly_recursion, "poly_recursion.mll");
mll_test!(poly_recursion_user_class, "poly_recursion_user_class.mll");
mll_test!(non_strict, "non_strict.mll");
mll_test!(compose_non_strict, "compose_non_strict.mll");
mll_test!(section_operand_shared, "section_operand_shared.mll");
mll_test!(list_element_laziness, "list_element_laziness.mll");
mll_test!(tuple_field_laziness, "tuple_field_laziness.mll");
mll_test!(case_in_do_let, "case_in_do_let.mll");
mll_test!(functor_applicative, "functor_applicative.mll");
mll_test!(fmap_pure_bind_chain, "fmap_pure_bind_chain.mll");
mll_test!(io_actions, "io_actions.mll");
mll_test!(haskell_compat, "haskell_compat.mll");
mll_test!(pattern_matching, "pattern_matching.mll");
mll_test!(typeclasses_full, "typeclasses_full.mll");
mll_test!(user_class_method_per_use, "user_class_method_per_use.mll");
mll_test!(do_notation, "do_notation.mll");
mll_test!(list_comprehensions, "list_comprehensions.mll");
mll_test!(scoping, "scoping.mll");
mll_test!(type_aliases, "type_aliases.mll");
mll_test!(edge_cases, "edge_cases.mll");
mll_test!(feature_interactions, "feature_interactions.mll");
mll_test!(demand_analysis, "demand_analysis.mll");
mll_test!(ffi_strictness, "ffi_strictness.mll");
mll_test!(where_func_order, "where_func_order.mll");
mll_test!(local_fn_equations, "local_fn_equations.mll");
mll_test!(local_guard_fallthrough, "local_guard_fallthrough.mll");
// D10: local functions are under the coverage check; the complete ones of
// every kind of group compile and evaluate as under GHC.
mll_test!(local_function_coverage, "local_function_coverage.mll");
mll_test!(where_fn_in_pattern_guard, "where_fn_in_pattern_guard.mll");
// Q88/Q67: every block is the same block laid out or in explicit braces;
// an empty `let` group; Q93: backtick type operators; U13: a forall
// binder's kind is inferred and its context is the signature's; `import M
// qualified`; Q96: `C {}` for a constructor without field names.
mll_test!(explicit_layout_blocks, "explicit_layout_blocks.mll");
mll_test!(layout_empty_let_group, "layout_empty_let_group.mll");
mll_test!(backtick_type_operators, "backtick_type_operators.mll");
mll_test!(forall_binder_kinds, "forall_binder_kinds.mll");
mll_test!(import_qualified_post, "import_qualified_post.mll");
mll_test!(record_braces_without_fields, "record_braces_without_fields.mll");
mll_test!(gadt_pattern_guards, "gadt_pattern_guards.mll");
mll_test!(coverage_written_matches, "coverage_written_matches.mll");
mll_test!(gadt_case_refinement, "gadt_case_refinement.mll");
mll_test!(where_group_mutual, "where_group_mutual.mll");
mll_test!(type_alias, "type_alias.mll");
mll_test!(selective_import, "selective_import.mll");
mll_test!(multiline_list, "multiline_list.mll");
mll_test!(nested_calls, "nested_calls.mll");
mll_test!(seq_when_putstr, "seq_when_putstr.mll");
mll_test!(any_type, "any_type.mll");
mll_test!(any_ffi_marshal, "any_ffi_marshal.mll");
mll_test!(bytestring, "bytestring.mll");
mll_test!(operator_fixity, "operator_fixity.mll");
mll_test!(fixity_import, "fixity_import.mll");
mll_test!(export_module, "export_module.mll");
mll_test!(gated_json_derive, "gated_json_derive.mll");
mll_test!(module_reexport, "module_reexport.mll");
mll_test!(module_reexport_chain, "module_reexport_chain.mll");
mll_test!(module_reexport_alias, "module_reexport_alias.mll");
mll_test!(import_hiding, "import_hiding.mll");
mll_test!(record_update, "record_update.mll");
mll_test!(record_update_lazy, "record_update_lazy.mll");
mll_test!(record_update_call_sites, "record_update_call_sites.mll");
mll_test!(where_local_no_leak, "where_local_no_leak.mll");
mll_test!(caf_trap_lazy, "caf_trap_lazy.mll");
mll_test!(const_propagation, "const_propagation.mll");
mll_test!(case_irrefutable_lazy, "case_irrefutable_lazy.mll");
mll_test!(wrapper_splice, "wrapper_splice.mll");
mll_test!(tuple_instance, "tuple_instance.mll");
mll_test!(functor_forward_ref, "functor_forward_ref.mll");
mll_test!(gadt_exhaustive_rigid, "gadt_exhaustive_rigid.mll");
mll_test!(gadt_unnamed_universal, "gadt_unnamed_universal.mll");
mll_test!(gadt_clause_refinement_local, "gadt_clause_refinement_local.mll");
mll_test!(gadt_clause_refinement_dict, "gadt_clause_refinement_dict.mll");
mll_test!(gadt_constructor_context, "gadt_constructor_context.mll");
mll_test!(gadt_refinement_given, "gadt_refinement_given.mll");
mll_test!(gadt_late_class_constraint, "gadt_late_class_constraint.mll");
mll_test!(radix_literals, "radix_literals.mll");
mll_test!(qualified_operator_module, "qualified_operator_module.mll");
mll_test!(import_merge, "import_merge.mll");
mll_test!(import_dual_forms, "import_dual_forms.mll");
mll_test!(alias_ctor_collision, "alias_ctor_collision.mll");
mll_test!(dot_spacing, "dot_spacing.mll");
mll_test!(infix_method_defs, "infix_method_defs.mll");
mll_test!(import_operator_list, "import_operator_list.mll");
mll_test!(newtype_nextline_brace, "newtype_nextline_brace.mll");
mll_test!(block_comment_layout, "block_comment_layout.mll");
mll_test!(guard_qualifier_lists, "guard_qualifier_lists.mll");
mll_test!(where_tuple_binding, "where_tuple_binding.mll");
mll_test!(declaration_boundaries, "declaration_boundaries.mll");
mll_test!(private_helper_names, "private_helper_names.mll");
// One module per scope: a bare name means what the module that wrote it
// has in scope — its own declaration, else an import's, else the
// Prelude's — whatever other modules of the program call their own.
mll_test!(scope_root_shadows_import, "scope_root_shadows_import.mll");
mll_test!(scope_same_name_imports, "scope_same_name_imports.mll");
mll_test!(scope_import_lists, "scope_import_lists.mll");
mll_test!(scope_import_lists_swapped, "scope_import_lists_swapped.mll");
mll_test!(scope_alias_surface, "scope_alias_surface.mll");
mll_test!(list_item_forms, "list_item_forms.mll");
mll_test!(scope_prelude_names, "scope_prelude_names.mll");
mll_lib_test!(scope_local_names, "scope_local_names.mll");
mll_test!(scope_same_type_name_imports, "scope_same_type_name_imports.mll");
mll_test!(scope_own_type_names, "scope_own_type_names.mll");
mll_lib_test!(scope_list_next_to_alias, "scope_list_next_to_alias.mll");
// A name the compiler's own desugaring wrote (the `concatMap` of a list
// comprehension, the `enumFrom…` of a range, the `error` of a partial
// match, the `&&` of a guard comma, the `>>=` of a `do` block) means the
// Prelude's entity, whatever the module defines, imports, hides or binds
// locally under that spelling.
mll_test!(desugar_own_definitions, "desugar_own_definitions.mll");
mll_lib_test!(desugar_local_binders, "desugar_local_binders.mll");
mll_test!(desugar_imported_names, "desugar_imported_names.mll");
mll_test!(desugar_module_own_names, "desugar_module_own_names.mll");
mll_test!(desugar_qualified_prelude, "desugar_qualified_prelude.mll");
// No name of a program can be taken for one of the compiler's, and no two
// names share a Lua name: local binders, constructors, fields, operators
// and top-level functions spelled like Lua's reserved words and globals,
// like the runtime library's functions, like generated instance methods,
// structural instances, specializations and dictionary forms, and like
// each other once primes, dots and operator characters are written out.
mll_lib_test!(names_local_binders, "names_local_binders.mll");
mll_test!(names_constructors_fields, "names_constructors_fields.mll");
mll_test!(names_generated, "names_generated.mll");
mll_test!(names_operators, "names_operators.mll");
mll_test!(names_modules, "names_modules.mll");
mll_lib_test!(names_lua_globals, "names_lua_globals.mll");
mll_lib_test!(names_generic_metadata, "names_generic_metadata.mll");
// Constructors, classes, class methods and record fields are entities of
// the module that declares them, like functions and types: two modules'
// private `Node`, `Pretty` or `name` are different entities, every
// reference is bound in its own module's scope (import and export lists,
// `T(..)`, `hiding`, qualified names included), instances are global, and
// what the program shows at run time (show, JSON tags and keys, LuaDict
// keys, Generic metadata) is the source spelling.
mll_test!(entities_constructors, "entities_constructors.mll");
mll_test!(entities_classes, "entities_classes.mll");
mll_test!(entities_fields, "entities_fields.mll");
mll_test!(entities_prelude_names, "entities_prelude_names.mll");
mll_test!(entities_import_lists, "entities_import_lists.mll");
mll_lib_test!(entities_runtime_spellings, "entities_runtime_spellings.mll");
// A fixity belongs to the operator entity that declares it: an occurrence
// groups by the fixity of what it denotes in its own scope — a local
// binder, the module's own operator, an imported one, the Prelude's —
// whatever other entities of the program share the spelling.
mll_test!(fixity_own_operator, "fixity_own_operator.mll");
mll_test!(fixity_not_imported, "fixity_not_imported.mll");
mll_test!(fixity_qualified_only, "fixity_qualified_only.mll");
mll_test!(qualified_lexemes, "qualified_lexemes.mll");
mll_test!(fixity_local_binders, "fixity_local_binders.mll");
mll_test!(fixity_class_method, "fixity_class_method.mll");
mll_test!(fixity_reexport, "fixity_reexport.mll");
mll_test!(fixity_prelude_spelling, "fixity_prelude_spelling.mll");
mll_test!(fixity_type_operators, "fixity_type_operators.mll");
mll_test!(fixity_table, "fixity_table.mll");
mll_test!(negative_pattern_parens, "negative_pattern_parens.mll");
mll_test!(dash_run_operators, "dash_run_operators.mll");
mll_test!(underscore_names_no_capture, "underscore_names_no_capture.mll");
mll_test!(temp_named_bindings, "temp_named_bindings.mll");
mll_test!(bounded_product, "bounded_product.mll");
mll_test!(bounded_tuple_int, "bounded_tuple_int.mll");
mll_test!(prelude_enum_bounded_instances, "prelude_enum_bounded_instances.mll");
mll_test!(ord_bool, "ord_bool.mll");
mll_test!(num_sign_edges, "num_sign_edges.mll");
mll_test!(record_brace_next_line, "record_brace_next_line.mll");
mll_test!(enum_range, "enum_range.mll");
mll_test!(enum_zero_step_range, "enum_zero_step_range.mll");
// N11: Int ranges reaching maxBound/minBound terminate with GHC's
// elements (Lua 5.3+ golden) and terminate on a doubles-only host too.
mll_test!(enum_int_bounds, "enum_int_bounds.mll");
mll_test!(enum_int_bounds_terminate, "enum_int_bounds_terminate.mll");
// An integer literal beyond the Int range at Int is GHC's `fromInteger`:
// the value modulo 2^64 (Lua 5.3+ golden), and the in-window values on
// every host.
mll_test!(int_literal_wrap, "int_literal_wrap.mll");
mll_test!(int_literal_wrap_window, "int_literal_wrap_window.mll");
mll_test!(read_typeclass, "read_typeclass.mll");
mll_test!(read_grammar, "read_grammar.mll");
mll_test!(read_int_wrap, "read_int_wrap.mll");
// N12/Q35: floor/ceiling/truncate/round of a Number always yield an Int —
// 0 for NaN and the infinities, the exact value modulo 2^64 past 2^63 (on
// every host), and Int arithmetic on the wrapped results (Lua 5.3+ golden).
mll_test!(round_to_int_nonfinite, "round_to_int_nonfinite.mll");
mll_test!(round_to_int_wrap, "round_to_int_wrap.mll");
mll_test!(monad_nonio, "monad_nonio.mll");
mll_test!(derive_enum, "derive_enum.mll");
mll_test!(nested_eq, "nested_eq.mll");
mll_test!(st_return, "st_return.mll");
mll_test!(local_overflow, "local_overflow.mll");
mll_test!(locals_iife_limit, "locals_iife_limit.mll");
mll_test!(existentials, "existentials.mll");
// Constrained existentials (`forall a. Show a => Con a`): the pack side
// proves the instance, the unpack side gets exactly the declared classes
// on the skolemized hidden type. The rejection half (skolems must not
// unify with concrete types or escape) is exercised by the
// existential_unpacking_* tests below.
mll_test!(existential_constraints, "existential_constraints.mll");
mll_test!(derive_functor, "derive_functor.mll");
mll_test!(derive_functor_nested, "derive_functor_nested.mll");
// Foldable/Traversable: class methods (foldr/foldl/traverse), the generic
// Prelude functions over them, the Monoid class behind foldMap, liftA2,
// and user-defined instances of all three on a custom type
mll_test!(foldable, "foldable.mll");
mll_test!(traversable, "traversable.mll");
mll_test!(foldable_user_instance, "foldable_user_instance.mll");
mll_test!(monoid_instances, "monoid_instances.mll");
mll_test!(monoid_mappend_default, "monoid_mappend_default.mll");
mll_test!(source_class_nullary, "source_class_nullary.mll");
mll_test!(derive_eq, "derive_eq.mll");
mll_test!(derive_ord, "derive_ord.mll");
mll_test!(derive_ord_large_enum, "derive_ord_large_enum.mll");
mll_test!(derive_ord_large_sum, "derive_ord_large_sum.mll");
mll_test!(luadict_enum_ord, "luadict_enum_ord.mll");
mll_test!(ord_max_min, "ord_max_min.mll");
// U2: every Ord/Eq method of a derived, defaulted or builtin instance calls
// the component methods GHC's calls, operands in GHC's order — shown by a
// component whose methods report their calls, and by NaN, where the order
// is not total and the methods of `Number` disagree with each other.
mll_test!(ord_method_calls, "ord_method_calls.mll");
mll_test!(ord_partial_order_nan, "ord_partial_order_nan.mll");
mll_test!(ord_partial_order_shapes, "ord_partial_order_shapes.mll");
mll_test!(action_value_bindings, "action_value_bindings.mll");
mll_test!(action_value_positions, "action_value_positions.mll");
mll_test!(try_catch_first_class, "try_catch_first_class.mll");
mll_test!(infix_application, "infix_application.mll");
mll_test!(first_class_operators, "first_class_operators.mll");
mll_test!(ffi_action_values, "ffi_action_values.mll");
mll_test!(ffi_try_catch_values, "ffi_try_catch_values.mll");
mll_test!(quot_rem_fixity, "quot_rem_fixity.mll");
mll_test!(dollar_stays_lazy, "dollar_stays_lazy.mll");
mll_test!(guarded_clause_scope, "guarded_clause_scope.mll");
mll_test!(local_shadows_specials, "local_shadows_specials.mll");
mll_test!(backtick_local_operators, "backtick_local_operators.mll");
mll_test!(inline_no_capture, "inline_no_capture.mll");
mll_test!(demand_shadowing, "demand_shadowing.mll");
// Structured demand rows vs. shadowing (F2): a case binder over a strict
// where-local / top-level name must not eagerize a binding the real callee
// never demands.
mll_test!(shadowed_demand_rows, "shadowed_demand_rows.mll");
// A binder's concreteness claim is a property of that binding alone (L5):
// an inner binder named like a concrete enclosing name holds what ITS
// source delivers and is read forced; a concrete inner binder over a lazy
// outer name is read bare (its emission equals the unshadowed twin's —
// codegen_shape.rs).
mll_test!(shadow_concrete_binders, "shadow_concrete_binders.mll");
mll_test!(shadow_lazy_outer, "shadow_lazy_outer.mll");
// A clause's where group is emitted once, after the clause's pattern
// bindings: a destructuring single-clause function's where values and
// functions read the pattern variables as locals (found while fixing L5).
mll_test!(where_after_patterns, "where_after_patterns.mll");
// A multi-clause function forces only the columns GHC's left-to-right match
// would force (L7): a column the first clause scrutinizes to the right of a
// column that can fail is forced inside the clause condition, not at entry.
mll_test!(first_clause_column_order, "first_clause_column_order.mll");
mll_test!(pattern_forces_without_tests, "pattern_forces_without_tests.mll");
// A function literal never captures more enclosing locals than the host
// allows (O11): LuaJIT refuses a function with more than 60 upvalues, so
// the last Lua-level pass routes the captures of a function over its
// budget through a table of the declaring scope, keeping every routed
// variable one shared cell (a thunk made before the bindings it reads
// are assigned; the ST in-place force), with one table per declaring
// scope for an inner lambda past PUC's 255 as well.
mll_test!(upvalue_budget, "upvalue_budget.mll");
mll_test!(upvalue_budget_shared, "upvalue_budget_shared.mll");
mll_test!(upvalue_budget_past_hosts, "upvalue_budget_past_hosts.mll");
mll_test!(upvalue_budget_spilled, "upvalue_budget_spilled.mll");
// A clause's eta padding is applied by the clause's result alone: a where
// value whose RHS is a guarded case under padding emits an ordinary match
// (found while fixing the where-group emission).
mll_test!(eta_where_value, "eta_where_value.mll");
// A callee's strictness row applies to a call only when the call saturates
// the row (L8): a partial application builds a closure and forces nothing,
// so `f x = seq (g x) 1` is lazy in x; the saturated twins keep their force.
mll_test!(partial_application_rows, "partial_application_rows.mll");
mll_test!(seq_action_value, "seq_action_value.mll");
mll_test!(rank2, "rank2.mll");
// The routes by which a polymorphic argument may reach a higher-rank
// parameter (direct application, `$`, a lambda checked against a rank-3
// parameter); the rejected routes are in compile_errors.rs.
mll_test!(rank2_argument_routes, "rank2_argument_routes.mll");
mll_test!(class_method_constraints, "class_method_constraints.mll");

// Stress tests
mll_test!(stress_large_adt, "stress_large_adt.mll");
mll_test!(stress_deep_recursion, "stress_deep_recursion.mll");
mll_test!(stress_nested_expr, "stress_nested_expr.mll");
mll_test!(stress_deep_chain, "stress_deep_chain.mll");
mll_test!(stress_deep_parens, "stress_deep_parens.mll");
mll_test!(deep_append_chain, "deep_append_chain.mll");
mll_test!(deep_bool_chain, "deep_bool_chain.mll");
mll_test!(deep_compose_chain, "deep_compose_chain.mll");
mll_test!(deep_dollar_chain, "deep_dollar_chain.mll");
mll_test!(deep_if_ladder, "deep_if_ladder.mll");
mll_test!(deep_case_ladder, "deep_case_ladder.mll");
mll_test!(deep_then_chain, "deep_then_chain.mll");
mll_test!(deep_mixed_chains, "deep_mixed_chains.mll");
mll_test!(stress_many_functions, "stress_many_functions.mll");
mll_test!(stress_many_instances, "stress_many_instances.mll");
mll_test!(stress_long_do, "stress_long_do.mll");
mll_test!(stress_large_pattern, "stress_large_pattern.mll");
mll_test!(stress_deep_types, "stress_deep_types.mll");
mll_test!(stress_many_args, "stress_many_args.mll");
mll_test!(stress_list_ops, "stress_list_ops.mll");
mll_test!(stress_complex_program, "stress_complex_program.mll");
mll_test!(stress_long_do_200, "stress_long_do_200.mll");
mll_test!(wide_record, "wide_record.mll");
mll_test!(do_eval_order, "do_eval_order.mll");
mll_test!(do_let_scoping, "do_let_scoping.mll");
mll_test!(do_let_in_statement, "do_let_in_statement.mll");
mll_test!(prefix_minus_not_atom, "prefix_minus_not_atom.mll");
// F11: every multi-line construct shape continues across lines indented
// past the enclosing block's column — one layout rule in the token stream.
mll_test!(layout_continuation_lines, "layout_continuation_lines.mll");
// A declaration is `(funlhs | pat) rhs` in every declaration group: infix
// heads over full patterns and parenthesised heads at the top level and in
// class and instance bodies, pattern bindings at the top level and in
// let/where groups (lazy), and where/let groups with their own operators,
// signatures and fixities (F12h, F12i).
mll_test!(declaration_heads, "declaration_heads.mll");
mll_test!(pattern_bindings, "pattern_bindings.mll");
mll_test!(local_operator_scope, "local_operator_scope.mll");
// Strictness annotations: lazy patterns `~p` in every pattern position,
// strict constructor fields `!T` under every way a constructor is applied,
// and bang patterns `!p` next to the operator `!` (F12a, F12b).
mll_test!(lazy_patterns, "lazy_patterns.mll");
mll_test!(strict_fields, "strict_fields.mll");
mll_test!(bang_patterns, "bang_patterns.mll");
// Constructor operators: infix and backtick constructors declared, applied
// and matched with their fixities, shown by the derived Show's showsPrec,
// across modules, in the JSON/Generic derives; infix type constructors in
// declaration heads; operator-named pattern variables (F12c, Q12, Q84).
mll_test!(constructor_operators, "constructor_operators.mll");
mll_test!(constructor_operators_import, "constructor_operators_import.mll");
mll_test!(constructor_operators_qualified, "constructor_operators_qualified.mll");
mll_lib_test!(constructor_operators_derives, "constructor_operators_derives.mll");
mll_test!(infix_type_heads, "infix_type_heads.mll");
mll_test!(operator_pattern_variables, "operator_pattern_variables.mll");
// Records by constructor: record patterns `C { f = p }` / `C {}` in every
// pattern position and across modules, a field at a different position in
// each constructor (selector, pattern, construction, update), fields
// declared under one signature `C { a, b :: T }`, and those through the
// JSON/Generic derives (F12d, F12e, Q2, Q86, Q14, Q69).
mll_test!(record_patterns, "record_patterns.mll");
mll_test!(record_patterns_declarations, "record_patterns_declarations.mll");
mll_test!(record_patterns_import, "record_patterns_import.mll");
mll_test!(record_patterns_qualified, "record_patterns_qualified.mll");
mll_test!(record_field_positions, "record_field_positions.mll");
mll_test!(record_shared_field_types, "record_shared_field_types.mll");
mll_lib_test!(record_shared_fields_derives, "record_shared_fields_derives.mll");

// Three productions the grammar makes optional: a class or instance
// declaration without a body (F12m), a data declaration without
// constructors and the case without alternatives that eliminates it, with
// the alternatives of a braced case read like a layout block's (F12n), and
// operator names containing the symbol character `\` (F12o) — each also
// across modules.
mll_test!(class_instance_no_body, "class_instance_no_body.mll");
mll_test!(empty_data_types, "empty_data_types.mll");
mll_test!(empty_types_import, "empty_types_import.mll");
mll_test!(case_braces_guards, "case_braces_guards.mll");
mll_test!(backslash_operators, "backslash_operators.mll");
mll_test!(backslash_operators_import, "backslash_operators_import.mll");

// A case alternative's right-hand side is a declaration's: guards, then
// one `where` block scoping over all of them (F12l); and a written-out
// `;` separates the items of the implicit block it stands in (Q97).
mll_test!(case_alt_where, "case_alt_where.mll");
mll_test!(block_semicolons, "block_semicolons.mll");

// A case no alternative matches fails — over every literal type, under a
// constructor or tuple, past guards that all fail, in every position a
// case is emitted in — and only when its value is demanded (Q105).
mll_test!(case_match_failure, "case_match_failure.mll");

// A function no equation of which accepts its arguments fails — no
// pattern matches, or the guards of the matching equations all fail — for
// top-level, local, operator and instance-method definitions and guarded
// values alike, and only when its value is demanded (Q124).
mll_test!(function_match_failure, "function_match_failure.mll");

// The forms typed in GHC's order of checking so that an error in them is
// reported where it is (F13) — a lambda against a known function type, a
// comprehension's generator before its later qualifiers, a list literal's
// elements one by one — compute what they computed before.
mll_test!(checked_lambda_generator_order, "checked_lambda_generator_order.mll");

// A local binder and a module-level definition of one spelling are two
// entities: a definition whose body binds a local of its own name, and a
// value that mentions itself, are stored and read like every other —
// from definitions before and after them, in the entry module and in an
// imported one (Q83).
mll_test!(own_name_locals, "own_name_locals.mll");

// A function value is one Lua function with a parameter per arrow of its
// ground type, and every body that handles one knows that count: a
// polymorphic function that binds a type variable to a function type is
// compiled for that arrow shape wherever its body can tell, and a
// dictionary holds a class method once per arrow shape it is read at.
// Shared functions and class methods (fmap, pure, <*>, liftA2, *>, <*,
// >>=, foldr, traverse, a user class's) at lambdas, sections,
// constructors and partial applications of one to four parameters,
// through specialized code, class-constrained functions, existential
// and composed dictionaries and polymorphic recursion — each program
// once below the specialization cap and once above it (Q60).
mll_test!(function_values_shared_copies, "function_values_shared_copies.mll");
mll_test!(function_values_shared_copies_past_cap, "function_values_shared_copies_past_cap.mll");
mll_test!(function_values_through_dictionaries, "function_values_through_dictionaries.mll");
mll_test!(function_values_through_dictionaries_past_cap, "function_values_through_dictionaries_past_cap.mll");
mll_test!(let_recursive_groups, "let_recursive_groups.mll");
mll_test!(let_pattern_recursive, "let_pattern_recursive.mll");
mll_test!(exceptions, "exceptions.mll");
mll_test!(type_alias_tuple, "type_alias_tuple.mll");
mll_test!(pointfree_caf, "pointfree_caf.mll");
mll_test!(value_forward_alias, "value_forward_alias.mll");
mll_test!(clause_local_scope, "clause_local_scope.mll");
mll_test!(diamond_import, "diamond_import.mll");
// F3: an instance in a diamond's shared module must not trip the
// duplicate-instance check (the merge dedups by origin module).
mll_test!(diamond_instances, "diamond_instances.mll");
// F4: exhaustive shapes under the matrix checker (and its deliberate
// permissive holes) run with GHC-identical results.
mll_test!(exhaustiveness_matrix, "exhaustiveness_matrix.mll");
// F5: multi-line import lists (plain, hiding, and closing-paren-on-its-own-line).
mll_test!(multi_line_imports, "multi_line_imports.mll");
// F8: `-` after a record brace is subtraction, not a negative-literal arg.
mll_test!(record_brace_minus, "record_brace_minus.mll");
mll_test!(unit_type, "unit_type.mll");
// Instance-evidence resolution regressions (structured instance identity,
// deterministic class-variable dispatch, exact-identity specialization purge)
mll_test!(pair_ord_fields, "pair_ord_fields.mll");
mll_test!(mangle_collision, "mangle_collision.mll");
mll_test!(spec_limit_sibling, "spec_limit_sibling.mll");
mll_test!(tuple_eq_adt_elems, "tuple_eq_adt_elems.mll");
mll_test!(multi_clause_class_constraint, "multi_clause_class_constraint.mll");
mll_test!(lazy_cheap_bindings, "lazy_cheap_bindings.mll");
mll_test!(nested_just_pattern, "nested_just_pattern.mll");
mll_test!(non_exhaustive_live, "non_exhaustive_live.mll");
mll_test!(constructor_shadowing, "constructor_shadowing.mll");
mll_test!(constructor_shadowing_json, "constructor_shadowing_json.mll");
mll_test!(exitvalue_prelude, "exitvalue_prelude.mll");
// Instance contexts (`instance Show a => Show (Tree a)`): the context used to
// be parsed and discarded (bare form) or fail to parse (parenthesized form)
mll_test!(instance_context, "instance_context.mll");
mll_test!(instance_context_paren, "instance_context_paren.mll");
mll_test!(instance_context_multi, "instance_context_multi.mll");
mll_test!(instance_context_superclass, "instance_context_superclass.mll");
// Instance identities register module-wide before bodies are checked: a
// method body may use an instance declared later (or its own, recursively)
mll_test!(instance_forward_ref, "instance_forward_ref.mll");
// Application respects the callee's real arity: let/where-bound curried
// lambdas applied flat/staged/partially, nested-lambda bodies of top-level
// functions, `$`/`.` results that are still functions, and function-typed
// results flowing through the erased runtime generics (map/zipWith)
mll_test!(curried_lambda_arity, "curried_lambda_arity.mll");

// The other side of the same convention: a call site must not hand a
// fixed-arity callee (a shared prelude builtin, an erased runtime generic)
// more arguments than it declares, at an instantiation that widens its arity
mll_test!(over_application_arity, "over_application_arity.mll");

// head/(!!) return the element itself, never a raw lazy-cons-head thunk
// (the WHNF-return invariant) — and stay exactly as lazy as before
mll_test!(lazy_head_projection, "lazy_head_projection.mll");

// The constant folder and the runtime agree on div/mod: Haskell FLOOR
// semantics for every sign combination (folder used Euclidean before)
mll_test!(div_mod_fold_runtime, "div_mod_fold_runtime.mll");

// div/mod by zero raise instead of yielding inf/nan; div is integer-exact
// past 2^53 on the embedded Lua 5.4 (native // floor division)
mll_test!(div_exact_and_zero, "div_exact_and_zero.mll");

// prefix (`div 7 2`), partial (`map (div 10) xs`), and first-class div/mod
// work — not just the backtick infix — with forcing of thunked operands
// (audit finding 4)
mll_test!(div_mod_prefix_forms, "div_mod_prefix_forms.mll");

// return/pure are non-strict: a returned bottom is not forced until demanded
// (audit finding 6)
mll_test!(return_non_strict, "return_non_strict.mll");
mll_test!(return_bottom_interproc, "return_bottom_interproc.mll");

// A <-bound user-action result may be a thunk (non-strict return): the binder
// must not mark it concrete, and runST must force the thread's result to WHNF.
// Regression for the miscompilation "attempt to perform arithmetic on a table
// value" introduced alongside the non-strict return fix.
mll_test!(action_result_whnf, "action_result_whnf.mll");

// Independently-authored regression coverage for the same three findings
// (broader shapes than the case files above).
//
// Finding 1: elements pulled via head/tail/(!!) from lazily-generated lists
// are forced values (consumed via both arithmetic and show) ...
mll_test!(lazy_index_thunk_leak, "lazy_index_thunk_leak.mll");
// ... while unconsumed bottoms stay unevaluated and infinite/self-referential
// lists still work (the laziness half of the contract)
mll_test!(lazy_index_laziness_contract, "lazy_index_laziness_contract.mll");

// A parameter scrutinized only by LATER clauses: the chain-split rebind
// (`p = __force(p)` once the earlier clauses failed) must not disturb
// GHC clause-order laziness, and blocked splits keep per-use forcing
mll_test!(later_clause_force_once, "later_clause_force_once.mll");

// As-patterns: `xs@p` binds the whole value while matching `p`; forces
// exactly when `p` forces, clause-order laziness preserved
mll_test!(as_patterns, "as_patterns.mll");

// Finding 2: folder and runtime agree on floor-semantics div/mod for every
// sign combination (lit / run / agree triples), plus edge and larger
// operands, the div/mod identity law, and the divisor-sign mod-range law
mll_test!(div_mod_fold_runtime_agree, "div_mod_fold_runtime_agree.mll");
mll_test!(div_mod_negative_edge, "div_mod_negative_edge.mll");

// Finding 3: div/mod by zero raise in function, literal-infix, let-bound and
// computed-zero forms; small div/mod stay exact in all four sign quadrants;
// quotients past 2^53 are integer-exact on the embedded Lua 5.4, both at the
// point of division and flowing onward through show/arithmetic/folds;
// negative-divisor literals fold to floor (not Euclidean) answers.
// NOTE: the independent suite also had div_zero_other_forms.mll (prefix /
// partial / first-class `div 1 0` etc.); it is EXCLUDED — prefix and
// first-class div/mod compile to a nil call (unfixed Finding 4).
mll_test!(div_mod_by_zero_raises, "div_mod_by_zero_raises.mll");
mll_test!(div_mod_small_exact, "div_mod_small_exact.mll");
mll_test!(div_large_exact, "div_large_exact.mll");
mll_test!(div_large_interaction, "div_large_interaction.mll");
mll_test!(div_mod_negative_literal_folding, "div_mod_negative_literal_folding.mll");
mll_test!(linear_affine_basic, "linear_affine_basic.mll");
mll_test!(linear_mult_poly, "linear_mult_poly.mll");
mll_test!(getline, "getline.mll");
mll_test!(readline, "readline.mll");
mll_test!(even_odd, "even_odd.mll");
mll_test!(even_odd_64bit, "even_odd_64bit.mll");
mll_test!(inline_sharing, "inline_sharing.mll");
// These two were in the GHC-oracle corpus but missing from the runnable list
// (found by mll_case_registry_is_complete): the oracle compares their stdout
// against GHC, this runs their in-program assertions directly.
mll_test!(exponent_op, "exponent_op.mll");
mll_test!(integer_bignum, "integer_bignum.mll");
// Big-integer literals inside guard conditions: the guard sub-generator must
// intern into the module's ONE shared __mll_biglit pool (F1 — it once carried
// its own discarded pool, so guards read a colliding slot or a nil table).
mll_test!(big_lit_guards, "big_lit_guards.mll");
mll_test!(big_lit_guard_only, "big_lit_guard_only.mll");
// Backend-fuzzer regressions (indices 34/61/66 of the first batch): paren
// idempotence through IIFE flattening, escaping-reference always-cheap
// poisoning, and arity-widening specialization at a dead-variable type.
mll_test!(fuzz_backend_regressions, "fuzz_backend_regressions.mll");
// A14/A15: general patterns in do-binds and local-binding parameters.
mll_test!(do_pattern_binds, "do_pattern_binds.mll");
mll_test!(do_pattern_bind_failure, "do_pattern_bind_failure.mll");
mll_test!(let_pattern_params, "let_pattern_params.mll");
// A16: structural Ord (lists/tuples/Maybe) and sort/sortBy.
mll_test!(ord_structural, "ord_structural.mll");
// A17: structural HashMap keys.
mll_test!(hashmap_structural_keys, "hashmap_structural_keys.mll");
// Nil-represented values (Nothing, [], ()) under scalar keys survive
// storage (the __mll_hm_nilv sentinel; a backend-fuzzer find).
mll_test!(hashmap_nil_values, "hashmap_nil_values.mll");
// The fused case-of-hmLookup emission (raw slot read, no Just cell):
// hit/miss/stored-nil-sentinel, both branch orders, wildcard, and the
// guarded shape that must NOT fuse.
mll_test!(hm_lookup_case_fused, "hm_lookup_case_fused.mll");
// The fused hmLookup case with a lazy key and a lazy map handle: the
// runtime slot read forces both.
mll_test!(hm_lookup_lazy_operands, "hm_lookup_lazy_operands.mll");
// Persistent-map versioning (the diff+reroot representation): held old
// versions, forks, overwrite diffs, the materialize path past the
// reroot cap, stored-Nothing across flips, the frozen shared empty,
// and the encoded-structural-key family — in every read order.
mll_test!(hashmap_versions, "hashmap_versions.mll");
// Forcing enumerators (show, toList) over a version whose values read
// OTHER versions of the same family: the force reroots the shared store,
// so enumeration must snapshot first. Also pins compare-on-NaN = GT.
mll_test!(hashmap_enum_reroot, "hashmap_enum_reroot.mll");
// A read whose KEY reads another version of the same family (H1): the
// structural encoder forces the key's components, and that force reroots
// the shared store, so every reader encodes the key before it fetches the
// store. All reader families, both directions, through Data.Map/Data.Set.
mll_test!(hashmap_read_key_reroot, "hashmap_read_key_reroot.mll");
// A discarded `pure x`/`return x` in every spelling (`return $ e` once
// emitted a bare payload as a Lua statement — a load failure).
mll_test!(pure_discard_spellings, "pure_discard_spellings.mll");
// Dictionary passing past the specialization limit at the BUILTIN numeric
// types: the Int/Number instances map `+`/`-`/`*`/`/`/`div`… to themselves
// (inlined operators), so the dictionary must carry a callable for them.
mll_test!(dict_builtin_operators, "dict_builtin_operators.mll");
// Newtype transparency: saturated constructor applications erased in the
// IR, the first-class constructor a forcing identity — a newtype-typed
// result is never a raw thunk (map N over lazy elements, dict-passing
// instance methods), laziness of the payload kept, seq forces it.
mll_test!(newtype_whnf, "newtype_whnf.mll");
// Strict Prelude folds (length/sum/product/maximum/minimum via the foldl'
// class method) over 3e5-element unfused lists on which the lazy-foldl
// definitions overflowed the Lua stack; the builtin-class default body
// (a Foldable instance without foldl'); foldl stays lazy.
mll_test!(strict_folds, "strict_folds.mll");
// Constrained existentials capture their class dictionaries: method uses
// at the hidden type (named, infix, via containers, helpers, superclasses)
// dispatch through them; unsaturated/re-packed constructors, case guards,
// record syntax, payload laziness, and a pack inside a dict-passing body.
mll_test!(existential_dicts, "existential_dicts.mll");
mll_test!(existential_nested_dicts, "existential_nested_dicts.mll");
// GHC's Ord defaults on the builtin class: compare-only and (<=)-only
// instances, with the other methods (and sort/maximum) following.
mll_test!(ord_minimal_instance, "ord_minimal_instance.mll");
mll_test!(sort_ghc_algorithm, "sort_ghc_algorithm.mll");
mll_lib_test!(sort_ghc_algorithm_data_list, "sort_ghc_algorithm_data_list.mll");
// maximum/minimum are foldl1' max / foldl1' min through the instance's own
// max/min (GHC's tie sides, lawless instances, NaN and -0.0 at Number).
mll_test!(maximum_minimum_class_fold, "maximum_minimum_class_fold.mll");
// L12/M12: scanl/scanl1, intersperse, span/break and foldl' are GHC's
// definitions clause for clause — the seed before the list, the element
// before the tail, the pair after the match and the guard, the incoming
// accumulator forced — so they demand exactly what GHC's do.
mll_test!(list_definitions_laziness, "list_definitions_laziness.mll");
// GHC's Eq and Show defaults on the builtin classes: a `/=`-only Eq
// instance, a showsPrec-only Show instance with showParen precedence,
// and show-only instances left unparenthesized inside derived fields/Just.
mll_test!(eq_minimal_instance, "eq_minimal_instance.mll");
mll_test!(num_minimal_instance, "num_minimal_instance.mll");
mll_test!(fractional_integral_minimal, "fractional_integral_minimal.mll");
mll_test!(enum_minimal_instance, "enum_minimal_instance.mll");
mll_test!(foldable_foldr_only, "foldable_foldr_only.mll");
mll_test!(minimal_defaults_dictionary, "minimal_defaults_dictionary.mll");
mll_test!(monoid_mconcat_only, "monoid_mconcat_only.mll");
mll_test!(show_shows_prec_instance, "show_shows_prec_instance.mll");
// GHC's boxed-STArray laziness: stores keep the value as given (a
// never-read bottom is silent); reads force the slot.
mll_test!(st_lazy_store, "st_lazy_store.mll");
// A bind-chain readSTArray spelled inline at its site delivers its array
// and index in WHNF itself (a lazy loop index, a lazy handle), beside the
// writes, modifies and IORef operations whose runtime forces them.
mll_test!(st_inline_read_lazy_operands, "st_inline_read_lazy_operands.mll");
// L16: every STArray access is bounds-checked like GHC's — a read, write
// or modify outside 0 .. n-1 raises `Ix{Int}.index: Index (i) out of range
// ((0,n-1))` where catch/try see it, in every access form (inline read,
// helper call, statement-position write/modify, first-class actions).
mll_test!(st_array_bounds, "st_array_bounds.mll");
// O8: a prefix minus over a negative literal that arrives through inlining
// (`y - (-x)` at `x = -5`) is folded at the substitution, and the Lua
// printer never juxtaposes two minus signs (`--` is a comment), so the
// emitted module loads; Int, Number and the Integer method path.
mll_test!(negate_inlined_negative_literal, "negate_inlined_negative_literal.mll");
// Guard-established nonzero divisors are evaluated eagerly; a `>=` guard
// establishes nothing and the modulus stays a suspension.
mll_test!(guard_nonzero_divisor, "guard_nonzero_divisor.mll");
// Closure-free lifting of let-block suspensions whose captures settle
// before the allocation (value capture == variable capture there).
mll_test!(thunklift_settled_captures, "thunklift_settled_captures.mll");
// GHC's `Monad (Either e)`: do-notation, Left short-circuit, mapM/
// traverse/sequence/forM and Control.Monad combinators over Either.
mll_test!(either_monad, "either_monad.mll");
// fromIntegral over every Int/Integer/Number source/target pair.
mll_test!(from_integral, "from_integral.mll");
// floor/ceiling/truncate/round (round half to even, as GHC).
mll_test!(rounding, "rounding.mll");
// -0.0 and 0.0 are one map key, scalar and structural (value-based
// structural key encoding).
mll_test!(negative_zero_keys, "negative_zero_keys.mll");
// An FFI-leaked integer-subtype Number and its float spelling are one
// structural map key (not GHC-twinnable: the subtype is Lua's).
mll_test!(int_subtype_keys, "int_subtype_keys.mll");
// Haskell 2010 §3.13 pattern guards and let qualifiers (join-point
// lowering in the parser; clause/case/where/instance positions).
mll_test!(pattern_guards, "pattern_guards.mll");
mll_test!(dead_var_specialization, "dead_var_specialization.mll");
mll_test!(foldl_lazy_accumulator, "foldl_lazy_accumulator.mll");
// Record construction against the constructor's own fields (multi-
// constructor records) and infix method clauses with pattern operands.
mll_test!(record_multi_constructor, "record_multi_constructor.mll");
mll_test!(instance_infix_pattern_methods, "instance_infix_pattern_methods.mll");
// `;` separators in let groups; the Prelude's repeat/cycle.
mll_test!(let_semicolon_separators, "let_semicolon_separators.mll");
mll_test!(repeat_cycle, "repeat_cycle.mll");
mll_test!(prelude_lookup, "prelude_lookup.mll");
// Ascription variables instantiated afresh after the rigid check; record
// field selector sections `(.field)`.
mll_test!(ascription_instantiation, "ascription_instantiation.mll");
mll_test!(record_dot_sections, "record_dot_sections.mll");
// Unannotated literal HashMap keys default to Int (and show as such).
mll_test!(hashmap_key_defaulting, "hashmap_key_defaulting.mll");
// The list-pipeline fusion (fuse.rs): foldl' over map/filter/range
// chains as one loop — range/leaf sources, nesting on both sides of a
// filter, empty sources, argument order of the fold step.
mll_test!(list_pipeline_fused, "list_pipeline_fused.mll");
// Fusion growth: sum/length consumers, the take stage (budget semantics
// at both loop positions), operator/lambda/partial-application fold
// functions, the stage-strictness gates (a lazy map/filter function
// declines — the round-1 fusion miscompiled those), and the demand
// analyzer's composition + eta-padded rows that feed the gates.
mll_test!(list_fusion_growth, "list_fusion_growth.mll");
// A fused take's exhaustion check is decided at the budget's own
// position, before anything inside the take (inner budgets, the source
// list, a range's bounds) is evaluated (L10 a): `sum (take 0 (map g ⊥))`
// is the seed, a bottom budget still raises first, and the unfused
// shapes agree. A case-lambda stage is strict in its parameter only when
// its first pattern scrutinizes the value (L10 b).
mll_test!(fuse_take_budget_first, "fuse_take_budget_first.mll");
// The runtime list primitives force exactly what GHC's definitions force,
// in GHC's order (L11): take's realized-spine walk stops at a suspended
// tail (`head (take 2 (1 : ⊥))`, the knot `xs = 1 : ys; ys = take 3 xs`),
// zipWith matches its first list first and suspends both tails
// (`zipWith f [] ⊥`, `zipWith f [1] (2 : ⊥)`), splitAt is GHC's strict
// definition, `!!` forces the index before the list; zip/zip3/zipWith3,
// drop, takeWhile, replicate, last and init pinned alongside, fused and
// unfused.
mll_test!(list_primitives_force_like_ghc, "list_primitives_force_like_ghc.mll");
// GHC laziness of the runtime generics: map/zipWith lazy in f with
// per-head suspensions (call-by-need, shared), filter/foldr/foldl lazy
// in f until a structure exists — every error in the case must stay
// untouched.
mll_test!(lazy_generics_parity, "lazy_generics_parity.mll");
// A18: Foldable/Traversable-generic Prelude functions.
mll_test!(foldable_generic, "foldable_generic.mll");
// Data.IORef: basics + pointer-identity Eq, and GHC laziness parity
// (lazy writes, suspended modifyIORef, WHNF-only modifyIORef').
mll_test!(ioref_basic, "ioref_basic.mll");
mll_test!(ioref_laziness, "ioref_laziness.mll");
mll_test!(runtime_callback_arity, "runtime_callback_arity.mll");
// L15: the library traversals (mapM/traverse/sequence in IO, Maybe, Either;
// and/or/any/all/elem; concat; foldMap; unzip/partition/scanr; Data.Set)
// at 1e6 elements, and their GHC laziness/short-circuit on infinite lists
// and bottoms.
mll_test!(library_traversals_deep, "library_traversals_deep.mll");
mll_test!(library_traversals_lazy, "library_traversals_lazy.mll");
mll_test!(let_seq_pure_function, "let_seq_pure_function.mll");
mll_test!(integer_smallpath_bounds, "integer_smallpath_bounds.mll");
mll_test!(integer_bigdiv, "integer_bigdiv.mll");
// fromInteger at Number is GHC's integerToDouble: correctly rounded at
// every limb count (ties to even, Infinity past the double's range).
mll_test!(integer_to_number_rounding, "integer_to_number_rounding.mll");
mll_test!(integer_show_subtype, "integer_show_subtype.mll");
mll_test!(list_fusion_inline, "list_fusion_inline.mll");
// The foldl' consumer is recognized by the method's source identity, not
// a copied spelling of the list instance's generated method name, which
// had gone stale twice and left every foldl' pipeline unfused (Q44).
mll_test!(list_fusion_foldl_consumer, "list_fusion_foldl_consumer.mll");
mll_test!(inline_shadowed_free_var, "inline_shadowed_free_var.mll");
mll_test!(exact_let_eager, "exact_let_eager.mll");
mll_test!(exact_let_eager_hm, "exact_let_eager_hm.mll");
mll_test!(lit_pat_native_eq, "lit_pat_native_eq.mll");
mll_test!(lit_pat_typed_eq, "lit_pat_typed_eq.mll");
mll_test!(lit_pat_int_bounds, "lit_pat_int_bounds.mll");
mll_test!(lit_pat_int_bounds_wrap, "lit_pat_int_bounds_wrap.mll");
mll_test!(partial_app_uncovered_param, "partial_app_uncovered_param.mll");
mll_test!(mconcat_method, "mconcat_method.mll");
// A19: where-binding generalization.
mll_test!(where_polymorphism, "where_polymorphism.mll");

// GHC-style compatibility tests
macro_rules! ghc_test {
    ($name:ident, $file:expr) => {
        #[test]
        fn $name() {
            run_mll_file(Path::new(concat!("tests/ghc/", $file)), &[]);
        }
    };
}
ghc_test!(ghc_t001_fmap, "T001_fmap.mll");
ghc_test!(ghc_t002_applicative, "T002_applicative.mll");
ghc_test!(ghc_t003_maybe, "T003_do_maybe.mll");
ghc_test!(ghc_t004_dollar_fmap, "T004_dollar_fmap.mll");
ghc_test!(ghc_t005_list, "T005_list_monad.mll");
ghc_test!(ghc_cgrun004, "ghc_cgrun004.mll");
ghc_test!(ghc_cgrun007, "ghc_cgrun007.mll");
ghc_test!(ghc_cgrun008, "ghc_cgrun008.mll");
ghc_test!(ghc_cgrun010, "ghc_cgrun010.mll");
ghc_test!(ghc_cgrun054, "ghc_cgrun054.mll");
ghc_test!(ghc_cgrun058, "ghc_cgrun058.mll");
ghc_test!(ghc_cgrun063, "ghc_cgrun063.mll");
ghc_test!(ghc_cgrun009, "ghc_cgrun009.mll");
ghc_test!(ghc_cgrun011, "ghc_cgrun011.mll");
ghc_test!(ghc_cgrun012, "ghc_cgrun012.mll");
ghc_test!(ghc_cgrun013, "ghc_cgrun013.mll");
ghc_test!(ghc_cgrun014, "ghc_cgrun014.mll");
ghc_test!(ghc_cgrun015, "ghc_cgrun015.mll");
ghc_test!(ghc_cgrun016, "ghc_cgrun016.mll");
ghc_test!(ghc_cgrun017, "ghc_cgrun017.mll");
ghc_test!(ghc_cgrun018, "ghc_cgrun018.mll");
ghc_test!(ghc_cgrun019, "ghc_cgrun019.mll");
ghc_test!(ghc_cgrun020, "ghc_cgrun020.mll");
ghc_test!(ghc_cgrun021, "ghc_cgrun021.mll");
ghc_test!(ghc_cgrun022, "ghc_cgrun022.mll");
ghc_test!(ghc_cgrun023, "ghc_cgrun023.mll");
ghc_test!(ghc_cgrun024, "ghc_cgrun024.mll");
ghc_test!(ghc_cgrun025, "ghc_cgrun025.mll");
ghc_test!(ghc_cgrun026, "ghc_cgrun026.mll");
ghc_test!(ghc_cgrun027, "ghc_cgrun027.mll");
ghc_test!(ghc_cgrun028, "ghc_cgrun028.mll");
ghc_test!(ghc_cgrun029, "ghc_cgrun029.mll");
ghc_test!(ghc_cgrun030, "ghc_cgrun030.mll");
ghc_test!(ghc_cgrun031, "ghc_cgrun031.mll");
ghc_test!(ghc_cgrun032, "ghc_cgrun032.mll");
ghc_test!(ghc_cgrun033, "ghc_cgrun033.mll");
ghc_test!(ghc_cgrun034, "ghc_cgrun034.mll");
ghc_test!(ghc_cgrun035, "ghc_cgrun035.mll");
ghc_test!(ghc_cgrun036, "ghc_cgrun036.mll");
ghc_test!(ghc_cgrun037, "ghc_cgrun037.mll");
ghc_test!(ghc_cgrun038, "ghc_cgrun038.mll");
ghc_test!(ghc_cgrun039, "ghc_cgrun039.mll");
ghc_test!(ghc_cgrun040, "ghc_cgrun040.mll");
ghc_test!(ghc_cgrun041, "ghc_cgrun041.mll");
ghc_test!(ghc_cgrun042, "ghc_cgrun042.mll");
ghc_test!(ghc_cgrun043, "ghc_cgrun043.mll");
ghc_test!(ghc_cgrun044, "ghc_cgrun044.mll");
ghc_test!(ghc_cgrun045, "ghc_cgrun045.mll");
ghc_test!(ghc_cgrun046, "ghc_cgrun046.mll");
ghc_test!(ghc_cgrun047, "ghc_cgrun047.mll");
ghc_test!(ghc_cgrun048, "ghc_cgrun048.mll");
ghc_test!(ghc_cgrun049, "ghc_cgrun049.mll");
ghc_test!(ghc_cgrun050, "ghc_cgrun050.mll");
ghc_test!(ghc_cgrun051, "ghc_cgrun051.mll");
ghc_test!(ghc_cgrun052, "ghc_cgrun052.mll");
ghc_test!(ghc_cgrun053, "ghc_cgrun053.mll");
ghc_test!(ghc_cgrun055, "ghc_cgrun055.mll");
ghc_test!(ghc_cgrun056, "ghc_cgrun056.mll");
ghc_test!(ghc_cgrun057, "ghc_cgrun057.mll");
ghc_test!(ghc_cgrun059, "ghc_cgrun059.mll");
ghc_test!(ghc_cgrun060, "ghc_cgrun060.mll");
ghc_test!(ghc_cgrun061, "ghc_cgrun061.mll");
ghc_test!(ghc_cgrun062, "ghc_cgrun062.mll");
ghc_test!(ghc_cgrun064, "ghc_cgrun064.mll");
ghc_test!(ghc_cgrun065, "ghc_cgrun065.mll");
ghc_test!(ghc_cgrun066, "ghc_cgrun066.mll");
ghc_test!(ghc_cgrun067, "ghc_cgrun067.mll");
ghc_test!(ghc_cgrun068, "ghc_cgrun068.mll");
ghc_test!(ghc_cgrun069, "ghc_cgrun069.mll");
ghc_test!(ghc_tc001, "ghc_tc001.mll");
ghc_test!(ghc_tc002, "ghc_tc002.mll");
ghc_test!(ghc_tc003, "ghc_tc003.mll");
ghc_test!(ghc_tc004, "ghc_tc004.mll");
ghc_test!(ghc_tc005, "ghc_tc005.mll");
ghc_test!(ghc_tc006, "ghc_tc006.mll");
ghc_test!(ghc_tc007, "ghc_tc007.mll");
ghc_test!(ghc_tc008, "ghc_tc008.mll");
ghc_test!(ghc_tc009, "ghc_tc009.mll");
ghc_test!(ghc_tc010, "ghc_tc010.mll");
ghc_test!(ghc_tc011, "ghc_tc011.mll");
ghc_test!(ghc_tc012, "ghc_tc012.mll");
ghc_test!(ghc_ds001, "ghc_ds001.mll");
ghc_test!(ghc_ds002, "ghc_ds002.mll");
ghc_test!(ghc_ds003, "ghc_ds003.mll");
ghc_test!(ghc_ds004, "ghc_ds004.mll");
ghc_test!(ghc_ds005, "ghc_ds005.mll");
ghc_test!(ghc_ds006, "ghc_ds006.mll");
ghc_test!(ghc_ds007, "ghc_ds007.mll");
ghc_test!(ghc_ds008, "ghc_ds008.mll");
ghc_test!(ghc_ds009, "ghc_ds009.mll");
ghc_test!(ghc_ds010, "ghc_ds010.mll");
ghc_test!(ghc_ds011, "ghc_ds011.mll");
ghc_test!(ghc_ds012, "ghc_ds012.mll");
ghc_test!(ghc_ds013, "ghc_ds013.mll");
ghc_test!(ghc_ds014, "ghc_ds014.mll");
ghc_test!(ghc_regr001, "ghc_regr001.mll");
ghc_test!(ghc_regr002, "ghc_regr002.mll");
ghc_test!(ghc_regr003, "ghc_regr003.mll");
ghc_test!(ghc_regr004, "ghc_regr004.mll");
ghc_test!(ghc_regr005, "ghc_regr005.mll");
ghc_test!(ghc_regr006, "ghc_regr006.mll");
ghc_test!(ghc_regr007, "ghc_regr007.mll");
ghc_test!(ghc_regr008, "ghc_regr008.mll");
ghc_test!(ghc_regr009, "ghc_regr009.mll");
ghc_test!(ghc_regr010, "ghc_regr010.mll");
ghc_test!(ghc_regr011, "ghc_regr011.mll");
ghc_test!(ghc_regr012, "ghc_regr012.mll");
ghc_test!(ghc_regr013, "ghc_regr013.mll");
ghc_test!(ghc_regr014, "ghc_regr014.mll");
ghc_test!(ghc_regr015, "ghc_regr015.mll");
ghc_test!(ghc_regr016, "ghc_regr016.mll");
ghc_test!(ghc_regr017, "ghc_regr017.mll");
ghc_test!(ghc_regr018, "ghc_regr018.mll");
ghc_test!(ghc_regr019, "ghc_regr019.mll");
ghc_test!(ghc_regr020, "ghc_regr020.mll");

// Library module tests (need lib/ search path)
mll_lib_test!(lib_lstring, "lib_lstring.mll");
mll_lib_test!(lib_data_map_idiom, "lib_data_map_idiom.mll");
// GHC-parity string escape decoding on the lexer side: shorthand \a \b \f \v,
// decimal/octal/hex numeric escapes with maximal munch (the \05-is-one-byte
// fix), named control escapes (\SOH..\US, \SP, \DEL), the \& empty separator,
// and string gaps — asserted against the byte values GHC would produce, plus
// read . show == id for the byte escapes.
mll_lib_test!(string_escapes, "string_escapes.mll");
mll_lib_test!(error_forces_message, "error_forces_message.mll");
mll_lib_test!(lib_lbit, "lib_lbit.mll");
mll_lib_test!(lbit_64bit_boundary, "lbit_64bit_boundary.mll");
mll_lib_test!(lbit_strict_primitive_arg, "lbit_strict_primitive_arg.mll");
mll_lib_test!(bytestring_u64_sign_bit, "bytestring_u64_sign_bit.mll");
mll_lib_test!(lib_lmath, "lib_lmath.mll");
mll_lib_test!(lib_json, "lib_json.mll");
mll_lib_test!(json_codec, "json_codec.mll");
mll_lib_test!(integer_json, "integer_json.mll");
mll_lib_test!(caf_forward_reference, "caf_forward_reference.mll");
mll_lib_test!(derive_fromjson, "derive_fromjson.mll");
mll_lib_test!(derive_tojson, "derive_tojson.mll");
mll_lib_test!(derive_generic, "derive_generic.mll");
mll_lib_test!(generic_deferred_equalities, "generic_deferred_equalities.mll");
mll_lib_test!(gadt_syntax_generic_json, "gadt_syntax_generic_json.mll");
mll_lib_test!(generic_json, "generic_json.mll");
mll_lib_test!(generic_json_many, "generic_json_many.mll");
mll_lib_test!(generic_json_decode, "generic_json_decode.mll");
mll_lib_test!(generic_as_rename, "generic_as_rename.mll");
mll_lib_test!(constructor_as_rename, "constructor_as_rename.mll");
mll_lib_test!(lib_regex, "lib_regex.mll");
mll_lib_test!(lib_los, "lib_los.mll");
mll_lib_test!(lib_data_list, "lib_data_list.mll");
// W93: a GHC-named library module exports what GHC's module exports; one
// case per module pins the functions' results against GHC, and the last
// one their stack use on 10^5 elements.
mll_lib_test!(ghc_exports_prelude, "ghc_exports_prelude.mll");
mll_lib_test!(ghc_exports_data_list, "ghc_exports_data_list.mll");
mll_lib_test!(ghc_exports_data_maybe, "ghc_exports_data_maybe.mll");
mll_lib_test!(ghc_exports_data_foldable, "ghc_exports_data_foldable.mll");
mll_lib_test!(ghc_exports_data_traversable, "ghc_exports_data_traversable.mll");
mll_lib_test!(ghc_exports_control_monad, "ghc_exports_control_monad.mll");
mll_lib_test!(ghc_exports_data_ioref, "ghc_exports_data_ioref.mll");
mll_lib_test!(ghc_exports_data_map, "ghc_exports_data_map.mll");
mll_lib_test!(ghc_exports_data_set, "ghc_exports_data_set.mll");
mll_lib_test!(ghc_exports_deep, "ghc_exports_deep.mll");
mll_lib_test!(import_reexport_beside_list, "import_reexport_beside_list.mll");
mll_lib_test!(lib_data_maybe, "lib_data_maybe.mll");
mll_lib_test!(lib_data_map, "lib_data_map.mll");
// F19: void/join are Monad-polymorphic; guard documented list-only.
mll_lib_test!(control_monad_poly, "control_monad_poly.mll");
mll_lib_test!(lib_data_foldable, "lib_data_foldable.mll");
// FFI marshalling probed with CONSTRUCTED values (ranges, map/filter, `<>`,
// JSON decoding, computed Just/Nothing) — literals are already native Lua
// values and hide marshalling bugs.
mll_lib_test!(ffi_constructed_values, "ffi_constructed_values.mll");
// LIOLinear: the linear (%1) file-handle API — open, thread writes, close.
// The rejection side (leak / use-after-close) is in the
// linear_rejects_liolinear_* tests below.
mll_lib_test!(lib_liolinear, "lib_liolinear.mll");
// A20: Data.Set + Data.Map ordered enumeration and additions.
mll_lib_test!(lib_data_set, "lib_data_set.mll");
// W24 (H2, H3): HashMap keys encoded by the key type's Hashable evidence in
// every body, so dictionary-form and specialized bodies share one map.
mll_lib_test!(hashmap_dict_form_writer, "hashmap_dict_form_writer.mll");
mll_lib_test!(hashmap_dict_form_reader, "hashmap_dict_form_reader.mll");
mll_lib_test!(hashmap_dict_form_body, "hashmap_dict_form_body.mll");
mll_lib_test!(hashset_dict_form, "hashset_dict_form.mll");
mll_test!(hashmap_dict_form_builtins, "hashmap_dict_form_builtins.mll");
mll_lib_test!(nan_map_keys, "nan_map_keys.mll");
// W64 (H8): Eq and Ord of Map and Set are containers' instances, in
// specialized bodies and through dictionaries.
mll_lib_test!(map_set_eq_ord, "map_set_eq_ord.mll");
// W96 (Q29, Q177, Q176): the classes have GHC's method sets, defaults and
// minimal definitions, and the library's types GHC's instances.
mll_lib_test!(foldable_class_methods, "foldable_class_methods.mll");
mll_lib_test!(foldable_methods_dictionary_world, "foldable_methods_dictionary_world.mll");
mll_lib_test!(map_set_class_instances, "map_set_class_instances.mll");
mll_lib_test!(tuple_class_instances, "tuple_class_instances.mll");
mll_test!(semigroup_monoid_base_instances, "semigroup_monoid_base_instances.mll");
mll_test!(functor_traversable_class_methods, "functor_traversable_class_methods.mll");
mll_test!(read_ordering_unit, "read_ordering_unit.mll");
mll_test!(instance_method_variable_names, "instance_method_variable_names.mll");
mll_lib_test!(foldable_short_circuit, "foldable_short_circuit.mll");
// The dead-code pass reads a local binder named like a Prelude function
// as the local (codegen_shape::a_local_binder_keeps_no_prelude_function_alive).
mll_test!(local_binder_named_like_prelude_function, "local_binder_named_like_prelude_function.mll");
// C6: type signatures on where/let/do-let bindings.
mll_test!(local_signatures, "local_signatures.mll");
// Q23 / Q138 / Q122: a local declaration group is checked in dependency
// order and generalized as GHC does with MonoLocalBinds; a local binding
// may be class-polymorphic (inferred, or by a signature with a context);
// a local signature's constraints are reduced through the instances.
mll_test!(local_dependency_groups, "local_dependency_groups.mll");
mll_test!(local_class_polymorphism, "local_class_polymorphism.mll");
mll_test!(local_signature_applied_types, "local_signature_applied_types.mll");
// Fixes found by the differential program corpus (tests/programs).
mll_test!(program_corpus_regressions, "program_corpus_regressions.mll");

/// Mirror of `ghc_oracle_registry_is_complete` for the runnable-case lists:
/// every .mll file under tests/cases/ must be registered via `mll_test!` or
/// `mll_lib_test!`, and every .mll under tests/ghc/ via `ghc_test!` — so a
/// case file can never sit on disk silently unexecuted. (tests/programs/ is
/// not listed here: the program corpus admits no exclusions, so the oracle
/// registry test already forces every file there to be goldened and run.)
/// The lists are macro
/// invocations with no runtime index, so this test recovers the registered
/// set from this module's own source text (the invocations have a rigid
/// one-per-line shape) and diffs it against the files on disk.
#[test]
fn mll_case_registry_is_complete() {
    use std::collections::BTreeSet;

    // Helper MODULES, not test programs: they have no `main` and exist only
    // to be imported by registered cases (diamond_import.mll, export_module.mll,
    // import_hiding.mll, fixity_import.mll, qualified_import_instances.mll,
    // and the module-visibility / imported-fixity compile-error tests).
    // Legitimately unregistered.
    const HELPER_MODULES: &[&str] = &[
        "DiamondLeaf.mll",
        "DiamondMid.mll",
        "DiamondShared.mll",
        "DiamondWest.mll",
        "DiamondEast.mll",
        "ExportHelper.mll",
        "FixityOps.mll",
        "QualShapes.mll",
        "OpQualDefs.mll",
        "MergeNames.mll",
        "OpsExports.mll",
        "AliasCtor.mll",
        "DupConEast.mll",
        "DupConWest.mll",
        "EntConA.mll",
        "EntConB.mll",
        "EntClassA.mll",
        "EntClassB.mll",
        "EntFieldA.mll",
        "EntFieldB.mll",
        "EntListA.mll",
        "EntListB.mll",
        "EntWireA.mll",
        "EntWireB.mll",
        "DualForms.mll",
        "ReexInner.mll",
        "ReexJson.mll",
        "ReexUmbrella.mll",
        "ReexGate.mll",
        "ReexSelf.mll",
        "ReexOuter.mll",
        "ReexAlias.mll",
        "ReexQual.mll",
        "ItemDefs.mll",
        "ItemPass.mll",
        "PrivateHelperLib.mll",
        "ScopeInner.mll",
        "ScopeLeak.mll",
        "ScopeMid.mll",
        "ScopeLeft.mll",
        "ScopeRight.mll",
        "ScopeTake.mll",
        "ScopeCfgA.mll",
        "ScopeCfgB.mll",
        "ScopeStack.mll",
        "ScopeHostLib.mll",
        "DesugarOwn.mll",
        "NamesA.mll",
        "NamesA_b.mll",
        "FixityInner.mll",
        "FixityOuter.mll",
        "FixityPrivate.mll",
        "FixityListed.mll",
        "FixityHidden.mll",
        "FixityQual.mll",
        "QualOps.mll",
        "FixityClass.mll",
        "FixityUmbrella.mll",
        "FixityByName.mll",
        "FixityPow.mll",
        "FixityTypeOps.mll",
        "ConOpDefs.mll",
        "RecDefs.mll",
        "EmptyDefs.mll",
        "SlashOps.mll",
        "OwnNameDefs.mll",
    ];

    let source = std::fs::read_to_string("tests/run_mll/registration.rs")
        .expect("tests/run_mll/registration.rs is readable");
    let registered_by = |macro_name: &str| -> BTreeSet<String> {
        source
            .lines()
            .filter_map(|line| {
                let rest = line.trim().strip_prefix(macro_name)?.strip_prefix("!(")?;
                let (_, file_part) = rest.split_once('"')?;
                let (file, _) = file_part.split_once('"')?;
                Some(file.to_string())
            })
            .collect()
    };

    let list_mll_files = |dir: &str| -> BTreeSet<String> {
        std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("cannot read {dir}: {e}"))
            .map(|e| e.expect("readable dir entry").file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".mll"))
            .collect()
    };

    let mut cases_registered = registered_by("mll_test");
    cases_registered.extend(registered_by("mll_lib_test"));
    let ghc_registered = registered_by("ghc_test");

    for (dir, registered) in [
        ("tests/cases", &cases_registered),
        ("tests/ghc", &ghc_registered),
    ] {
        let on_disk = list_mll_files(dir);
        let allowlisted: BTreeSet<String> = if dir == "tests/cases" {
            HELPER_MODULES.iter().map(|s| s.to_string()).collect()
        } else {
            BTreeSet::new()
        };
        let unregistered: Vec<_> = on_disk
            .iter()
            .filter(|f| !registered.contains(*f) && !allowlisted.contains(*f))
            .collect();
        assert!(
            unregistered.is_empty(),
            "case files in {dir}/ that no mll_test!/mll_lib_test!/ghc_test! \
             registration runs (add them to the lists in \
             tests/run_mll/registration.rs, or to HELPER_MODULES if they are \
             import-only helper modules): {unregistered:?}"
        );
        let missing: Vec<_> = registered.iter().filter(|f| !on_disk.contains(*f)).collect();
        assert!(
            missing.is_empty(),
            "registered cases without a file in {dir}/: {missing:?}"
        );
        // Keep the allowlist honest: an allowlisted helper must exist and
        // must not ALSO be registered (that would make the allowlist stale).
        for helper in &allowlisted {
            assert!(
                on_disk.contains(helper),
                "HELPER_MODULES entry {helper} does not exist in {dir}/"
            );
            assert!(
                !registered.contains(helper),
                "HELPER_MODULES entry {helper} is registered — remove it from \
                 the allowlist"
            );
        }
    }
}

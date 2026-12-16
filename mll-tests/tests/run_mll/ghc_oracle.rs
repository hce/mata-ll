//! The GHC differential oracle: byte-compares each case's output against
//! pinned real-GHC goldens (see the design comment below).

use super::*;

// ========================= GHC differential oracle =========================
//
// The parity suite used to assert what the author believed GHC does; the
// oracle replaces belief with measurement. For every eligible case in
// tests/cases/, tests/ghc/ and tests/programs/, mll-tests/regenerate-ghc-goldens.sh
// runs a mechanical GHC twin of the .mll source (real GHC via runghc, shared
// shim tests/ghc-golden/MllShim.hs) and pins its stdout as
// tests/ghc-golden/{cases,ghc,programs}/<name>.stdout. The goldens are
// committed, so these tests never need GHC: each one compiles the .mll with
// mllc, runs it under mlua with `print`/`io.write` captured, and
// byte-compares the output against GHC's.
//
// tests/programs/ is the differential program corpus (tests/programs/README.md):
// whole programs in the twinnable subset rather than feature probes. It has
// no exclusions by construction — the registry test below insists on that —
// so every file there is goldened, registered and run; it is not listed a
// second time in registration.rs.
//
// Known divergences are pinned, not hidden: if mata-ll's output for a case
// is KNOWN to differ from GHC's, the exact current mata-ll output lives in
// tests/ghc-golden/divergent/{cases,ghc}/<name>.stdout and the difference is
// documented in tests/ghc-golden/DIVERGENCES.md. For such a case the test
// asserts that (a) mata-ll still produces exactly the pinned divergent
// output, and (b) the divergence is still real (pinned != golden) — so a fix
// or a drift both fail loudly, and the divergence list can never go stale.

/// Lua prologue that redirects `print` and `io.write` into a table of
/// output fragments, returning that table. Mirrors Lua's own conversions
/// (tostring; print joins with "\t" and appends "\n").
const ORACLE_CAPTURE_PRELUDE: &str = r##"
local out = {}
local tostring, select = tostring, select
print = function(...)
    local n = select("#", ...)
    for i = 1, n do
        if i > 1 then out[#out + 1] = "\t" end
        out[#out + 1] = tostring(select(i, ...))
    end
    out[#out + 1] = "\n"
end
io.write = function(...)
    local n = select("#", ...)
    for i = 1, n do out[#out + 1] = tostring(select(i, ...)) end
end
return out
"##;

/// Compile `tests/<sub>/<file>` and run it under mlua, returning everything
/// the program wrote to stdout (via putStr/putStrLn/print).
fn run_mll_capture_stdout(sub: &str, file: &str) -> Vec<u8> {
    let path = Path::new("tests").join(sub).join(file);
    // On the compiler's calibrated stack (with_compiler_stack), compiling
    // with mllc::compile directly — the harness `compile` wrapper would
    // spawn a second calibrated-stack thread inside this one.
    with_compiler_stack(|| {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));

        let source_dir = path.parent().unwrap_or(Path::new("."));
        let lib_path = Path::new("../lib");
        let lua_code = match mllc::compile(&source, source_dir, &[lib_path]) {
            Ok(r) => r.lua_code,
            Err(e) => panic!("{}: compilation failed:\n{}", path.display(), e),
        };

        let lua = mlua::Lua::new();
        let captured: mlua::Table = lua
            .load(ORACLE_CAPTURE_PRELUDE)
            .set_name("oracle capture prelude")
            .eval()
            .expect("capture prelude runs");
        match lua.load(&lua_code).set_name(path.to_str().unwrap()).exec() {
            Ok(()) => {}
            Err(e) => panic!("{}: runtime error:\n{}", path.display(), e),
        }
        let mut out = Vec::new();
        for frag in captured.sequence_values::<mlua::LuaString>() {
            out.extend_from_slice(&frag.expect("output fragment").as_bytes());
        }
        out
    })
}

/// Compare one case's mata-ll output against the pinned GHC golden (or, for
/// a recorded divergence, against the pinned divergent output).
fn ghc_oracle_case(sub: &str, file: &str) {
    let stem = file.strip_suffix(".mll").expect("oracle cases are .mll files");
    let golden_path = format!("tests/ghc-golden/{sub}/{stem}.stdout");
    let divergent_path = format!("tests/ghc-golden/divergent/{sub}/{stem}.stdout");

    let golden = std::fs::read(&golden_path).unwrap_or_else(|e| {
        panic!(
            "missing GHC golden {golden_path}: {e}\n\
             (re-pin with mll-tests/regenerate-ghc-goldens.sh on a machine with GHC)"
        )
    });
    let actual = run_mll_capture_stdout(sub, file);

    match std::fs::read(&divergent_path) {
        Ok(pinned) => {
            // Recorded divergence: mata-ll must still produce exactly the
            // pinned output, and it must still differ from GHC's.
            assert!(
                actual != golden,
                "{sub}/{file}: recorded divergence has RESOLVED — mata-ll now \
                 matches the GHC golden. Delete {divergent_path} and its entry \
                 in tests/ghc-golden/DIVERGENCES.md."
            );
            assert!(
                actual == pinned,
                "{sub}/{file}: divergent output drifted from its pinned record\n\
                 --- pinned mata-ll output ({divergent_path}):\n{}\n\
                 --- current mata-ll output:\n{}\n\
                 --- GHC golden ({golden_path}):\n{}",
                String::from_utf8_lossy(&pinned),
                String::from_utf8_lossy(&actual),
                String::from_utf8_lossy(&golden),
            );
        }
        Err(_) => {
            assert!(
                actual == golden,
                "{sub}/{file}: mata-ll output diverges from GHC\n\
                 --- GHC golden ({golden_path}):\n{}\n\
                 --- mata-ll:\n{}\n\
                 If this divergence is intended to stay, pin it: write the \
                 mata-ll output to {divergent_path} and document it in \
                 tests/ghc-golden/DIVERGENCES.md.",
                String::from_utf8_lossy(&golden),
                String::from_utf8_lossy(&actual),
            );
        }
    }
}

/// The full oracle corpus, defined once (tests/cases, tests/ghc, and the
/// program corpus tests/programs under the ghc_oracle_prog_ prefix). `for_each_ghc_oracle_case!` passes
/// the list to a callback macro: `gen_ghc_oracle_tests` emits one #[test]
/// per case, `gen_ghc_oracle_index` emits the runtime index the registry
/// test checks against the files on disk.
macro_rules! gen_ghc_oracle_tests {
    ($(($name:ident, $sub:literal, $file:literal)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                ghc_oracle_case($sub, $file);
            }
        )*
    };
}

macro_rules! gen_ghc_oracle_index {
    ($(($name:ident, $sub:literal, $file:literal)),* $(,)?) => {
        static GHC_ORACLE_CASES: &[(&str, &str)] = &[$(($sub, $file)),*];
    };
}

macro_rules! for_each_ghc_oracle_case {
    ($cb:ident) => {
        $cb! {
        (ghc_oracle_action_result_whnf, "cases", "action_result_whnf.mll"),
        (ghc_oracle_as_patterns, "cases", "as_patterns.mll"),
        (ghc_oracle_basics, "cases", "basics.mll"),
        (ghc_oracle_bind_first_class, "cases", "bind_first_class.mll"),
        (ghc_oracle_block_closers, "cases", "block_closers.mll"),
        (ghc_oracle_case_guards, "cases", "case_guards.mll"),
        (ghc_oracle_case_in_do_let, "cases", "case_in_do_let.mll"),
        (ghc_oracle_case_pure_bottom, "cases", "case_pure_bottom.mll"),
        (ghc_oracle_clause_local_scope, "cases", "clause_local_scope.mll"),
        (ghc_oracle_compose_non_strict, "cases", "compose_non_strict.mll"),
        (ghc_oracle_section_operand_shared, "cases", "section_operand_shared.mll"),
        (ghc_oracle_curried_lambda_arity, "cases", "curried_lambda_arity.mll"),
        (ghc_oracle_over_application_arity, "cases", "over_application_arity.mll"),
        (ghc_oracle_fuzz_backend_regressions, "cases", "fuzz_backend_regressions.mll"),
        (ghc_oracle_do_pattern_binds, "cases", "do_pattern_binds.mll"),
        (ghc_oracle_let_pattern_params, "cases", "let_pattern_params.mll"),
        (ghc_oracle_ord_structural, "cases", "ord_structural.mll"),
        (ghc_oracle_foldable_generic, "cases", "foldable_generic.mll"),
        (ghc_oracle_where_polymorphism, "cases", "where_polymorphism.mll"),
        (ghc_oracle_ioref_basic, "cases", "ioref_basic.mll"),
        (ghc_oracle_ioref_laziness, "cases", "ioref_laziness.mll"),
        (ghc_oracle_runtime_callback_arity, "cases", "runtime_callback_arity.mll"),
        (ghc_oracle_library_traversals_deep, "cases", "library_traversals_deep.mll"),
        (ghc_oracle_library_traversals_lazy, "cases", "library_traversals_lazy.mll"),
        (ghc_oracle_let_seq_pure_function, "cases", "let_seq_pure_function.mll"),
        (ghc_oracle_integer_smallpath_bounds, "cases", "integer_smallpath_bounds.mll"),
        (ghc_oracle_integer_bigdiv, "cases", "integer_bigdiv.mll"),
        (ghc_oracle_integer_to_number_rounding, "cases", "integer_to_number_rounding.mll"),
        (ghc_oracle_integer_show_subtype, "cases", "integer_show_subtype.mll"),
        (ghc_oracle_list_fusion_inline, "cases", "list_fusion_inline.mll"),
        (ghc_oracle_list_fusion_foldl_consumer, "cases", "list_fusion_foldl_consumer.mll"),
        (ghc_oracle_inline_shadowed_free_var, "cases", "inline_shadowed_free_var.mll"),
        (ghc_oracle_exact_let_eager, "cases", "exact_let_eager.mll"),
        (ghc_oracle_lit_pat_native_eq, "cases", "lit_pat_native_eq.mll"),
        (ghc_oracle_lit_pat_typed_eq, "cases", "lit_pat_typed_eq.mll"),
        (ghc_oracle_lit_pat_int_bounds, "cases", "lit_pat_int_bounds.mll"),
        (ghc_oracle_lit_pat_int_bounds_wrap, "cases", "lit_pat_int_bounds_wrap.mll"),
        (ghc_oracle_partial_app_uncovered_param, "cases", "partial_app_uncovered_param.mll"),
        (ghc_oracle_mconcat_method, "cases", "mconcat_method.mll"),
        (ghc_oracle_list_pipeline_fused, "cases", "list_pipeline_fused.mll"),
        (ghc_oracle_list_fusion_growth, "cases", "list_fusion_growth.mll"),
        (ghc_oracle_fuse_take_budget_first, "cases", "fuse_take_budget_first.mll"),
        (ghc_oracle_list_primitives_force_like_ghc, "cases", "list_primitives_force_like_ghc.mll"),
        (ghc_oracle_lazy_generics_parity, "cases", "lazy_generics_parity.mll"),
        (ghc_oracle_program_corpus_regressions, "cases", "program_corpus_regressions.mll"),
        // Excluded as un-twinnable while mata-ll had no Integer; the case
        // (and fromInteger) became GHC-true when Integer arrived, and the
        // A8 doc sweep caught the stale exclusion.
        (ghc_oracle_num_user_instance, "cases", "num_user_instance.mll"),
        (ghc_oracle_data_types, "cases", "data_types.mll"),
        (ghc_oracle_exponent_op, "cases", "exponent_op.mll"),
        (ghc_oracle_integer_bignum, "cases", "integer_bignum.mll"),
        (ghc_oracle_big_lit_guards, "cases", "big_lit_guards.mll"),
        (ghc_oracle_big_lit_guard_only, "cases", "big_lit_guard_only.mll"),
        (ghc_oracle_datakinds, "cases", "datakinds.mll"),
        (ghc_oracle_default_methods, "cases", "default_methods.mll"),
        (ghc_oracle_default_methods_ops, "cases", "default_methods_ops.mll"),
        (ghc_oracle_demand_analysis, "cases", "demand_analysis.mll"),
        (ghc_oracle_derive_enum, "cases", "derive_enum.mll"),
        (ghc_oracle_derive_eq, "cases", "derive_eq.mll"),
        (ghc_oracle_derive_functor, "cases", "derive_functor.mll"),
        (ghc_oracle_derive_functor_nested, "cases", "derive_functor_nested.mll"),
        (ghc_oracle_derive_ord, "cases", "derive_ord.mll"),
        (ghc_oracle_derive_ord_large_enum, "cases", "derive_ord_large_enum.mll"),
        (ghc_oracle_derive_ord_large_sum, "cases", "derive_ord_large_sum.mll"),
        (ghc_oracle_ord_max_min, "cases", "ord_max_min.mll"),
        (ghc_oracle_ord_method_calls, "cases", "ord_method_calls.mll"),
        (ghc_oracle_ord_partial_order_nan, "cases", "ord_partial_order_nan.mll"),
        (ghc_oracle_ord_partial_order_shapes, "cases", "ord_partial_order_shapes.mll"),
        (ghc_oracle_action_value_bindings, "cases", "action_value_bindings.mll"),
        (ghc_oracle_action_value_positions, "cases", "action_value_positions.mll"),
        (ghc_oracle_try_catch_first_class, "cases", "try_catch_first_class.mll"),
        (ghc_oracle_infix_application, "cases", "infix_application.mll"),
        (ghc_oracle_quot_rem_fixity, "cases", "quot_rem_fixity.mll"),
        (ghc_oracle_dollar_stays_lazy, "cases", "dollar_stays_lazy.mll"),
        (ghc_oracle_guarded_clause_scope, "cases", "guarded_clause_scope.mll"),
        (ghc_oracle_local_shadows_specials, "cases", "local_shadows_specials.mll"),
        (ghc_oracle_backtick_local_operators, "cases", "backtick_local_operators.mll"),
        (ghc_oracle_first_class_operators, "cases", "first_class_operators.mll"),
        (ghc_oracle_inline_no_capture, "cases", "inline_no_capture.mll"),
        (ghc_oracle_demand_shadowing, "cases", "demand_shadowing.mll"),
        (ghc_oracle_shadowed_demand_rows, "cases", "shadowed_demand_rows.mll"),
        (ghc_oracle_shadow_concrete_binders, "cases", "shadow_concrete_binders.mll"),
        (ghc_oracle_shadow_lazy_outer, "cases", "shadow_lazy_outer.mll"),
        (ghc_oracle_where_after_patterns, "cases", "where_after_patterns.mll"),
        (ghc_oracle_first_clause_column_order, "cases", "first_clause_column_order.mll"),
        (ghc_oracle_pattern_forces_without_tests, "cases", "pattern_forces_without_tests.mll"),
        (ghc_oracle_upvalue_budget, "cases", "upvalue_budget.mll"),
        (ghc_oracle_upvalue_budget_shared, "cases", "upvalue_budget_shared.mll"),
        (ghc_oracle_upvalue_budget_past_hosts, "cases", "upvalue_budget_past_hosts.mll"),
        (ghc_oracle_upvalue_budget_spilled, "cases", "upvalue_budget_spilled.mll"),
        (ghc_oracle_eta_where_value, "cases", "eta_where_value.mll"),
        (ghc_oracle_partial_application_rows, "cases", "partial_application_rows.mll"),
        (ghc_oracle_seq_action_value, "cases", "seq_action_value.mll"),
        (ghc_oracle_record_update_lazy, "cases", "record_update_lazy.mll"),
        (ghc_oracle_record_update_call_sites, "cases", "record_update_call_sites.mll"),
        (ghc_oracle_where_local_no_leak, "cases", "where_local_no_leak.mll"),
        (ghc_oracle_caf_trap_lazy, "cases", "caf_trap_lazy.mll"),
        (ghc_oracle_const_propagation, "cases", "const_propagation.mll"),
        (ghc_oracle_case_irrefutable_lazy, "cases", "case_irrefutable_lazy.mll"),
        (ghc_oracle_wrapper_splice, "cases", "wrapper_splice.mll"),
        (ghc_oracle_tuple_instance, "cases", "tuple_instance.mll"),
        (ghc_oracle_functor_forward_ref, "cases", "functor_forward_ref.mll"),
        (ghc_oracle_gadt_exhaustive_rigid, "cases", "gadt_exhaustive_rigid.mll"),
        (ghc_oracle_gadt_unnamed_universal, "cases", "gadt_unnamed_universal.mll"),
        (ghc_oracle_gadt_clause_refinement_local, "cases", "gadt_clause_refinement_local.mll"),
        (ghc_oracle_gadt_clause_refinement_dict, "cases", "gadt_clause_refinement_dict.mll"),
        (ghc_oracle_gadt_constructor_context, "cases", "gadt_constructor_context.mll"),
        (ghc_oracle_gadt_refinement_given, "cases", "gadt_refinement_given.mll"),
        (ghc_oracle_gadt_late_class_constraint, "cases", "gadt_late_class_constraint.mll"),
        (ghc_oracle_radix_literals, "cases", "radix_literals.mll"),
        (ghc_oracle_dot_spacing, "cases", "dot_spacing.mll"),
        (ghc_oracle_infix_method_defs, "cases", "infix_method_defs.mll"),
        (ghc_oracle_import_operator_list, "cases", "import_operator_list.mll"),
        (ghc_oracle_newtype_nextline_brace, "cases", "newtype_nextline_brace.mll"),
        (ghc_oracle_block_comment_layout, "cases", "block_comment_layout.mll"),
        (ghc_oracle_guard_qualifier_lists, "cases", "guard_qualifier_lists.mll"),
        (ghc_oracle_where_tuple_binding, "cases", "where_tuple_binding.mll"),
        (ghc_oracle_declaration_boundaries, "cases", "declaration_boundaries.mll"),
        (ghc_oracle_private_helper_names, "cases", "private_helper_names.mll"),
        (ghc_oracle_scope_root_shadows_import, "cases", "scope_root_shadows_import.mll"),
        (ghc_oracle_scope_same_name_imports, "cases", "scope_same_name_imports.mll"),
        (ghc_oracle_scope_import_lists, "cases", "scope_import_lists.mll"),
        (ghc_oracle_scope_import_lists_swapped, "cases", "scope_import_lists_swapped.mll"),
        (ghc_oracle_scope_alias_surface, "cases", "scope_alias_surface.mll"),
        (ghc_oracle_list_item_forms, "cases", "list_item_forms.mll"),
        (ghc_oracle_scope_prelude_names, "cases", "scope_prelude_names.mll"),
        (ghc_oracle_scope_local_names, "cases", "scope_local_names.mll"),
        (ghc_oracle_scope_same_type_name_imports, "cases", "scope_same_type_name_imports.mll"),
        (ghc_oracle_scope_own_type_names, "cases", "scope_own_type_names.mll"),
        (ghc_oracle_scope_list_next_to_alias, "cases", "scope_list_next_to_alias.mll"),
        (ghc_oracle_desugar_own_definitions, "cases", "desugar_own_definitions.mll"),
        (ghc_oracle_desugar_local_binders, "cases", "desugar_local_binders.mll"),
        (ghc_oracle_desugar_imported_names, "cases", "desugar_imported_names.mll"),
        (ghc_oracle_desugar_module_own_names, "cases", "desugar_module_own_names.mll"),
        (ghc_oracle_desugar_qualified_prelude, "cases", "desugar_qualified_prelude.mll"),
        (ghc_oracle_names_local_binders, "cases", "names_local_binders.mll"),
        (ghc_oracle_names_constructors_fields, "cases", "names_constructors_fields.mll"),
        (ghc_oracle_names_generated, "cases", "names_generated.mll"),
        (ghc_oracle_names_operators, "cases", "names_operators.mll"),
        (ghc_oracle_names_modules, "cases", "names_modules.mll"),
        (ghc_oracle_entities_constructors, "cases", "entities_constructors.mll"),
        (ghc_oracle_entities_classes, "cases", "entities_classes.mll"),
        (ghc_oracle_entities_fields, "cases", "entities_fields.mll"),
        (ghc_oracle_entities_prelude_names, "cases", "entities_prelude_names.mll"),
        (ghc_oracle_entities_import_lists, "cases", "entities_import_lists.mll"),
        (ghc_oracle_superclass, "cases", "superclass.mll"),
        (ghc_oracle_fixity_own_operator, "cases", "fixity_own_operator.mll"),
        (ghc_oracle_fixity_not_imported, "cases", "fixity_not_imported.mll"),
        (ghc_oracle_fixity_qualified_only, "cases", "fixity_qualified_only.mll"),
        (ghc_oracle_qualified_lexemes, "cases", "qualified_lexemes.mll"),
        (ghc_oracle_alias_ctor_collision, "cases", "alias_ctor_collision.mll"),
        (ghc_oracle_fixity_local_binders, "cases", "fixity_local_binders.mll"),
        (ghc_oracle_fixity_class_method, "cases", "fixity_class_method.mll"),
        (ghc_oracle_fixity_reexport, "cases", "fixity_reexport.mll"),
        (ghc_oracle_fixity_prelude_spelling, "cases", "fixity_prelude_spelling.mll"),
        (ghc_oracle_fixity_type_operators, "cases", "fixity_type_operators.mll"),
        (ghc_oracle_fixity_table, "cases", "fixity_table.mll"),
        (ghc_oracle_negative_pattern_parens, "cases", "negative_pattern_parens.mll"),
        (ghc_oracle_dash_run_operators, "cases", "dash_run_operators.mll"),
        (ghc_oracle_underscore_names_no_capture, "cases", "underscore_names_no_capture.mll"),
        (ghc_oracle_temp_named_bindings, "cases", "temp_named_bindings.mll"),
        (ghc_oracle_bounded_product, "cases", "bounded_product.mll"),
        (ghc_oracle_bounded_tuple_int, "cases", "bounded_tuple_int.mll"),
        (ghc_oracle_prelude_enum_bounded_instances, "cases", "prelude_enum_bounded_instances.mll"),
        (ghc_oracle_dict_nullary_field_thunk, "cases", "dict_nullary_field_thunk.mll"),
        (ghc_oracle_number_double_invariant, "cases", "number_double_invariant.mll"),
        (ghc_oracle_int_sign_of_zero, "cases", "int_sign_of_zero.mll"),
        (ghc_oracle_number_map_keys, "cases", "number_map_keys.mll"),
        (ghc_oracle_ord_bool, "cases", "ord_bool.mll"),
        (ghc_oracle_num_sign_edges, "cases", "num_sign_edges.mll"),
        (ghc_oracle_diamond_import, "cases", "diamond_import.mll"),
        (ghc_oracle_diamond_instances, "cases", "diamond_instances.mll"),
        (ghc_oracle_exhaustiveness_matrix, "cases", "exhaustiveness_matrix.mll"),
        (ghc_oracle_module_reexport, "cases", "module_reexport.mll"),
        (ghc_oracle_module_reexport_alias, "cases", "module_reexport_alias.mll"),
        (ghc_oracle_module_reexport_chain, "cases", "module_reexport_chain.mll"),
        (ghc_oracle_multi_line_imports, "cases", "multi_line_imports.mll"),
        (ghc_oracle_record_brace_minus, "cases", "record_brace_minus.mll"),
        (ghc_oracle_control_monad_poly, "cases", "control_monad_poly.mll"),
        (ghc_oracle_dict, "cases", "dict.mll"),
        (ghc_oracle_dict_passing_first_class, "cases", "dict_passing_first_class.mll"),
        (ghc_oracle_dict_structural_eq, "cases", "dict_structural_eq.mll"),
        (ghc_oracle_dict_result_position, "cases", "dict_result_position.mll"),
        (ghc_oracle_dict_partial_self, "cases", "dict_partial_self.mll"),
        (ghc_oracle_dict_nullary_method, "cases", "dict_nullary_method.mll"),
        (ghc_oracle_dict_shadowed_callsites, "cases", "dict_shadowed_callsites.mll"),
        (ghc_oracle_dict_mutual_fallback, "cases", "dict_mutual_fallback.mll"),
        (ghc_oracle_spec_limit_wide, "cases", "spec_limit_wide.mll"),
        (ghc_oracle_spec_limit_arity_widening, "cases", "spec_limit_arity_widening.mll"),
        (ghc_oracle_spec_limit_dict_tables, "cases", "spec_limit_dict_tables.mll"),
        (ghc_oracle_spec_limit_thread_elems, "cases", "spec_limit_thread_elems.mll"),
        (ghc_oracle_dict_context_two_vars, "cases", "dict_context_two_vars.mll"),
        (ghc_oracle_eta_padding_consumed, "cases", "eta_padding_consumed.mll"),
        (ghc_oracle_dict_dead_generic, "cases", "dict_dead_generic.mll"),
        (ghc_oracle_dict_two_constraints_one_class, "cases", "dict_two_constraints_one_class.mll"),
        (ghc_oracle_dictform_method_named_binders, "cases", "dictform_method_named_binders.mll"),
        (ghc_oracle_dict_superclass_closure, "cases", "dict_superclass_closure.mll"),
        (ghc_oracle_superclass_structural, "cases", "superclass_structural.mll"),
        (ghc_oracle_method_context, "cases", "method_context.mll"),
        (ghc_oracle_method_context_dict, "cases", "method_context_dict.mll"),
        (ghc_oracle_method_context_flexible, "cases", "method_context_flexible.mll"),
        (ghc_oracle_signature_context_compound, "cases", "signature_context_compound.mll"),
        (ghc_oracle_derived_dictform, "cases", "derived_dictform.mll"),
        (ghc_oracle_derive_functor_shapes, "cases", "derive_functor_shapes.mll"),
        (ghc_oracle_derive_functor_strictness, "cases", "derive_functor_strictness.mll"),
        (ghc_oracle_derived_context_dictform, "cases", "derived_context_dictform.mll"),
        (ghc_oracle_derived_newtype_classes, "cases", "derived_newtype_classes.mll"),
        (ghc_oracle_derived_newtype_strictness, "cases", "derived_newtype_strictness.mll"),
        (ghc_oracle_derived_context_phantom, "cases", "derived_context_phantom.mll"),
        (ghc_oracle_derived_context_written, "cases", "derived_context_written.mll"),
        (ghc_oracle_derived_context_recursive, "cases", "derived_context_recursive.mll"),
        (ghc_oracle_showsprec_precedence, "cases", "showsprec_precedence.mll"),
        (ghc_oracle_type_family_equation_patterns, "cases", "type_family_equation_patterns.mll"),
        (ghc_oracle_type_family_class_constraints, "cases", "type_family_class_constraints.mll"),
        (ghc_oracle_type_family_function_types, "cases", "type_family_function_types.mll"),
        (ghc_oracle_type_family_deferred_equalities, "cases", "type_family_deferred_equalities.mll"),
        (ghc_oracle_monad_bind_result, "cases", "monad_bind_result.mll"),
        (ghc_oracle_action_evaluation, "cases", "action_evaluation.mll"),
        (ghc_oracle_do_binder_scope, "cases", "do_binder_scope.mll"),
        (ghc_oracle_action_run_strictness, "cases", "action_run_strictness.mll"),
        (ghc_oracle_kind_dependency_groups, "cases", "kind_dependency_groups.mll"),
        (ghc_oracle_kind_fixed_by_later_use, "cases", "kind_fixed_by_later_use.mll"),
        (ghc_oracle_derived_strictness_audit, "cases", "derived_strictness_audit.mll"),
        (ghc_oracle_empty_type_derived_methods, "cases", "empty_type_derived_methods.mll"),
        (ghc_oracle_derive_shapes_gadt_recursive, "cases", "derive_shapes_gadt_recursive.mll"),
        (ghc_oracle_derived_applied_context, "cases", "derived_applied_context.mll"),
        (ghc_oracle_instance_context_applied_variable, "cases", "instance_context_applied_variable.mll"),
        (ghc_oracle_instance_context_applied_concrete, "cases", "instance_context_applied_concrete.mll"),
        (ghc_oracle_dict_dispatch_forms, "cases", "dict_dispatch_forms.mll"),
        (ghc_oracle_opfunc_dollar_compose, "cases", "opfunc_dollar_compose.mll"),
        (ghc_oracle_div_exact_and_zero, "cases", "div_exact_and_zero.mll"),
        (ghc_oracle_div_large_exact, "cases", "div_large_exact.mll"),
        (ghc_oracle_div_large_interaction, "cases", "div_large_interaction.mll"),
        (ghc_oracle_div_mod_by_zero_raises, "cases", "div_mod_by_zero_raises.mll"),
        (ghc_oracle_div_mod_fold_runtime, "cases", "div_mod_fold_runtime.mll"),
        (ghc_oracle_div_mod_fold_runtime_agree, "cases", "div_mod_fold_runtime_agree.mll"),
        (ghc_oracle_div_mod_negative_edge, "cases", "div_mod_negative_edge.mll"),
        (ghc_oracle_div_mod_negative_literal_folding, "cases", "div_mod_negative_literal_folding.mll"),
        (ghc_oracle_div_mod_prefix_forms, "cases", "div_mod_prefix_forms.mll"),
        (ghc_oracle_div_mod_small_exact, "cases", "div_mod_small_exact.mll"),
        (ghc_oracle_do_eval_order, "cases", "do_eval_order.mll"),
        (ghc_oracle_do_in_nested_positions, "cases", "do_in_nested_positions.mll"),
        (ghc_oracle_do_let_scoping, "cases", "do_let_scoping.mll"),
        (ghc_oracle_do_let_tuple_group, "cases", "do_let_tuple_group.mll"),
        (ghc_oracle_do_notation, "cases", "do_notation.mll"),
        (ghc_oracle_edge_cases, "cases", "edge_cases.mll"),
        (ghc_oracle_empty_layout_blocks, "cases", "empty_layout_blocks.mll"),
        (ghc_oracle_either_ordering, "cases", "either_ordering.mll"),
        (ghc_oracle_enum_range, "cases", "enum_range.mll"),
        (ghc_oracle_enum_zero_step_range, "cases", "enum_zero_step_range.mll"),
        (ghc_oracle_enum_int_bounds, "cases", "enum_int_bounds.mll"),
        (ghc_oracle_enum_int_bounds_terminate, "cases", "enum_int_bounds_terminate.mll"),
        (ghc_oracle_int_literal_wrap, "cases", "int_literal_wrap.mll"),
        (ghc_oracle_int_literal_wrap_window, "cases", "int_literal_wrap_window.mll"),
        (ghc_oracle_even_odd, "cases", "even_odd.mll"),
        (ghc_oracle_even_odd_64bit, "cases", "even_odd_64bit.mll"),
        (ghc_oracle_exceptions, "cases", "exceptions.mll"),
        (ghc_oracle_existential_constraints, "cases", "existential_constraints.mll"),
        (ghc_oracle_existentials, "cases", "existentials.mll"),
        (ghc_oracle_feature_interactions, "cases", "feature_interactions.mll"),
        (ghc_oracle_first_class_pure_bottom, "cases", "first_class_pure_bottom.mll"),
        (ghc_oracle_fixity_import, "cases", "fixity_import.mll"),
        (ghc_oracle_fizzbuzz, "cases", "fizzbuzz.mll"),
        (ghc_oracle_fmap_pure_bind_chain, "cases", "fmap_pure_bind_chain.mll"),
        (ghc_oracle_foldable, "cases", "foldable.mll"),
        (ghc_oracle_foldable_user_instance, "cases", "foldable_user_instance.mll"),
        (ghc_oracle_functor_applicative, "cases", "functor_applicative.mll"),
        (ghc_oracle_gadt_syntax_derives, "cases", "gadt_syntax_derives.mll"),
        (ghc_oracle_gadts, "cases", "gadts.mll"),
        (ghc_oracle_guard_strict_entry, "cases", "guard_strict_entry.mll"),
        (ghc_oracle_guarded_caf, "cases", "guarded_caf.mll"),
        (ghc_oracle_guards, "cases", "guards.mll"),
        (ghc_oracle_haskell_compat, "cases", "haskell_compat.mll"),
        (ghc_oracle_higher_order, "cases", "higher_order.mll"),
        (ghc_oracle_if_pure_bottom, "cases", "if_pure_bottom.mll"),
        (ghc_oracle_import_hiding, "cases", "import_hiding.mll"),
        (ghc_oracle_infix_def, "cases", "infix_def.mll"),
        (ghc_oracle_instance_context, "cases", "instance_context.mll"),
        (ghc_oracle_instance_context_multi, "cases", "instance_context_multi.mll"),
        (ghc_oracle_instance_context_paren, "cases", "instance_context_paren.mll"),
        (ghc_oracle_instance_context_superclass, "cases", "instance_context_superclass.mll"),
        (ghc_oracle_instance_forward_ref, "cases", "instance_forward_ref.mll"),
        (ghc_oracle_ioloop_box, "cases", "ioloop_box.mll"),
        (ghc_oracle_ioloop_capture, "cases", "ioloop_capture.mll"),
        (ghc_oracle_ioloop_deep, "cases", "ioloop_deep.mll"),
        (ghc_oracle_ioloop_mixed, "cases", "ioloop_mixed.mll"),
        (ghc_oracle_ioloop_seq_parity, "cases", "ioloop_seq_parity.mll"),
        (ghc_oracle_ioloop_rerun, "cases", "ioloop_rerun.mll"),
        (ghc_oracle_integral_semantics, "cases", "integral_semantics.mll"),
        (ghc_oracle_io_actions, "cases", "io_actions.mll"),
        (ghc_oracle_inline_compose_non_strict, "cases", "inline_compose_non_strict.mll"),
        (ghc_oracle_inline_sharing, "cases", "inline_sharing.mll"),
        (ghc_oracle_kinds_hkt, "cases", "kinds_hkt.mll"),
        (ghc_oracle_lambdas, "cases", "lambdas.mll"),
        (ghc_oracle_lazy_cheap_bindings, "cases", "lazy_cheap_bindings.mll"),
        (ghc_oracle_later_clause_force_once, "cases", "later_clause_force_once.mll"),
        (ghc_oracle_lazy_head_projection, "cases", "lazy_head_projection.mll"),
        (ghc_oracle_lazy_index_laziness_contract, "cases", "lazy_index_laziness_contract.mll"),
        (ghc_oracle_lazy_index_thunk_leak, "cases", "lazy_index_thunk_leak.mll"),
        (ghc_oracle_lazy_take_zip, "cases", "lazy_take_zip.mll"),
        (ghc_oracle_let_exprs, "cases", "let_exprs.mll"),
        (ghc_oracle_let_pattern_recursive, "cases", "let_pattern_recursive.mll"),
        (ghc_oracle_let_recursive_groups, "cases", "let_recursive_groups.mll"),
        (ghc_oracle_lib_data_foldable, "cases", "lib_data_foldable.mll"),
        (ghc_oracle_lib_data_list, "cases", "lib_data_list.mll"),
        (ghc_oracle_lib_data_map, "cases", "lib_data_map.mll"),
        (ghc_oracle_lib_data_map_idiom, "cases", "lib_data_map_idiom.mll"),
        (ghc_oracle_lib_data_set, "cases", "lib_data_set.mll"),
        (ghc_oracle_ghc_exports_prelude, "cases", "ghc_exports_prelude.mll"),
        (ghc_oracle_ghc_exports_data_list, "cases", "ghc_exports_data_list.mll"),
        (ghc_oracle_ghc_exports_data_maybe, "cases", "ghc_exports_data_maybe.mll"),
        (ghc_oracle_ghc_exports_data_foldable, "cases", "ghc_exports_data_foldable.mll"),
        (ghc_oracle_ghc_exports_data_traversable, "cases", "ghc_exports_data_traversable.mll"),
        (ghc_oracle_ghc_exports_control_monad, "cases", "ghc_exports_control_monad.mll"),
        (ghc_oracle_ghc_exports_data_ioref, "cases", "ghc_exports_data_ioref.mll"),
        (ghc_oracle_ghc_exports_data_map, "cases", "ghc_exports_data_map.mll"),
        (ghc_oracle_ghc_exports_data_set, "cases", "ghc_exports_data_set.mll"),
        (ghc_oracle_ghc_exports_deep, "cases", "ghc_exports_deep.mll"),
        (ghc_oracle_import_reexport_beside_list, "cases", "import_reexport_beside_list.mll"),
        (ghc_oracle_lib_data_maybe, "cases", "lib_data_maybe.mll"),
        (ghc_oracle_hashmap_dict_form_writer, "cases", "hashmap_dict_form_writer.mll"),
        (ghc_oracle_hashmap_dict_form_reader, "cases", "hashmap_dict_form_reader.mll"),
        (ghc_oracle_hashmap_dict_form_body, "cases", "hashmap_dict_form_body.mll"),
        (ghc_oracle_hashset_dict_form, "cases", "hashset_dict_form.mll"),
        (ghc_oracle_hashmap_read_key_reroot, "cases", "hashmap_read_key_reroot.mll"),
        (ghc_oracle_list_comprehensions, "cases", "list_comprehensions.mll"),
        (ghc_oracle_list_element_laziness, "cases", "list_element_laziness.mll"),
        (ghc_oracle_lists, "cases", "lists.mll"),
        (ghc_oracle_local_spill_scopes, "cases", "local_spill_scopes.mll"),
        (ghc_oracle_local_overflow, "cases", "local_overflow.mll"),
        (ghc_oracle_local_shadows_poly_global, "cases", "local_shadows_poly_global.mll"),
        (ghc_oracle_locals_iife_limit, "cases", "locals_iife_limit.mll"),
        (ghc_oracle_mangle_collision, "cases", "mangle_collision.mll"),
        (ghc_oracle_mapm, "cases", "mapm.mll"),
        (ghc_oracle_mapm_return_position, "cases", "mapm_return_position.mll"),
        (ghc_oracle_mapm_underscore, "cases", "mapm_underscore.mll"),
        (ghc_oracle_maybe, "cases", "maybe.mll"),
        (ghc_oracle_monad_nonio, "cases", "monad_nonio.mll"),
        (ghc_oracle_monoid_instances, "cases", "monoid_instances.mll"),
        (ghc_oracle_monoid_mappend_default, "cases", "monoid_mappend_default.mll"),
        (ghc_oracle_monomorphization, "cases", "monomorphization.mll"),
        (ghc_oracle_multi_clause_class_constraint, "cases", "multi_clause_class_constraint.mll"),
        (ghc_oracle_multiline_list, "cases", "multiline_list.mll"),
        (ghc_oracle_mutual_recursion, "cases", "mutual_recursion.mll"),
        (ghc_oracle_negate_min_int_fold, "cases", "negate_min_int_fold.mll"),
        (ghc_oracle_nested_calls, "cases", "nested_calls.mll"),
        (ghc_oracle_nested_eq, "cases", "nested_eq.mll"),
        (ghc_oracle_nested_just_pattern, "cases", "nested_just_pattern.mll"),
        (ghc_oracle_newtype_forms, "cases", "newtype_forms.mll"),
        (ghc_oracle_newtype_whnf, "cases", "newtype_whnf.mll"),
        (ghc_oracle_strict_folds, "cases", "strict_folds.mll"),
        (ghc_oracle_existential_dicts, "cases", "existential_dicts.mll"),
        (ghc_oracle_existential_nested_dicts, "cases", "existential_nested_dicts.mll"),
        (ghc_oracle_ord_minimal_instance, "cases", "ord_minimal_instance.mll"),
        (ghc_oracle_sort_ghc_algorithm, "cases", "sort_ghc_algorithm.mll"),
        (ghc_oracle_sort_ghc_algorithm_data_list, "cases", "sort_ghc_algorithm_data_list.mll"),
        (ghc_oracle_maximum_minimum_class_fold, "cases", "maximum_minimum_class_fold.mll"),
        (ghc_oracle_list_definitions_laziness, "cases", "list_definitions_laziness.mll"),
        (ghc_oracle_eq_minimal_instance, "cases", "eq_minimal_instance.mll"),
        (ghc_oracle_num_minimal_instance, "cases", "num_minimal_instance.mll"),
        (ghc_oracle_fractional_integral_minimal, "cases", "fractional_integral_minimal.mll"),
        (ghc_oracle_enum_minimal_instance, "cases", "enum_minimal_instance.mll"),
        (ghc_oracle_foldable_foldr_only, "cases", "foldable_foldr_only.mll"),
        (ghc_oracle_minimal_defaults_dictionary, "cases", "minimal_defaults_dictionary.mll"),
        (ghc_oracle_monoid_mconcat_only, "cases", "monoid_mconcat_only.mll"),
        (ghc_oracle_show_shows_prec_instance, "cases", "show_shows_prec_instance.mll"),
        (ghc_oracle_st_lazy_store, "cases", "st_lazy_store.mll"),
        (ghc_oracle_st_inline_read_lazy_operands, "cases", "st_inline_read_lazy_operands.mll"),
        (ghc_oracle_st_array_bounds, "cases", "st_array_bounds.mll"),
        (ghc_oracle_negate_inlined_negative_literal, "cases", "negate_inlined_negative_literal.mll"),
        (ghc_oracle_guard_nonzero_divisor, "cases", "guard_nonzero_divisor.mll"),
        (ghc_oracle_thunklift_settled_captures, "cases", "thunklift_settled_captures.mll"),
        (ghc_oracle_either_monad, "cases", "either_monad.mll"),
        (ghc_oracle_from_integral, "cases", "from_integral.mll"),
        (ghc_oracle_rounding, "cases", "rounding.mll"),
        (ghc_oracle_negative_zero_keys, "cases", "negative_zero_keys.mll"),
        (ghc_oracle_pattern_guards, "cases", "pattern_guards.mll"),
        (ghc_oracle_dead_var_specialization, "cases", "dead_var_specialization.mll"),
        (ghc_oracle_foldl_lazy_accumulator, "cases", "foldl_lazy_accumulator.mll"),
        (ghc_oracle_nan_map_keys, "cases", "nan_map_keys.mll"),
        (ghc_oracle_map_set_eq_ord, "cases", "map_set_eq_ord.mll"),
        (ghc_oracle_foldable_class_methods, "cases", "foldable_class_methods.mll"),
        (ghc_oracle_foldable_methods_dictionary_world, "cases", "foldable_methods_dictionary_world.mll"),
        (ghc_oracle_map_set_class_instances, "cases", "map_set_class_instances.mll"),
        (ghc_oracle_tuple_class_instances, "cases", "tuple_class_instances.mll"),
        (ghc_oracle_semigroup_monoid_base_instances, "cases", "semigroup_monoid_base_instances.mll"),
        (ghc_oracle_functor_traversable_class_methods, "cases", "functor_traversable_class_methods.mll"),
        (ghc_oracle_read_ordering_unit, "cases", "read_ordering_unit.mll"),
        (ghc_oracle_instance_method_variable_names, "cases", "instance_method_variable_names.mll"),
        (ghc_oracle_foldable_short_circuit, "cases", "foldable_short_circuit.mll"),
        (ghc_oracle_local_binder_named_like_prelude_function, "cases", "local_binder_named_like_prelude_function.mll"),
        (ghc_oracle_local_signatures, "cases", "local_signatures.mll"),
        (ghc_oracle_local_dependency_groups, "cases", "local_dependency_groups.mll"),
        (ghc_oracle_local_class_polymorphism, "cases", "local_class_polymorphism.mll"),
        (ghc_oracle_local_signature_applied_types, "cases", "local_signature_applied_types.mll"),
        (ghc_oracle_local_fn_equations, "cases", "local_fn_equations.mll"),
        (ghc_oracle_local_guard_fallthrough, "cases", "local_guard_fallthrough.mll"),
        (ghc_oracle_local_function_coverage, "cases", "local_function_coverage.mll"),
        (ghc_oracle_where_fn_in_pattern_guard, "cases", "where_fn_in_pattern_guard.mll"),
        (ghc_oracle_explicit_layout_blocks, "cases", "explicit_layout_blocks.mll"),
        (ghc_oracle_layout_empty_let_group, "cases", "layout_empty_let_group.mll"),
        (ghc_oracle_backtick_type_operators, "cases", "backtick_type_operators.mll"),
        (ghc_oracle_forall_binder_kinds, "cases", "forall_binder_kinds.mll"),
        (ghc_oracle_import_qualified_post, "cases", "import_qualified_post.mll"),
        (ghc_oracle_record_braces_without_fields, "cases", "record_braces_without_fields.mll"),
        (ghc_oracle_gadt_pattern_guards, "cases", "gadt_pattern_guards.mll"),
        (ghc_oracle_coverage_written_matches, "cases", "coverage_written_matches.mll"),
        (ghc_oracle_gadt_case_refinement, "cases", "gadt_case_refinement.mll"),
        (ghc_oracle_record_multi_constructor, "cases", "record_multi_constructor.mll"),
        (ghc_oracle_instance_infix_pattern_methods, "cases", "instance_infix_pattern_methods.mll"),
        (ghc_oracle_let_semicolon_separators, "cases", "let_semicolon_separators.mll"),
        (ghc_oracle_repeat_cycle, "cases", "repeat_cycle.mll"),
        (ghc_oracle_lua_keywords, "cases", "lua_keywords.mll"),
        (ghc_oracle_prelude_ghc_extras, "cases", "prelude_ghc_extras.mll"),
        (ghc_oracle_applicative_sequencing_map_value_types, "cases", "applicative_sequencing_map_value_types.mll"),
        (ghc_oracle_monadfail_list_maybe, "cases", "monadfail_list_maybe.mll"),
        (ghc_oracle_monadfail_user_instance, "cases", "monadfail_user_instance.mll"),
        (ghc_oracle_monadfail_irrefutable_binds, "cases", "monadfail_irrefutable_binds.mll"),
        (ghc_oracle_monadfail_io_try, "cases", "monadfail_io_try.mll"),
        (ghc_oracle_qualified_prelude_reexports, "cases", "qualified_prelude_reexports.mll"),
        (ghc_oracle_prelude_lookup, "cases", "prelude_lookup.mll"),
        (ghc_oracle_ascription_instantiation, "cases", "ascription_instantiation.mll"),
        (ghc_oracle_record_dot_sections, "cases", "record_dot_sections.mll"),
        (ghc_oracle_pure_discard_spellings, "cases", "pure_discard_spellings.mll"),
        (ghc_oracle_dict_builtin_operators, "cases", "dict_builtin_operators.mll"),
        (ghc_oracle_non_exhaustive_live, "cases", "non_exhaustive_live.mll"),
        (ghc_oracle_non_strict, "cases", "non_strict.mll"),
        (ghc_oracle_num_polymorphic, "cases", "num_polymorphic.mll"),
        (ghc_oracle_operator_fixity, "cases", "operator_fixity.mll"),
        (ghc_oracle_operator_line_start, "cases", "operator_line_start.mll"),
        (ghc_oracle_operator_sections, "cases", "operator_sections.mll"),
        (ghc_oracle_operators, "cases", "operators.mll"),
        (ghc_oracle_pair_ord_fields, "cases", "pair_ord_fields.mll"),
        (ghc_oracle_pattern_matching, "cases", "pattern_matching.mll"),
        (ghc_oracle_perform_bare_tco_deep, "cases", "perform_bare_tco_deep.mll"),
        (ghc_oracle_perform_bare_tco_mutual, "cases", "perform_bare_tco_mutual.mll"),
        (ghc_oracle_performloop_deep, "cases", "performloop_deep.mll"),
        (ghc_oracle_performloop_dispatch, "cases", "performloop_dispatch.mll"),
        (ghc_oracle_performloop_pure_bottom, "cases", "performloop_pure_bottom.mll"),
        (ghc_oracle_pointfree_caf, "cases", "pointfree_caf.mll"),
        (ghc_oracle_poly_recursion, "cases", "poly_recursion.mll"),
        (ghc_oracle_prefix_minus, "cases", "prefix_minus.mll"),
        (ghc_oracle_promoted_nat_kind, "cases", "promoted_nat_kind.mll"),
        (ghc_oracle_rank2, "cases", "rank2.mll"),
        (ghc_oracle_rank2_argument_routes, "cases", "rank2_argument_routes.mll"),
        (ghc_oracle_class_method_constraints, "cases", "class_method_constraints.mll"),
        (ghc_oracle_read_typeclass, "cases", "read_typeclass.mll"),
        (ghc_oracle_read_grammar, "cases", "read_grammar.mll"),
        (ghc_oracle_read_int_wrap, "cases", "read_int_wrap.mll"),
        (ghc_oracle_record_brace_next_line, "cases", "record_brace_next_line.mll"),
        (ghc_oracle_record_update, "cases", "record_update.mll"),
        (ghc_oracle_records, "cases", "records.mll"),
        (ghc_oracle_result_only_monad, "cases", "result_only_monad.mll"),
        (ghc_oracle_return_bottom_interproc, "cases", "return_bottom_interproc.mll"),
        (ghc_oracle_return_non_strict, "cases", "return_non_strict.mll"),
        (ghc_oracle_round_to_int_nonfinite, "cases", "round_to_int_nonfinite.mll"),
        (ghc_oracle_round_to_int_wrap, "cases", "round_to_int_wrap.mll"),
        (ghc_oracle_scoping, "cases", "scoping.mll"),
        (ghc_oracle_section_composition, "cases", "section_composition.mll"),
        (ghc_oracle_selective_import, "cases", "selective_import.mll"),
        (ghc_oracle_self_referential_caf, "cases", "self_referential_caf.mll"),
        (ghc_oracle_seq_forms, "cases", "seq_forms.mll"),
        (ghc_oracle_seq_tco, "cases", "seq_tco.mll"),
        (ghc_oracle_seq_when_putstr, "cases", "seq_when_putstr.mll"),
        (ghc_oracle_show_either, "cases", "show_either.mll"),
        (ghc_oracle_show_ghc_parity, "cases", "show_ghc_parity.mll"),
        (ghc_oracle_show_required, "cases", "show_required.mll"),
        (ghc_oracle_source_class_nullary, "cases", "source_class_nullary.mll"),
        (ghc_oracle_spec_limit_sibling, "cases", "spec_limit_sibling.mll"),
        (ghc_oracle_st_modify_repeated_action, "cases", "st_modify_repeated_action.mll"),
        (ghc_oracle_st_return, "cases", "st_return.mll"),
        (ghc_oracle_superclass_context, "cases", "superclass_context.mll"),
        (ghc_oracle_stress_complex_program, "cases", "stress_complex_program.mll"),
        (ghc_oracle_stress_deep_chain, "cases", "stress_deep_chain.mll"),
        (ghc_oracle_stress_deep_parens, "cases", "stress_deep_parens.mll"),
        (ghc_oracle_deep_append_chain, "cases", "deep_append_chain.mll"),
        (ghc_oracle_deep_bool_chain, "cases", "deep_bool_chain.mll"),
        (ghc_oracle_deep_compose_chain, "cases", "deep_compose_chain.mll"),
        (ghc_oracle_deep_dollar_chain, "cases", "deep_dollar_chain.mll"),
        (ghc_oracle_deep_if_ladder, "cases", "deep_if_ladder.mll"),
        (ghc_oracle_deep_case_ladder, "cases", "deep_case_ladder.mll"),
        (ghc_oracle_deep_then_chain, "cases", "deep_then_chain.mll"),
        (ghc_oracle_deep_mixed_chains, "cases", "deep_mixed_chains.mll"),
        (ghc_oracle_stress_deep_recursion, "cases", "stress_deep_recursion.mll"),
        (ghc_oracle_stress_deep_types, "cases", "stress_deep_types.mll"),
        (ghc_oracle_stress_large_adt, "cases", "stress_large_adt.mll"),
        (ghc_oracle_stress_large_pattern, "cases", "stress_large_pattern.mll"),
        (ghc_oracle_stress_list_ops, "cases", "stress_list_ops.mll"),
        (ghc_oracle_stress_long_do, "cases", "stress_long_do.mll"),
        (ghc_oracle_stress_long_do_200, "cases", "stress_long_do_200.mll"),
        (ghc_oracle_stress_many_args, "cases", "stress_many_args.mll"),
        (ghc_oracle_wide_record, "cases", "wide_record.mll"),
        (ghc_oracle_do_let_in_statement, "cases", "do_let_in_statement.mll"),
        (ghc_oracle_prefix_minus_not_atom, "cases", "prefix_minus_not_atom.mll"),
        (ghc_oracle_layout_continuation_lines, "cases", "layout_continuation_lines.mll"),
        (ghc_oracle_declaration_heads, "cases", "declaration_heads.mll"),
        (ghc_oracle_pattern_bindings, "cases", "pattern_bindings.mll"),
        (ghc_oracle_local_operator_scope, "cases", "local_operator_scope.mll"),
        (ghc_oracle_lazy_patterns, "cases", "lazy_patterns.mll"),
        (ghc_oracle_strict_fields, "cases", "strict_fields.mll"),
        (ghc_oracle_bang_patterns, "cases", "bang_patterns.mll"),
        (ghc_oracle_constructor_operators, "cases", "constructor_operators.mll"),
        (ghc_oracle_constructor_operators_import, "cases", "constructor_operators_import.mll"),
        (ghc_oracle_constructor_operators_qualified, "cases", "constructor_operators_qualified.mll"),
        (ghc_oracle_infix_type_heads, "cases", "infix_type_heads.mll"),
        (ghc_oracle_operator_pattern_variables, "cases", "operator_pattern_variables.mll"),
        (ghc_oracle_record_patterns, "cases", "record_patterns.mll"),
        (ghc_oracle_record_patterns_declarations, "cases", "record_patterns_declarations.mll"),
        (ghc_oracle_record_patterns_import, "cases", "record_patterns_import.mll"),
        (ghc_oracle_record_patterns_qualified, "cases", "record_patterns_qualified.mll"),
        (ghc_oracle_record_field_positions, "cases", "record_field_positions.mll"),
        (ghc_oracle_record_shared_field_types, "cases", "record_shared_field_types.mll"),
        (ghc_oracle_class_instance_no_body, "cases", "class_instance_no_body.mll"),
        (ghc_oracle_empty_data_types, "cases", "empty_data_types.mll"),
        (ghc_oracle_empty_types_import, "cases", "empty_types_import.mll"),
        (ghc_oracle_case_braces_guards, "cases", "case_braces_guards.mll"),
        (ghc_oracle_backslash_operators, "cases", "backslash_operators.mll"),
        (ghc_oracle_backslash_operators_import, "cases", "backslash_operators_import.mll"),
        (ghc_oracle_case_alt_where, "cases", "case_alt_where.mll"),
        (ghc_oracle_block_semicolons, "cases", "block_semicolons.mll"),
        (ghc_oracle_case_match_failure, "cases", "case_match_failure.mll"),
        (ghc_oracle_function_match_failure, "cases", "function_match_failure.mll"),
        (ghc_oracle_checked_lambda_generator_order, "cases", "checked_lambda_generator_order.mll"),
        (ghc_oracle_own_name_locals, "cases", "own_name_locals.mll"),
        (ghc_oracle_function_values_shared_copies, "cases", "function_values_shared_copies.mll"),
        (ghc_oracle_function_values_shared_copies_past_cap, "cases", "function_values_shared_copies_past_cap.mll"),
        (ghc_oracle_function_values_through_dictionaries, "cases", "function_values_through_dictionaries.mll"),
        (ghc_oracle_function_values_through_dictionaries_past_cap, "cases", "function_values_through_dictionaries_past_cap.mll"),
        (ghc_oracle_stress_many_functions, "cases", "stress_many_functions.mll"),
        (ghc_oracle_stress_many_instances, "cases", "stress_many_instances.mll"),
        (ghc_oracle_stress_nested_expr, "cases", "stress_nested_expr.mll"),
        (ghc_oracle_strings, "cases", "strings.mll"),
        (ghc_oracle_tco_case_let, "cases", "tco_case_let.mll"),
        (ghc_oracle_traversable, "cases", "traversable.mll"),
        (ghc_oracle_trees, "cases", "trees.mll"),
        (ghc_oracle_tailloop_capture, "cases", "tailloop_capture.mll"),
        (ghc_oracle_tailloop_deep, "cases", "tailloop_deep.mll"),
        (ghc_oracle_tailloop_swap, "cases", "tailloop_swap.mll"),
        (ghc_oracle_tuple_ctor, "cases", "tuple_ctor.mll"),
        (ghc_oracle_tuple_eq_adt_elems, "cases", "tuple_eq_adt_elems.mll"),
        (ghc_oracle_tuple_field_laziness, "cases", "tuple_field_laziness.mll"),
        (ghc_oracle_tuples, "cases", "tuples.mll"),
        (ghc_oracle_type_alias, "cases", "type_alias.mll"),
        (ghc_oracle_type_alias_tuple, "cases", "type_alias_tuple.mll"),
        (ghc_oracle_type_aliases, "cases", "type_aliases.mll"),
        (ghc_oracle_type_family_arithmetic, "cases", "type_family_arithmetic.mll"),
        (ghc_oracle_type_family_clause_priority, "cases", "type_family_clause_priority.mll"),
        (ghc_oracle_type_level_nats, "cases", "type_level_nats.mll"),
        (ghc_oracle_typeclasses, "cases", "typeclasses.mll"),
        (ghc_oracle_typeclasses_full, "cases", "typeclasses_full.mll"),
        (ghc_oracle_unit_type, "cases", "unit_type.mll"),
        (ghc_oracle_user_class_method_per_use, "cases", "user_class_method_per_use.mll"),
        (ghc_oracle_value_forward_alias, "cases", "value_forward_alias.mll"),
        (ghc_oracle_vec_nat, "cases", "vec_nat.mll"),
        (ghc_oracle_where_clause_order_laziness, "cases", "where_clause_order_laziness.mll"),
        (ghc_oracle_where_clauses, "cases", "where_clauses.mll"),
        (ghc_oracle_where_group_mutual, "cases", "where_group_mutual.mll"),
        (ghc_oracle_where_func_order, "cases", "where_func_order.mll"),
        (ghc_oracle_where_io_types, "cases", "where_io_types.mll"),
        (ghc_oracle_t001_fmap, "ghc", "T001_fmap.mll"),
        (ghc_oracle_t002_applicative, "ghc", "T002_applicative.mll"),
        (ghc_oracle_t003_do_maybe, "ghc", "T003_do_maybe.mll"),
        (ghc_oracle_t004_dollar_fmap, "ghc", "T004_dollar_fmap.mll"),
        (ghc_oracle_t005_list_monad, "ghc", "T005_list_monad.mll"),
        (ghc_oracle_ghc_cgrun004, "ghc", "ghc_cgrun004.mll"),
        (ghc_oracle_ghc_cgrun007, "ghc", "ghc_cgrun007.mll"),
        (ghc_oracle_ghc_cgrun008, "ghc", "ghc_cgrun008.mll"),
        (ghc_oracle_ghc_cgrun009, "ghc", "ghc_cgrun009.mll"),
        (ghc_oracle_ghc_cgrun010, "ghc", "ghc_cgrun010.mll"),
        (ghc_oracle_ghc_cgrun011, "ghc", "ghc_cgrun011.mll"),
        (ghc_oracle_ghc_cgrun012, "ghc", "ghc_cgrun012.mll"),
        (ghc_oracle_ghc_cgrun013, "ghc", "ghc_cgrun013.mll"),
        (ghc_oracle_ghc_cgrun014, "ghc", "ghc_cgrun014.mll"),
        (ghc_oracle_ghc_cgrun015, "ghc", "ghc_cgrun015.mll"),
        (ghc_oracle_ghc_cgrun016, "ghc", "ghc_cgrun016.mll"),
        (ghc_oracle_ghc_cgrun017, "ghc", "ghc_cgrun017.mll"),
        (ghc_oracle_ghc_cgrun018, "ghc", "ghc_cgrun018.mll"),
        (ghc_oracle_ghc_cgrun019, "ghc", "ghc_cgrun019.mll"),
        (ghc_oracle_ghc_cgrun020, "ghc", "ghc_cgrun020.mll"),
        (ghc_oracle_ghc_cgrun021, "ghc", "ghc_cgrun021.mll"),
        (ghc_oracle_ghc_cgrun022, "ghc", "ghc_cgrun022.mll"),
        (ghc_oracle_ghc_cgrun023, "ghc", "ghc_cgrun023.mll"),
        (ghc_oracle_ghc_cgrun024, "ghc", "ghc_cgrun024.mll"),
        (ghc_oracle_ghc_cgrun025, "ghc", "ghc_cgrun025.mll"),
        (ghc_oracle_ghc_cgrun026, "ghc", "ghc_cgrun026.mll"),
        (ghc_oracle_ghc_cgrun027, "ghc", "ghc_cgrun027.mll"),
        (ghc_oracle_ghc_cgrun028, "ghc", "ghc_cgrun028.mll"),
        (ghc_oracle_ghc_cgrun029, "ghc", "ghc_cgrun029.mll"),
        (ghc_oracle_ghc_cgrun030, "ghc", "ghc_cgrun030.mll"),
        (ghc_oracle_ghc_cgrun031, "ghc", "ghc_cgrun031.mll"),
        (ghc_oracle_ghc_cgrun032, "ghc", "ghc_cgrun032.mll"),
        (ghc_oracle_ghc_cgrun033, "ghc", "ghc_cgrun033.mll"),
        (ghc_oracle_ghc_cgrun034, "ghc", "ghc_cgrun034.mll"),
        (ghc_oracle_ghc_cgrun035, "ghc", "ghc_cgrun035.mll"),
        (ghc_oracle_ghc_cgrun036, "ghc", "ghc_cgrun036.mll"),
        (ghc_oracle_ghc_cgrun037, "ghc", "ghc_cgrun037.mll"),
        (ghc_oracle_ghc_cgrun038, "ghc", "ghc_cgrun038.mll"),
        (ghc_oracle_ghc_cgrun039, "ghc", "ghc_cgrun039.mll"),
        (ghc_oracle_ghc_cgrun040, "ghc", "ghc_cgrun040.mll"),
        (ghc_oracle_ghc_cgrun041, "ghc", "ghc_cgrun041.mll"),
        (ghc_oracle_ghc_cgrun042, "ghc", "ghc_cgrun042.mll"),
        (ghc_oracle_ghc_cgrun043, "ghc", "ghc_cgrun043.mll"),
        (ghc_oracle_ghc_cgrun044, "ghc", "ghc_cgrun044.mll"),
        (ghc_oracle_ghc_cgrun045, "ghc", "ghc_cgrun045.mll"),
        (ghc_oracle_ghc_cgrun046, "ghc", "ghc_cgrun046.mll"),
        (ghc_oracle_ghc_cgrun047, "ghc", "ghc_cgrun047.mll"),
        (ghc_oracle_ghc_cgrun048, "ghc", "ghc_cgrun048.mll"),
        (ghc_oracle_ghc_cgrun049, "ghc", "ghc_cgrun049.mll"),
        (ghc_oracle_ghc_cgrun050, "ghc", "ghc_cgrun050.mll"),
        (ghc_oracle_ghc_cgrun051, "ghc", "ghc_cgrun051.mll"),
        (ghc_oracle_ghc_cgrun052, "ghc", "ghc_cgrun052.mll"),
        (ghc_oracle_ghc_cgrun053, "ghc", "ghc_cgrun053.mll"),
        (ghc_oracle_ghc_cgrun054, "ghc", "ghc_cgrun054.mll"),
        (ghc_oracle_ghc_cgrun055, "ghc", "ghc_cgrun055.mll"),
        (ghc_oracle_ghc_cgrun056, "ghc", "ghc_cgrun056.mll"),
        (ghc_oracle_ghc_cgrun057, "ghc", "ghc_cgrun057.mll"),
        (ghc_oracle_ghc_cgrun058, "ghc", "ghc_cgrun058.mll"),
        (ghc_oracle_ghc_cgrun059, "ghc", "ghc_cgrun059.mll"),
        (ghc_oracle_ghc_cgrun060, "ghc", "ghc_cgrun060.mll"),
        (ghc_oracle_ghc_cgrun061, "ghc", "ghc_cgrun061.mll"),
        (ghc_oracle_ghc_cgrun062, "ghc", "ghc_cgrun062.mll"),
        (ghc_oracle_ghc_cgrun063, "ghc", "ghc_cgrun063.mll"),
        (ghc_oracle_ghc_cgrun064, "ghc", "ghc_cgrun064.mll"),
        (ghc_oracle_ghc_cgrun065, "ghc", "ghc_cgrun065.mll"),
        (ghc_oracle_ghc_cgrun066, "ghc", "ghc_cgrun066.mll"),
        (ghc_oracle_ghc_cgrun067, "ghc", "ghc_cgrun067.mll"),
        (ghc_oracle_ghc_cgrun068, "ghc", "ghc_cgrun068.mll"),
        (ghc_oracle_ghc_cgrun069, "ghc", "ghc_cgrun069.mll"),
        (ghc_oracle_ghc_ds001, "ghc", "ghc_ds001.mll"),
        (ghc_oracle_ghc_ds002, "ghc", "ghc_ds002.mll"),
        (ghc_oracle_ghc_ds003, "ghc", "ghc_ds003.mll"),
        (ghc_oracle_ghc_ds004, "ghc", "ghc_ds004.mll"),
        (ghc_oracle_ghc_ds005, "ghc", "ghc_ds005.mll"),
        (ghc_oracle_ghc_ds006, "ghc", "ghc_ds006.mll"),
        (ghc_oracle_ghc_ds007, "ghc", "ghc_ds007.mll"),
        (ghc_oracle_ghc_ds008, "ghc", "ghc_ds008.mll"),
        (ghc_oracle_ghc_ds009, "ghc", "ghc_ds009.mll"),
        (ghc_oracle_ghc_ds010, "ghc", "ghc_ds010.mll"),
        (ghc_oracle_ghc_ds011, "ghc", "ghc_ds011.mll"),
        (ghc_oracle_ghc_ds012, "ghc", "ghc_ds012.mll"),
        (ghc_oracle_ghc_ds013, "ghc", "ghc_ds013.mll"),
        (ghc_oracle_ghc_ds014, "ghc", "ghc_ds014.mll"),
        (ghc_oracle_ghc_regr001, "ghc", "ghc_regr001.mll"),
        (ghc_oracle_ghc_regr002, "ghc", "ghc_regr002.mll"),
        (ghc_oracle_ghc_regr003, "ghc", "ghc_regr003.mll"),
        (ghc_oracle_ghc_regr004, "ghc", "ghc_regr004.mll"),
        (ghc_oracle_ghc_regr006, "ghc", "ghc_regr006.mll"),
        (ghc_oracle_ghc_regr007, "ghc", "ghc_regr007.mll"),
        (ghc_oracle_ghc_regr008, "ghc", "ghc_regr008.mll"),
        (ghc_oracle_ghc_regr009, "ghc", "ghc_regr009.mll"),
        (ghc_oracle_ghc_regr010, "ghc", "ghc_regr010.mll"),
        (ghc_oracle_ghc_regr011, "ghc", "ghc_regr011.mll"),
        (ghc_oracle_ghc_regr012, "ghc", "ghc_regr012.mll"),
        (ghc_oracle_ghc_regr013, "ghc", "ghc_regr013.mll"),
        (ghc_oracle_ghc_regr014, "ghc", "ghc_regr014.mll"),
        (ghc_oracle_ghc_regr015, "ghc", "ghc_regr015.mll"),
        (ghc_oracle_ghc_regr016, "ghc", "ghc_regr016.mll"),
        (ghc_oracle_ghc_regr017, "ghc", "ghc_regr017.mll"),
        (ghc_oracle_ghc_regr018, "ghc", "ghc_regr018.mll"),
        (ghc_oracle_ghc_regr019, "ghc", "ghc_regr019.mll"),
        (ghc_oracle_ghc_regr020, "ghc", "ghc_regr020.mll"),
        (ghc_oracle_ghc_tc001, "ghc", "ghc_tc001.mll"),
        (ghc_oracle_ghc_tc002, "ghc", "ghc_tc002.mll"),
        (ghc_oracle_ghc_tc003, "ghc", "ghc_tc003.mll"),
        (ghc_oracle_ghc_tc004, "ghc", "ghc_tc004.mll"),
        (ghc_oracle_ghc_tc005, "ghc", "ghc_tc005.mll"),
        (ghc_oracle_ghc_tc006, "ghc", "ghc_tc006.mll"),
        (ghc_oracle_ghc_tc007, "ghc", "ghc_tc007.mll"),
        (ghc_oracle_ghc_tc008, "ghc", "ghc_tc008.mll"),
        (ghc_oracle_ghc_tc009, "ghc", "ghc_tc009.mll"),
        (ghc_oracle_ghc_tc010, "ghc", "ghc_tc010.mll"),
        (ghc_oracle_ghc_tc011, "ghc", "ghc_tc011.mll"),
        (ghc_oracle_ghc_tc012, "ghc", "ghc_tc012.mll"),
        // The differential program corpus (tests/programs/README.md).
        (ghc_oracle_prog_json_parser, "programs", "json_parser.mll"),
        (ghc_oracle_prog_sudoku, "programs", "sudoku.mll"),
        (ghc_oracle_prog_expr_interpreter, "programs", "expr_interpreter.mll"),
        (ghc_oracle_prog_word_freq, "programs", "word_freq.mll"),
        (ghc_oracle_prog_lazy_streams, "programs", "lazy_streams.mll"),
        (ghc_oracle_prog_state_monad, "programs", "state_monad.mll"),
        (ghc_oracle_prog_rpn_calc, "programs", "rpn_calc.mll"),
        (ghc_oracle_prog_graph_algos, "programs", "graph_algos.mll"),
        (ghc_oracle_prog_matrix_integer, "programs", "matrix_integer.mll"),
        (ghc_oracle_prog_bst_map, "programs", "bst_map.mll"),
        (ghc_oracle_prog_huffman, "programs", "huffman.mll"),
        (ghc_oracle_prog_containers_classes, "programs", "containers_classes.mll"),
        (ghc_oracle_prog_records_inventory, "programs", "records_inventory.mll"),
        (ghc_oracle_prog_dp_algorithms, "programs", "dp_algorithms.mll"),
        (ghc_oracle_prog_nqueens, "programs", "nqueens.mll"),
        (ghc_oracle_prog_brainfuck, "programs", "brainfuck.mll"),
        (ghc_oracle_prog_mini_lisp, "programs", "mini_lisp.mll"),
        (ghc_oracle_prog_text_processing, "programs", "text_processing.mll"),
        (ghc_oracle_prog_bignum_math, "programs", "bignum_math.mll"),
        (ghc_oracle_prog_validation_monads, "programs", "validation_monads.mll"),
        (ghc_oracle_prog_game_of_life, "programs", "game_of_life.mll"),
        (ghc_oracle_prog_dijkstra_heap, "programs", "dijkstra_heap.mll"),
        (ghc_oracle_prog_sorting_algos, "programs", "sorting_algos.mll"),
        (ghc_oracle_prog_mutable_algorithms, "programs", "mutable_algorithms.mll"),
        (ghc_oracle_prog_typeclass_tower, "programs", "typeclass_tower.mll"),
        }
    };
}

for_each_ghc_oracle_case!(gen_ghc_oracle_tests);
for_each_ghc_oracle_case!(gen_ghc_oracle_index);

/// The registry must mirror the files on disk exactly: every golden has a
/// test, every registered test has a golden, and every pinned divergence has
/// a golden and a DIVERGENCES.md entry. This is what keeps a re-pin (new
/// goldens) or a new divergence from slipping past unregistered.
#[test]
fn ghc_oracle_registry_is_complete() {
    use std::collections::BTreeSet;

    let list_stdout_files = |dir: &str| -> BTreeSet<String> {
        match std::fs::read_dir(dir) {
            Ok(entries) => entries
                .map(|e| e.expect("readable dir entry").file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".stdout"))
                .collect(),
            Err(_) => BTreeSet::new(),
        }
    };

    // Goldens on disk == registered cases.
    for sub in ["cases", "ghc", "programs"] {
        let on_disk = list_stdout_files(&format!("tests/ghc-golden/{sub}"));
        let registered: BTreeSet<String> = GHC_ORACLE_CASES
            .iter()
            .filter(|(s, _)| *s == sub)
            .map(|(_, f)| format!("{}.stdout", f.strip_suffix(".mll").unwrap()))
            .collect();
        let unregistered: Vec<_> = on_disk.difference(&registered).collect();
        let missing: Vec<_> = registered.difference(&on_disk).collect();
        assert!(
            unregistered.is_empty(),
            "goldens in tests/ghc-golden/{sub}/ without a registered ghc_oracle_* \
             test (add them to for_each_ghc_oracle_case!): {unregistered:?}"
        );
        assert!(
            missing.is_empty(),
            "registered ghc_oracle_* cases without a golden in \
             tests/ghc-golden/{sub}/ (run mll-tests/regenerate-ghc-goldens.sh): \
             {missing:?}"
        );
    }

    // Every corpus FILE is either goldened or listed in the exclusion
    // manifest with a recorded reason (Q77): a case must never silently
    // lose its stdout comparison. The manifest is written by
    // regenerate-ghc-goldens.sh from its excluded_reason table and is the
    // machine-readable authority lua-compat.sh consults before allowing
    // its missing-golden self-asserting fallback.
    let manifest = std::fs::read_to_string("tests/ghc-golden/EXCLUDED.tsv")
        .expect("tests/ghc-golden/EXCLUDED.tsv (run mll-tests/regenerate-ghc-goldens.sh)");
    let excluded: BTreeSet<String> = manifest
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split('\t').next().unwrap().to_string())
        .collect();
    for path in &excluded {
        assert!(
            Path::new(&format!("tests/{path}.mll")).exists(),
            "EXCLUDED.tsv lists {path} but tests/{path}.mll does not exist \
             (stale row; re-run mll-tests/regenerate-ghc-goldens.sh)"
        );
    }
    // The program corpus is twinnable by construction: a program that
    // cannot run under GHC does not belong in it (regenerate-ghc-goldens.sh
    // refuses to exclude one), so every file there carries a golden.
    let excluded_programs: Vec<_> =
        excluded.iter().filter(|p| p.starts_with("programs/")).collect();
    assert!(
        excluded_programs.is_empty(),
        "tests/programs/ entries in EXCLUDED.tsv — the program corpus admits no \
         exclusions (rewrite the program in the twinnable subset, or move it \
         to tests/cases): {excluded_programs:?}"
    );
    for sub in ["cases", "ghc", "programs"] {
        for entry in std::fs::read_dir(format!("tests/{sub}")).expect("corpus dir") {
            let name = entry.expect("entry").file_name().to_string_lossy().into_owned();
            let Some(stem) = name.strip_suffix(".mll") else { continue };
            let key = format!("{sub}/{stem}");
            let has_golden =
                Path::new(&format!("tests/ghc-golden/{sub}/{stem}.stdout")).exists();
            let listed = excluded.contains(&key);
            assert!(
                has_golden || listed,
                "{key}: neither goldened nor listed in EXCLUDED.tsv — its \
                 stdout comparison would be silently lost. Run \
                 mll-tests/regenerate-ghc-goldens.sh (it pins the golden or \
                 records the exclusion)."
            );
            assert!(
                !(has_golden && listed),
                "{key}: both goldened and excluded — the manifest or the \
                 exclusion table is stale; re-run regenerate-ghc-goldens.sh"
            );
        }
    }

    // Every pinned divergence has a golden and a DIVERGENCES.md entry.
    let divergences_md = std::fs::read_to_string("tests/ghc-golden/DIVERGENCES.md")
        .expect("tests/ghc-golden/DIVERGENCES.md exists");
    for sub in ["cases", "ghc", "programs"] {
        for name in list_stdout_files(&format!("tests/ghc-golden/divergent/{sub}")) {
            let stem = name.strip_suffix(".stdout").unwrap();
            assert!(
                Path::new(&format!("tests/ghc-golden/{sub}/{name}")).exists(),
                "pinned divergence divergent/{sub}/{name} has no matching golden"
            );
            assert!(
                divergences_md.contains(stem),
                "pinned divergence divergent/{sub}/{name} is not documented in \
                 tests/ghc-golden/DIVERGENCES.md"
            );
        }
    }
}

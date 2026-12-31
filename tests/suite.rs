// The integration tests, as one program.
//
// Every file of this directory was a program of its own: each new one linked the whole server again (270 MB in the
// debug profile), so the time and the disk of a test build grew with the number of files. One file of tests is one
// module here. Run one with `cargo test --test suite <file name>::`.
//
// `graph_accuracy`, `artifact_bootstrap` and `repo_path_identity` stay programs of their own (Cargo.toml): the gates
// name them.

mod analyze_coverage_stdio;
mod analyze_lsp_status;
mod artifact_incremental_fill;
mod assoc_return_type_370;
mod c_cross_file_calls_400;
mod c_include_visibility_404;
mod c_indirect_calls_401;
mod callsite_reason_marker_408;
mod callsite_rows_full_reindex_414;
mod callsite_target_rows_335;
mod cfg_attr_fallback_stdio_366;
mod cfg_item_under_undecided_module_422;
mod cfg_kani_profile_391;
mod cfg_selected_353;
mod cfg_twin_files_366;
mod cfg_twin_incremental_353;
mod cfg_twin_members_353;
mod cfg_twin_migration_353;
mod cfg_twin_owners_353;
mod cfg_twin_survivor_353;
mod cfg_twins_353;
mod cfg_twins_lsp_366;
mod cfg_twins_stdio_353;
mod cobol_boundary;
mod cobol_resolution;
mod code_context_graph_354;
mod code_context_stdio_354;
mod codebase_brief_stdio;
mod codebase_verify_stdio;
mod common;
mod community_process_id_audit;
mod compiler_http;
mod constructed_receiver_355;
mod coverage_cargo_attribution;
mod coverage_feature_gated;
mod coverage_honesty;
#[path = "cpp_followups_412/main.rs"]
mod cpp_followups_412;
mod cpp_headers_399;
mod cpp_macro_scope_410;
mod cpp_member_calls_406;
mod crate_evidence_358;
mod crate_scope_357;
mod cross_repo_bridge;
mod csharp_calls;
mod csharp_resolution;
mod detect_changes_methods_446;
mod detect_changes_snapshots_319;
mod distribution_metadata;
mod doc_claims_matrix;
mod edge_count_338;
mod every_test_has_a_result;
mod exclude_dirs_and_unreadable;
mod full_ast_completeness;
mod heritage_property_ref_contract;
mod history_integration;
mod iac_indexing;
mod impact_numbered_symbols;
mod impact_outside_targets_stdio_318;
mod impact_value_reads;
mod import_receiver_373_380;
mod incremental_index;
mod installer;
mod intent_selection;
mod java_incremental_types;
mod kotlin_ambiguous_calls;
mod lbug_bulk_investigation;
mod lsp_edges_persist_352;
mod lsp_resolve_multiline_chain;
mod lsp_resolve_outside_targets;
mod lsp_resolve_receiver_calls;
mod macro_339_support;
mod macro_argument_call_sites;
mod macro_data_344_345;
mod macro_expansion_339;
mod macro_expansion_339_scope;
mod multilang_integration;
mod multilang_resolution;
mod no_naive_cypher_escape;
mod no_read_of_the_graph_is_thrown_away;
mod parser_fidelity;
mod parser_parse_bound;
mod parser_public_api;
mod path_calls_398;
mod prd_sidecar_contract_450;
mod public_api_paths;
mod py_constructed_local_receiver_444;
mod py_ts_receiver_static_resolution;
mod python_ast_parity;
mod python_bare_call_scope;
mod receiver_blind_spots_418;
mod receiver_forms_390;
mod receiver_from_return_type_348;
mod receiver_gate_rules_435;
mod receiver_import_evidence_348;
mod rust_entry_attributes;
mod rust_entry_legacy_bootstrap;
mod rust_local_receiver_static_resolution;
mod rust_nested_fn_resolution;
mod rust_receiver_static_resolution;
mod scalability_bench;
mod search_no_extraction_447;
mod security_import_contract;
mod semantic_diff_contract;
mod shadowed_receiver_350;
mod single_thread_graph_handles;
mod stage3a_integration;
mod stage3b_heritage_multilang;
mod stage3b_integration;
mod stage3b_resolution_arithmetic;
mod stage3b_v2_layers;
mod stage3c_epistemic;
mod stage3c_integration;
mod stage3d_hybrid_search;
mod stage3d_integration;
mod stage4_integration;
mod stage6_integration;
mod stage8_integration;
mod stage9_integration;
mod stale_resolved_flag_353;
mod struct_call_sites_356;
mod struct_call_sites_bootstrap_356;
mod struct_call_sites_lsp_356;
mod temporal_runtime_edges;
mod tfidf_size_report;
mod ts_constructed_local_receiver_444;
mod type_uses_extraction;
mod uppercase_extensions;
mod uses_edges_92;
mod wiki_export_stdio_196;
mod written_path_receiver_368;
mod zera_hello;

/// Cargo compiles only what is declared here, so a file that nobody declares would never run.
#[test]
fn every_file_of_tests_is_declared() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let declared = include_str!("suite.rs");
    let targets = std::fs::read_to_string(format!("{manifest}/Cargo.toml")).expect("Cargo.toml");
    let files = std::fs::read_dir(format!("{manifest}/tests")).expect("tests/");
    let missing: Vec<String> = files
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .map(|path| path.file_stem().unwrap().to_string_lossy().to_string())
        .filter(|name| !declared.contains(&format!("\nmod {name};\n")))
        .filter(|name| !targets.contains(&format!("path = \"tests/{name}.rs\"")))
        .collect();
    assert!(missing.is_empty(), "no test program holds {missing:?}");
}

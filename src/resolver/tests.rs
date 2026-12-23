// resolver tests — moved verbatim from resolver.rs (Fowler "Move") to keep
// the module under the §4.1 cap. No behavior change.

use super::*;

#[test]
fn test_extract_type_identifiers() {
    // Use the Rust primitive set (matches the prior module-level PRIMITIVES).
    let prims = crate::language_provider::provider_for("rust").primitives();
    let cases = vec![
        ("String", vec![]), // primitive
        ("GraphStore", vec!["GraphStore"]),
        ("Vec<GraphStore>", vec!["GraphStore"]),
        ("&'a MyType", vec!["MyType"]),
        ("Option<Result<Foo, Bar>>", vec!["Foo", "Bar"]),
        ("i32", vec![]),
        ("HashMap<String, Value>", vec!["Value"]),
    ];
    for (input, expected) in cases {
        let result = extract_type_identifiers(input, prims);
        assert_eq!(result, expected, "for input: {input}");
    }
}

#[test]
fn test_normalize_import_path_via_provider() {
    // normalize_import_path moved to LanguageProvider (Rust strips crate::).
    let rust = crate::language_provider::provider_for("rust");
    assert_eq!(
        rust.normalize_import_path("crate::graph_store::GraphStore"),
        "graph_store::GraphStore"
    );
    assert_eq!(rust.normalize_import_path("std::io"), "std::io");
    assert_eq!(rust.normalize_import_path("self::foo"), "self::foo");
}

#[test]
fn test_is_external_via_provider() {
    // is_external_crate moved to LanguageProvider::is_external_import.
    let rust = crate::language_provider::provider_for("rust");
    assert!(rust.is_external_import("std::io"));
    assert!(rust.is_external_import("serde::Serialize"));
    assert!(!rust.is_external_import("crate::graph_store"));
    assert!(!rust.is_external_import("self::foo"));
    assert!(!rust.is_external_import("super::bar"));
}

#[test]
fn test_extract_file_from_import_id() {
    assert_eq!(
        extract_file_prefix_or_self("src/main.rs::graph_store::GraphStore"),
        "src/main.rs"
    );
}

#[test]
fn test_extract_caller_from_callsite_id() {
    assert_eq!(
        extract_caller_from_callsite_id("src/main.rs::main::call@5:4"),
        "src/main.rs::main"
    );
}

// -----------------------------------------------------------------
// EdgeBuffer / AddOutcome — issue #28 regression tests.
// -----------------------------------------------------------------

#[test]
fn test_edge_buffer_distinguishes_persisted_duplicate_and_new() {
    let mut persisted = HashSet::new();
    persisted.insert((
        "Extends_Struct_Struct".to_string(),
        "a".to_string(),
        "b".to_string(),
    ));
    let mut buf = EdgeBuffer::new(persisted);

    // Already in the store from a prior run.
    assert_eq!(
        buf.add("Extends_Struct_Struct", "a", "b", 0.9, "declared-bases"),
        AddOutcome::AlreadyPersisted
    );
    // New in this run.
    assert_eq!(
        buf.add("Extends_Struct_Struct", "c", "d", 0.9, "declared-bases"),
        AddOutcome::Inserted
    );
    // Same (rel_table, from, to) staged again within this run.
    assert_eq!(
        buf.add("Extends_Struct_Struct", "c", "d", 0.9, "declared-bases"),
        AddOutcome::DuplicateInRun
    );
}

#[test]
fn test_edge_buffer_only_flushes_newly_inserted_edges() {
    // AlreadyPersisted and DuplicateInRun must not be queued for
    // another physical write — only Inserted edges reach by_table.
    let mut persisted = HashSet::new();
    persisted.insert((
        "Calls_Function_Function".to_string(),
        "caller".to_string(),
        "callee".to_string(),
    ));
    let mut buf = EdgeBuffer::new(persisted);
    buf.add("Calls_Function_Function", "caller", "callee", 0.9, "x");
    buf.add(
        "Calls_Function_Function",
        "other_caller",
        "callee",
        0.9,
        "x",
    );
    buf.add(
        "Calls_Function_Function",
        "other_caller",
        "callee",
        0.9,
        "x",
    );

    let staged: usize = buf.by_table.values().map(|v| v.len()).sum();
    assert_eq!(
        staged, 1,
        "only the genuinely new (other_caller, callee) edge should be queued for flush"
    );
}

#[test]
fn test_resolve_one_extends_base_success_stages_edge() {
    let mut by_name: HashMap<String, Vec<SymbolEntry>> = HashMap::new();
    by_name.insert(
        "Animal".to_string(),
        vec![SymbolEntry {
            id: "animal_id".to_string(),
            label: "Struct".to_string(),
            qualified_name: "demo::Animal".to_string(),
        }],
    );
    let idx = SymbolIndex {
        by_name,
        by_qn: HashMap::new(),
        by_parent_module: HashMap::new(),
    };
    let mut buf = EdgeBuffer::new(HashSet::new());
    let file_imports = HashMap::new();
    let ctx = ExtendsContext {
        idx: &idx,
        file_imports: &file_imports,
    };
    let candidate = ExtendsCandidate {
        provider: crate::language_provider::provider_for("rust"),
        label: "Struct",
        table_self: "Extends_Struct_Struct",
        child_qn: "demo::Dog",
        raw_base: "Animal",
    };

    let (resolved, unresolved) = resolve_one_extends_base(&ctx, &mut buf, &candidate);
    assert_eq!(resolved, 1);
    assert!(unresolved.is_empty());
    let staged: usize = buf.by_table.values().map(|v| v.len()).sum();
    assert_eq!(
        staged, 1,
        "a successful resolution must stage exactly one edge"
    );
}

#[test]
fn test_resolve_one_extends_base_unknown_target_not_counted_resolved() {
    // Target exists in the index but as a label with no declared
    // Extends_<label>_<target_label> rel table (only same-label
    // Extends_X_X tables are declared — see graph_store::REL_TABLES).
    let mut by_name: HashMap<String, Vec<SymbolEntry>> = HashMap::new();
    by_name.insert(
        "Weird".to_string(),
        vec![SymbolEntry {
            id: "weird_id".to_string(),
            label: "TypeAlias".to_string(),
            qualified_name: "demo::Weird".to_string(),
        }],
    );
    let idx = SymbolIndex {
        by_name,
        by_qn: HashMap::new(),
        by_parent_module: HashMap::new(),
    };
    let mut buf = EdgeBuffer::new(HashSet::new());
    let file_imports = HashMap::new();
    let ctx = ExtendsContext {
        idx: &idx,
        file_imports: &file_imports,
    };
    let candidate = ExtendsCandidate {
        provider: crate::language_provider::provider_for("rust"),
        label: "Struct",
        table_self: "Extends_Struct_Struct",
        child_qn: "demo::Dog",
        raw_base: "Weird",
    };

    let (resolved, unresolved) = resolve_one_extends_base(&ctx, &mut buf, &candidate);
    assert_eq!(
        resolved, 0,
        "no successful insert must not increment resolved"
    );
    assert_eq!(unresolved.len(), 1);
    let staged: usize = buf.by_table.values().map(|v| v.len()).sum();
    assert_eq!(staged, 0, "an unresolved base must not stage any edge");
}

/// A glob import costs what it brings in, not what the graph holds. On 2026-07-04 each one read every symbol of the
/// graph, and a repository with a vendored dependency tree did not end. The members are in `by_parent_module` alone
/// here, so a version that reads the maps of the whole graph finds none (ADR-0066).
#[test]
fn a_glob_import_reads_the_members_of_its_module_alone() {
    let member = |module: &str, name: &str| SymbolEntry {
        id: format!("{module}.py::{name}"),
        label: "Function".to_string(),
        qualified_name: format!("{module}::{name}"),
    };
    let idx = SymbolIndex {
        by_name: HashMap::new(),
        by_qn: HashMap::new(),
        by_parent_module: HashMap::from([
            ("a".to_string(), vec![member("a", "f"), member("a", "g")]),
            ("b".to_string(), vec![member("b", "h")]),
        ]),
    };
    let mut buf = EdgeBuffer::new(HashSet::new());
    assert_eq!(resolve_glob_import(&idx, &mut buf, "caller.py", "a"), 2);
    let rows = &buf.by_table["Imports_File_Function"];
    let reached: Vec<_> = rows.iter().map(|row| row.1.as_str()).collect();
    assert_eq!(reached, ["a.py::f", "a.py::g"]);
}

/// A glob import writes each member at the policy's values for an import
/// match, not at a copy of them (review of #560: `resolve_glob_import`
/// hard-coded `0.9, "import-scope-lookup"` and no test tied it to
/// `confidence_for`).
#[test]
fn a_glob_import_writes_the_policy_values_of_an_import_match() {
    let entry = SymbolEntry {
        id: "src/b.rs::helper".to_string(),
        label: "Function".to_string(),
        qualified_name: "b::helper".to_string(),
    };
    let idx = SymbolIndex {
        by_name: HashMap::from([("helper".to_string(), vec![entry.clone()])]),
        by_qn: HashMap::from([("b::helper".to_string(), entry.clone())]),
        by_parent_module: HashMap::from([("b".to_string(), vec![entry])]),
    };
    let mut buf = EdgeBuffer::new(HashSet::new());
    assert_eq!(resolve_glob_import(&idx, &mut buf, "src/a.rs", "b"), 1);
    let evidence = ambiguity_policy::Evidence::ImportMatch;
    let expected = vec![
        (
            "confidence".to_string(),
            ambiguity_policy::confidence_for(evidence).to_string(),
        ),
        (
            "resolution_method".to_string(),
            format!("'{}'", ambiguity_policy::resolution_label(evidence)),
        ),
    ];
    let rows = &buf.by_table["Imports_File_Function"];
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "src/a.rs");
    assert_eq!(rows[0].1, "src/b.rs::helper");
    assert_eq!(rows[0].2, expected);
}

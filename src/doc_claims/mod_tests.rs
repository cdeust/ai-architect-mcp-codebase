use super::*;

#[test]
fn verdict_names_are_the_wire_names() {
    let names: Vec<&str> = Verdict::ALL.iter().map(|v| v.as_str()).collect();
    assert_eq!(
        names,
        [
            "supported",
            "contradicted",
            "not_found",
            "not_verifiable",
            "rejected_anchor"
        ]
    );
}

#[test]
fn a_row_serializes_every_field_including_an_absent_reason() {
    let row = Row {
        claim: Claim {
            id: "c0".into(),
            text: "8 tests".into(),
            file: "README.md".into(),
            line: 3,
            kind: "test_count".into(),
            subject: String::new(),
            expected: "8".into(),
        },
        outcome: Outcome::new(
            Verdict::Supported,
            None,
            vec![graph_evidence("Q", json!(8))],
        ),
    };
    let v = row.to_json();
    assert_eq!(v["verdict"], "supported");
    assert!(v["reason"].is_null());
    assert_eq!(v["evidence"][0]["query"], "Q");
    assert_eq!(v["line"], 3);
}

#[test]
fn every_supported_kind_is_dispatched() {
    // A kind listed as supported must never fall through to
    // `kind_not_supported_yet`; the dispatch table and the list are one fact.
    let source = include_str!("mod.rs");
    for kind in SUPPORTED_KINDS {
        assert!(
            source.contains(&format!("\"{kind}\" =>")),
            "{kind} has no dispatch arm"
        );
    }
}

/// A repository of `count` test files, each with an enum and a test, and its
/// graph.
fn index_tests(count: usize) -> (tempfile::TempDir, GraphStore) {
    let dir = tempfile::tempdir().expect("a directory");
    let tests = dir.path().join("repo/tests");
    std::fs::create_dir_all(&tests).expect("a test folder");
    for i in 0..count {
        let source = format!("pub enum Kind{i} {{ A, B }}\n#[test]\nfn checks_{i}() {{}}\n");
        std::fs::write(tests.join(format!("t{i}.rs")), source).expect("a source");
    }
    let manifest = "[package]\nname = \"counted\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    std::fs::write(dir.path().join("repo/Cargo.toml"), manifest).expect("a manifest");
    std::fs::write(dir.path().join("repo/README.md"), "text\n").expect("a document");
    let graph = dir.path().join("graph");
    crate::indexer::index_codebase(&dir.path().join("repo"), &graph).expect("an index");
    let store = GraphStore::open_or_create(&graph).expect("a store");
    (dir, store)
}

/// A claim of each kind on each file, true for the present ones.
fn claims_on(files: usize) -> Vec<Claim> {
    let claim = |kind: &str, subject: String, expected: &str| Claim {
        id: subject.clone(),
        text: "text".into(),
        file: "README.md".into(),
        line: 1,
        kind: kind.into(),
        subject,
        expected: expected.into(),
    };
    let of_file = |i: usize| {
        [
            claim("file_exists", format!("tests/t{i}.rs"), ""),
            claim("symbol_exists", format!("tests/t{i}.rs::checks_{i}"), ""),
            claim("symbol_exists", format!("tests/t{i}.rs::gone_{i}"), ""),
            claim("is_public", format!("tests/t{i}.rs::Kind{i}"), ""),
            claim("enum_variant_count", format!("Kind{i}"), "2"),
            claim("test_count", format!("tests/t{i}.rs"), "1"),
        ]
    };
    (0..files).flat_map(of_file).collect()
}

#[test]
fn claims_on_a_hundred_files_take_as_many_queries_as_on_one() {
    let (dir, store) = index_tests(100);
    let count = |files: usize| {
        store.count_queries(|| {
            let root = dir.path().join("repo");
            let report = check_claims(&store, &root, claims_on(files)).expect("a report");
            let counts = report.counts();
            assert_eq!(counts["supported"], 5 * files, "{counts:?}");
            assert_eq!(counts["not_found"], files, "{counts:?}");
        })
    };
    assert_eq!(count(100), count(1));
}

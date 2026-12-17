use super::*;
use crate::clustering;
use crate::indexer;
use crate::parser::Language;
use crate::resolver;
use std::fs;
use std::path::{Path, PathBuf};

fn build_snapshot(tmp: &Path, name: &str, src_lib: &str) -> (PathBuf, PathBuf) {
    let repo = tmp.join(format!("repo_{name}"));
    fs::create_dir_all(repo.join("src")).expect("src");
    fs::write(repo.join("src/lib.rs"), src_lib).expect("lib.rs");

    let graph = tmp.join(format!("graph_{name}"));
    let opts = indexer::IndexOptions {
        language_filter: Some(Language::Rust),
        ..Default::default()
    };
    indexer::index_codebase_with_language(&repo, &graph, &opts).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    clustering::cluster_graph(&store, 1.0).expect("cluster");
    (repo, graph)
}

const LIB_DIFF: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1 +1,2 @@
+pub fn entry(x: i32) -> i32 { double_it(x) }
+fn double_it(x: i32) -> i32 { x * 2 }
";

#[test]
fn clean_change_returns_pass_verdict() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x + 1 }\n";
    let after_src =
        "pub fn entry(x: i32) -> i32 { double_it(x) }\nfn double_it(x: i32) -> i32 { x * 2 }\n";
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: Some(LIB_DIFF),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");

    assert!(res.report.change_scope_complete);
    assert_eq!(res.report.verdict, VerifyVerdict::Pass);
    assert!(res.report.simplification.complexity_findings.is_empty());
    assert!(res.report.simplification.dead_symbols.is_empty());
    assert!(res.report.simplification.clone_groups.is_empty());
    assert_eq!(res.sha256.len(), 64);
}

#[test]
fn complex_nested_function_triggers_simplify_recommended() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x }\n";
    let after_src = r#"
pub fn entry(x: i32) -> i32 {
    overly_complex(x, true, false)
}

pub fn overly_complex(x: i32, a: bool, b: bool) -> i32 {
    let mut acc = 0;
    if x > 0 {
        for i in 0..x {
            if a && b {
                while acc < i {
                    if acc % 2 == 0 || acc % 3 == 0 {
                        acc += 1;
                    } else {
                        acc += 2;
                    }
                }
            }
        }
    }
    acc
}
"#;
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: Some(LIB_DIFF),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds {
                max_cyclomatic: 4,
                max_cognitive: 6,
                max_nesting_depth: 3,
                ..Default::default()
            },
        },
    )
    .expect("verify");

    assert_eq!(res.report.verdict, VerifyVerdict::SimplifyRecommended);
    let finding = res
        .report
        .simplification
        .complexity_findings
        .iter()
        .find(|f| f.name == "overly_complex")
        .expect("overly_complex must be flagged");
    assert!(finding.cyclomatic > 4);
    assert!(finding.cognitive > 6);
    assert!(finding.max_nesting > 3);
}

#[test]
fn structural_ast_clone_and_dead_private_symbol_trigger_simplify_recommended() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x }\n";
    let after_src = r#"
pub fn entry(x: i32) -> i32 {
    compute_left(x) + compute_right(x)
}

pub fn compute_left(alpha: i32) -> i32 {
    let mut sum = 0;
    for idx in 0..alpha {
        if idx % 2 == 0 {
            sum += idx * 3 + 1;
        } else {
            sum += idx * 2 + 5;
        }
    }
    sum
}

pub fn compute_right(beta: i32) -> i32 {
    let mut total = 0;
    for step in 0..beta {
        if step % 2 == 0 {
            total += step * 3 + 1;
        } else {
            total += step * 2 + 5;
        }
    }
    total
}

fn forgotten_dead_helper(v: i32) -> i32 {
    v + 99
}
"#;
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: Some(LIB_DIFF),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds {
                min_clone_nodes: 20,
                ..Default::default()
            },
        },
    )
    .expect("verify");

    assert_eq!(res.report.verdict, VerifyVerdict::SimplifyRecommended);
    assert!(
        !res.report.simplification.clone_groups.is_empty(),
        "alpha-renamed duplicate functions must be detected as a structural AST clone"
    );
    assert!(
        res.report
            .simplification
            .dead_symbols
            .iter()
            .any(|d| d.name == "forgotten_dead_helper"),
        "newly added unreferenced private helper must be flagged as dead: {:?}",
        res.report.simplification.dead_symbols
    );
}

#[test]
fn contradicted_doc_claim_returns_block_verdict() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x }\n";
    let after_src = "pub fn entry(x: i32) -> i32 { secret_helper(x) }\nfn secret_helper(x: i32) -> i32 { x + 1 }\n";
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);
    fs::write(
        after_repo.join("README.md"),
        "The helper `secret_helper` is public.\n",
    )
    .expect("README.md");

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: None,
            base_ref: None,
            head_ref: None,
            doc_claims: vec![Claim {
                id: "doc1".to_string(),
                text: "The helper `secret_helper` is public.".to_string(),
                file: "README.md".to_string(),
                line: 1,
                kind: "is_public".to_string(),
                subject: "src/lib.rs::secret_helper".to_string(),
                expected: "true".to_string(),
            }],
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");

    assert_eq!(res.report.verdict, VerifyVerdict::Block);
    let docs = res.report.doc_claims.expect("doc_claims summary");
    assert_eq!(docs.contradicted.len(), 1);
}

#[test]
fn unresolved_callsite_suppresses_dead_symbol_false_positive() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry() {}\n";
    let after_src = r#"
pub fn entry() {
    let dynamic_obj = unknown_factory();
    dynamic_obj.shadow_hook();
}

fn shadow_hook() -> i32 {
    7
}
"#;
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: None,
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");

    assert!(
        res.report.simplification.dead_symbols.is_empty(),
        "open unresolved CallSite naming shadow_hook must suppress false-positive dead finding: {:?}",
        res.report.simplification.dead_symbols
    );
    assert_eq!(
        res.report.simplification.dead_symbols_suppressed_unresolved, 1,
        "suppression count must be reported honestly"
    );
}

#[test]
fn unsafe_rust_function_triggers_block_via_s2_gate() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x }\n";
    let after_src = "pub fn entry(x: i32) -> i32 { x }\npub unsafe fn raw_escape(ptr: *const i32) -> i32 { *ptr }\n";
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: None,
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");

    assert_eq!(res.report.verdict, VerifyVerdict::Block);
    assert!(!res.report.security_gates.gates_passed);
    assert!(
        res.report
            .security_gates
            .flags
            .iter()
            .any(|f| f.gate == "unsafe_symbol" && f.severity == "critical"),
        "expected S2 critical flag: {:?}",
        res.report.security_gates.flags
    );
}

#[test]
fn canonical_sha256_matches_parsed_json_value_serialization() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x + 1 }\n";
    let after_src = "pub fn entry(x: i32) -> i32 { x + 2 }\n";
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: None,
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");

    let parsed: serde_json::Value = serde_json::from_str(&res.canonical_json).expect("valid json");
    let reserialized = serde_json::to_string(&parsed).expect("reserialize");
    assert_eq!(
        res.canonical_json, reserialized,
        "canonical_json must be BTreeMap key-sorted to match serde_json::Value"
    );
    let digest = hex_lower(&Sha256::digest(reserialized.as_bytes()));
    assert_eq!(res.sha256, digest);
}

#[test]
fn deleted_file_in_diff_is_skipped_cleanly_not_flagged_as_escape() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x + 1 }\n";
    let after_src = "pub fn entry(x: i32) -> i32 { x + 2 }\n";
    let (_, before_graph) = build_snapshot(tmp.path(), "before", before_src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", after_src);

    let diff_text = "\
diff --git a/src/removed.rs b/src/removed.rs
deleted file mode 100644
--- a/src/removed.rs
+++ /dev/null
@@ -1 +0,0 @@
-pub fn gone() {}
";

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: Some(diff_text),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");

    assert!(
        res.report.simplification.files_skipped.is_empty(),
        "deleted file must not be misreported as path escape: {:?}",
        res.report.simplification.files_skipped
    );
}

#[test]
fn invalid_thresholds_and_conflicting_diff_inputs_fail_closed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src = "pub fn entry() {}\n";
    let (_, before_graph) = build_snapshot(tmp.path(), "before", src);
    let (after_repo, after_graph) = build_snapshot(tmp.path(), "after", src);
    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");

    let bad_threshold = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: None,
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds {
                max_cyclomatic: 0,
                ..Default::default()
            },
        },
    );
    assert!(bad_threshold.is_err());

    let both_inputs = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: Some("--- a/x.rs\n+++ b/x.rs\n"),
            base_ref: Some("HEAD~1"),
            head_ref: Some("HEAD"),
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    );
    assert!(both_inputs.is_err());
}

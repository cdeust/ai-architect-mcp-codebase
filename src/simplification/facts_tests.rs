//! Facts of `codebase_verify` on shapes of code that a name alone hides.

use super::tests_extra::build_lang_snapshot;
use super::*;
use crate::parser::Language;

/// The report on a change of one Rust file from `before` to `after`.
fn verify_rust_change(before: &str, after: &str) -> CodebaseVerifyReport {
    let tmp = tempfile::tempdir().expect("tempdir");
    let snapshot = |name: &str, source: &str| {
        build_lang_snapshot(tmp.path(), name, "src/lib.rs", source, Language::Rust)
    };
    let (_, before_graph) = snapshot("before", before);
    let (repo, after_graph) = snapshot("after", after);
    let options = VerifyOptions {
        before_graph_path: &before_graph,
        after_graph_path: &after_graph,
        codebase_path: &repo,
        diff_text: Some("--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1 +1 @@\n-a\n+b\n"),
        base_ref: None,
        head_ref: None,
        doc_claims: Vec::new(),
        thresholds: SimplificationThresholds::default(),
    };
    let before = GraphStore::open_or_create(&before_graph).expect("open before");
    let after = GraphStore::open_or_create(&after_graph).expect("open after");
    verify(&before, &after, &options).expect("verify").report
}

/// The name of a `#[cfg]` twin holds its condition, and this one has a comma.
#[test]
fn a_function_that_calls_itself_is_no_cycle_whatever_its_name() {
    let report = verify_rust_change(
        "pub fn start() -> u32 { 1 }\n",
        "pub fn start() -> u32 { 1 }\n\
         #[cfg(any(unix, windows))]\n\
         pub fn fact(n: u32) -> u32 { if n <= 1 { 1 } else { n * fact(n - 1) } }\n\
         #[cfg(not(any(unix, windows)))]\n\
         pub fn fact(n: u32) -> u32 { n }\n",
    );
    assert_eq!(
        report.semantic_diff.new_cycles, 1,
        "{:?}",
        report.changed_symbols
    );
    assert_eq!(report.verdict, VerifyVerdict::Pass, "{:?}", report.reasons);
}

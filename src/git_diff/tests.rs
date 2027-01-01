use super::*;

/// A diff whose symbols could not be read has no analysis: `no-known-gap` or `lower-bound`, it would speak of a graph
/// that nothing was read of. A store with no schema fails every query.
#[test]
fn a_failed_query_is_an_error() {
    let dir = tempfile::Builder::new()
        .prefix("git_diff_noschema")
        .tempdir()
        .unwrap();
    let store = GraphStore::open_or_create(&dir.path().join("db")).unwrap();
    let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,1 @@\n-x\n+y\n";
    let failed = analyze_diff(&store, diff).unwrap_err();
    assert!(failed.contains("Table File does not exist"), "{failed}");
}

#[test]
fn test_analyze_diff_on_empty_graph() {
    // source: issue #21 — a fixed `temp_dir().join("git_diff_test")` path
    // collides under default parallel `cargo test` execution (two test
    // threads racing the embedded DB's file lock on the same path).
    // tempfile::TempDir allocates a process- and call-unique directory
    // (mirrors the #13-fix pattern in tests/lbug_bulk_investigation.rs),
    // so no two test invocations can ever share a path.
    let dir = tempfile::Builder::new()
        .prefix("git_diff_test")
        .tempdir()
        .unwrap();
    let db_path = dir.path().join("testdb");

    let store = GraphStore::open_or_create(&db_path).unwrap();
    store.create_schema().unwrap();

    let diff = "\
diff --git a/src/main.rs b/src/main.rs
--- a/src/main.rs
+++ b/src/main.rs
@@ -10,2 +10,3 @@ fn main() {
     let x = 1;
+    let y = 2;
     let z = 3;
";
    let result = analyze_diff(&store, diff).unwrap();
    assert_eq!(result.files_changed, 1);
    // No symbols in an empty graph
    assert!(result.symbols_affected.is_empty());
    assert_eq!(result.risk_score, 0.0);
    // Issue #446: zero symbols for a non-empty diff is never `no-known-gap`.
    assert_eq!(result.epistemic, "lower-bound");
    assert_eq!(
        result.epistemic_reasons.len(),
        1,
        "{:?}",
        result.epistemic_reasons
    );
    assert!(result.epistemic_reasons[0].starts_with("src/main.rs: no indexed File"));
}

#[test]
fn test_git_ref_with_dash_rejected() {
    // source: C2 fix — refs starting with `-` would be interpreted by git
    // as option flags (e.g. `--upload-pack=rm -rf ~`, `-c core.fsmonitor=...`).
    // Both base_ref and head_ref must be rejected before reaching Command::new.
    //
    // source: issue #21 — a fixed `temp_dir().join("git_ref_validate_test")`
    // path collides under default parallel `cargo test` execution; use a
    // unique-per-call tempfile::TempDir (matches the #13-fix pattern in
    // tests/lbug_bulk_investigation.rs).
    let dir = tempfile::Builder::new()
        .prefix("git_ref_validate_test")
        .tempdir()
        .unwrap();
    let db_path = dir.path().join("testdb");
    let store = GraphStore::open_or_create(&db_path).unwrap();
    store.create_schema().unwrap();

    let err = analyze_git_diff(&store, dir.path(), "--upload-pack=rm", "HEAD")
        .expect_err("must reject dash-prefixed base_ref");
    assert!(err.contains("invalid_ref"), "got: {err}");

    let err2 = analyze_git_diff(&store, dir.path(), "main", "-c")
        .expect_err("must reject dash-prefixed head_ref");
    assert!(err2.contains("invalid_ref"), "got: {err2}");

    let err3 = analyze_git_diff(&store, dir.path(), "", "HEAD").expect_err("must reject empty ref");
    assert!(err3.contains("invalid_ref"), "got: {err3}");
}

/// Claude review of PR #482: a non-empty diff with no readable section
/// (a colored paste) is no empty change.
#[test]
fn unreadable_diff_text_is_a_lower_bound() {
    let dir = tempfile::Builder::new()
        .prefix("git_diff_color")
        .tempdir()
        .unwrap();
    let store = GraphStore::open_or_create(&dir.path().join("db")).unwrap();
    store.create_schema().unwrap();
    let colored = "\u{1b}[1mdiff --git a/m.rs b/m.rs\u{1b}[m\n\u{1b}[36m@@ -1 +1 @@\u{1b}[m\n";
    let result = analyze_diff(&store, colored).unwrap();
    assert_eq!(result.epistemic, "lower-bound");
    assert_eq!(
        result.coverage_gap_count, 1,
        "{:?}",
        result.epistemic_reasons
    );
    // `diff -ru` without `-N`: a one-sided file is an `Only in` line.
    let only = "--- old/m.rs\t2026-01-01\n+++ new/m.rs\t2026-01-02\n@@ -1 +1 @@\n-x\n+y\n\
                    Only in new/src: added.rs\n";
    let result = analyze_diff(&store, only).unwrap();
    assert_eq!(result.epistemic, "lower-bound");
    assert!(
        result
            .epistemic_reasons
            .iter()
            .any(|r| r.contains("Only in")),
        "{:?}",
        result.epistemic_reasons
    );
    // A `diff -r` made only of `Only in` lines: one reason, `lower-bound`.
    let result = analyze_diff(&store, "Only in new/src: added.rs\n").unwrap();
    assert_eq!(result.epistemic, "lower-bound");
    assert_eq!(
        result.epistemic_reasons.len(),
        1,
        "{:?}",
        result.epistemic_reasons
    );
    assert!(result.epistemic_reasons[0].contains("Only in"));
    // Real `git diff` output whose sections change no line is readable:
    // a chmod, an empty new file, and the empty diff are all `no-known-gap`.
    for text in [
        "",
        "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n",
        "diff --git a/e.rs b/e.rs\nnew file mode 100644\nindex 0000000..e69de29\n",
    ] {
        let result = analyze_diff(&store, text).unwrap();
        assert_eq!(
            result.epistemic, "no-known-gap",
            "{text:?}: {:?}",
            result.epistemic_reasons
        );
    }
}

/// Claude review of PR #482: `analyze_diff` merges repeated paths.
#[test]
fn analyze_diff_counts_a_repeated_path_once() {
    let dir = tempfile::Builder::new()
        .prefix("git_diff_merge")
        .tempdir()
        .unwrap();
    let store = GraphStore::open_or_create(&dir.path().join("db")).unwrap();
    store.create_schema().unwrap();
    let section = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1,1 +1,1 @@\n-a\n+b\n";
    let result = analyze_diff(&store, &section.repeat(2)).unwrap();
    assert_eq!(result.files_changed, 1);
    assert_eq!(
        result.coverage_gap_count, 1,
        "{:?}",
        result.epistemic_reasons
    );
}

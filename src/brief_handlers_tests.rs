use super::*;
use crate::analyze_handlers::run_analyze_codebase;
use crate::graph_freshness;
use std::fs;

fn build_fixture(tmp: &Path) -> (PathBuf, PathBuf) {
    let repo = tmp.join("repo");
    fs::create_dir_all(repo.join("src")).expect("src");
    fs::write(
        repo.join("src/lib.rs"),
        "pub fn alpha() -> i32 { beta() }\npub fn beta() -> i32 { 42 }\n",
    )
    .expect("lib.rs");
    let out = tmp.join("out");
    fs::create_dir_all(&out).expect("out");
    let resp = run_analyze_codebase(&json!({
        "path": repo.to_string_lossy(),
        "output_dir": out.to_string_lossy(),
        "language": "rust",
        "lsp": false,
        "dependency_scope": "none"
    }));
    assert_eq!(resp["status"], "ok", "analyze fixture failed: {resp}");
    (out.join("graph"), out)
}

#[test]
fn handler_returns_brief_with_freshness_and_writes_no_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (graph, out) = build_fixture(tmp.path());
    let before_entries: Vec<_> = fs::read_dir(&out)
        .expect("read_dir")
        .map(|e| e.expect("entry").file_name())
        .collect();

    let resp = run_build_codebase_brief(&json!({
        "graph_path": graph.to_string_lossy(),
        "intent": "Modify `alpha` behavior",
        "commit_sha": "deadbeef1234"
    }));

    assert_eq!(resp["status"], "ok", "unexpected error: {resp}");
    assert_eq!(resp["tool"], "build_codebase_brief");
    assert_eq!(resp["schema_version"], codebase_brief::BRIEF_SCHEMA_VERSION);
    assert!(resp.get(graph_freshness::RESPONSE_KEY).is_some());
    assert_eq!(resp["brief"]["provenance"]["commit_sha"], "deadbeef1234");
    assert!(resp["brief_sha256"].as_str().unwrap_or("").len() == 64);
    let reserialized = serde_json::to_string(&resp["brief"]).expect("reserialize brief");
    assert_eq!(
        resp["brief_bytes"].as_u64(),
        Some(reserialized.len() as u64),
        "brief_bytes must match canonical compact JSON of returned brief"
    );

    let after_entries: Vec<_> = fs::read_dir(&out)
        .expect("read_dir")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(
        before_entries, after_entries,
        "build_codebase_brief must not create any files in output_dir"
    );
}

#[test]
fn handler_rejects_missing_coverage_sidecar() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (graph, out) = build_fixture(tmp.path());
    fs::remove_file(coverage::coverage_path(&out)).expect("remove coverage");

    let resp = run_build_codebase_brief(&json!({
        "graph_path": graph.to_string_lossy()
    }));
    assert_eq!(resp["status"], "error");
    assert_eq!(resp["reason"], "codebase_brief_failed");
    assert!(resp.get(graph_freshness::RESPONSE_KEY).is_some());
}

#[test]
fn handler_rejects_non_hex_commit_sha() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (graph, _) = build_fixture(tmp.path());

    let resp = run_build_codebase_brief(&json!({
        "graph_path": graph.to_string_lossy(),
        "commit_sha": "--all"
    }));
    assert_eq!(resp["status"], "error");
    assert!(resp["message"]
        .as_str()
        .unwrap_or("")
        .contains("invalid commit_sha"));

    // Oversized hex string (>64 chars) must also be rejected.
    let huge_sha = "a".repeat(5_000);
    let resp = run_build_codebase_brief(&json!({
        "graph_path": graph.to_string_lossy(),
        "commit_sha": huge_sha
    }));
    assert_eq!(resp["status"], "error");
    assert!(resp["message"]
        .as_str()
        .unwrap_or("")
        .contains("invalid commit_sha"));
}

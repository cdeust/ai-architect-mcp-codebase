//! `detect_changes` with `base_graph_path` (issue #319): the base snapshot's
//! side of a comparison between two refs, each read against the graph
//! indexed at that ref (`git_diff::compare_snapshots`).

use crate::git_diff;
use crate::graph_cache;
use crate::graph_store::GraphStore;
use serde_json::{Map, Value};
use std::path::Path;

/// `detect_changes` with `base_graph_path` (issue #319): the refs' diff read
/// against the head graph and against the base graph. It compares two refs
/// of one repository, so it takes `codebase_path`, never `diff_text`.
pub(super) fn compare_with_base(
    store: &GraphStore,
    base_graph: &str,
    args: &Map<String, Value>,
    (base_ref, head_ref): (&str, &str),
) -> Result<git_diff::SnapshotComparison, String> {
    if args.get("diff_text").is_some() {
        return Err(
            "base_graph_path compares two refs: give codebase_path with base_ref/head_ref, \
             not diff_text"
                .to_string(),
        );
    }
    let repo = args
        .get("codebase_path")
        .and_then(|v| v.as_str())
        .ok_or("base_graph_path requires codebase_path")?;
    let repo_path = Path::new(repo);
    if !repo_path.exists() {
        return Err(format!("codebase_path does not exist: {repo}"));
    }
    let base_path = Path::new(base_graph);
    if !base_path.exists() {
        return Err(format!("base_graph_path does not exist: {base_graph}"));
    }
    let base_store = graph_cache::open_cached(base_path)?;
    let refs = git_diff::RefRange {
        codebase_path: repo_path,
        base_ref,
        head_ref,
    };
    git_diff::compare_snapshots(store, &base_store, &refs)
}

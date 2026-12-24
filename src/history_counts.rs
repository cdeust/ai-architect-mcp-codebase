// history_counts: the node and relationship totals of an on-disk graph as the
// history and indexing responses report them (issues #338, #361).

use crate::{artifact, graph_store, indexer, indexing_handlers::coverage_summary_for_graph};
use serde_json::{json, Value};
use std::path::Path;

/// The count fields of a response whose graph is already in place (issue
/// #361): the three totals, or `counts_unavailable` with the reason when the
/// graph cannot be read, for example while a running request holds its handle
/// (`graph_handle_in_use`). A total that was not read is never reported as
/// zero, since zero reads as an empty graph.
pub(crate) fn count_fields(graph_dir: &Path) -> Value {
    match try_graph_counts(graph_dir) {
        Ok(c) => json!({
            "node_count": c.nodes,
            "edge_count": c.edges,
            "call_site_target_count": c.call_site_targets,
        }),
        Err(e) => json!({ "counts_unavailable": e }),
    }
}

/// Merges the fields of `extra` (an object) into `resp`.
pub(crate) fn merge_fields(resp: &mut Value, extra: Value) {
    if let (Some(target), Value::Object(fields)) = (resp.as_object_mut(), extra) {
        target.extend(fields);
    }
}

/// Node and relationship totals, or the reason when the graph cannot be opened
/// or queried.
pub(crate) fn try_graph_counts(graph_dir: &Path) -> Result<graph_store::GraphCounts, String> {
    if !graph_dir.exists() {
        return Err(format!("graph not found: {}", graph_dir.display()));
    }
    graph_store::GraphStore::open_or_create(graph_dir)?.graph_counts()
}

/// The answer of an imported graph that was brought to the working tree.
pub(super) fn filled(
    graph_dir: &Path,
    meta: &artifact::ArtifactMeta,
    info: &artifact::StaleInfo,
    fill: &indexer::FillResult,
) -> Value {
    let fill_method = match fill.method {
        indexer::FillMethod::GitDiff => "git_diff",
        indexer::FillMethod::ContentHash => "content_hash",
    };
    let mut resp = json!({
        "stage": 3,
        "status": "ok",
        "tool": "index_codebase",
        "source": "artifact_bootstrap_fill",
        "graph_state": "filled_to_working_tree",
        "graph_path": graph_dir.to_string_lossy(),
        "artifact_commit": meta.commit,
        "artifact_tool_version": meta.tool_version,
        "head_sha": info.head_sha,
        "fill_method": fill_method,
        "changed": fill.result.changed,
        "added": fill.result.added,
        "deleted": fill.result.deleted,
        "renamed": fill.result.renamed,
        "unchanged": fill.result.unchanged,
        "files_reparsed": fill.result.files_reparsed,
        "fill_elapsed_ms": fill.result.elapsed_ms,
    });
    merge_fields(&mut resp, count_fields(graph_dir));
    if let Some(behind) = info.commits_behind {
        resp["artifact_commits_behind"] = json!(behind);
    }
    // Coverage (issue #57): refreshed by the fill (carry-forward + reparsed gaps).
    resp["coverage"] = coverage_summary_for_graph(graph_dir);
    resp
}

#[cfg(test)]
mod graph_counts_tests {
    use super::try_graph_counts;

    #[test]
    fn a_missing_graph_path_is_an_error_and_is_not_created() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let missing = tmp.path().join("no-such-graph");
        assert!(try_graph_counts(&missing).is_err());
        assert!(!missing.exists(), "a read must not create a graph");
    }
}

//! Stage 3c — the `cluster_graph` tool.

use crate::clustering::{self, ClusterMembership};
use crate::decisions::paging::Source;
use crate::graph_store::GraphStore;
use crate::response_budget::{page_answer, MAX_RESPONSE_CHARS};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) fn run_cluster_graph(arguments: &Value) -> Value {
    match do_cluster_graph(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "stage": 3, "status": "error", "reason": "cluster_failed", "message": msg
        }),
    }
}

pub(crate) fn do_cluster_graph(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let graph_str = args
        .get("graph_path")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'graph_path'")?;
    let resolution = args.get("resolution_param").and_then(Value::as_f64);

    let graph_path = Path::new(graph_str);
    if !graph_path.exists() {
        return Err(format!("graph_path does not exist: {graph_str}"));
    }

    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);

    let store = GraphStore::open_or_create(graph_path)?;
    let mut body = json!({ "stage": 3, "status": "ok", "tool": "cluster_graph" });
    let missing = |why: &str| {
        Err(format!(
            "clusters_missing: {why}; call cluster_graph with offset 0 first"
        ))
    };
    // A later page reads what the first call persisted: clustering again would
    // cost the whole pass for each page.
    match clustering::page_request(&store, offset, resolution)?.decide()? {
        Source::Prepare => {
            let result = clustering::cluster_graph(&store, resolution.unwrap_or(1.0))?;
            body["community_count"] = json!(result.communities);
            body["modularity"] = json!(format!("{:.6}", result.modularity));
            body["process_count"] = json!(result.processes);
            body["elapsed_ms"] = json!(result.elapsed_ms);
        }
        Source::Kept => {}
        Source::Missing => return missing("the graph has no clusters"),
        Source::OtherRequest => {
            return missing(
                "the clusters are of another resolution_param, or the graph does not say of which",
            )
        }
    }
    let memberships = clustering::collect_cluster_memberships(&store)?;
    body["clusters"] = memberships.iter().map(cluster_row).collect();
    body["total_memberships"] = json!(memberships.len());
    page_answer(&mut body, &["clusters"], offset, MAX_RESPONSE_CHARS)?;
    Ok(body)
}

fn cluster_row(of: &ClusterMembership) -> Value {
    json!({
        "qualified_name": of.qualified_name,
        "community_id": of.community_id,
        "qn": of.qualified_name,
        "cluster_id": of.cluster_id,
    })
}

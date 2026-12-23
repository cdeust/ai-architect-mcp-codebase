//! The first frame of ZERA (docs/protocols/ZERA-spec.md §4.2, layer 0) over the graph of real code: this repository's
//! Python scripts, indexed and resolved.
//!
//! * The content hash names the graph: two runs of the indexer over the same source give the same one.
//! * A client that has the graph is told so, and is sent the manifest alone.
//! * The manifest counts the graph and does not list it, so it is under a hundredth of the JSON that it spares.
//!
//! Until ADR-0066 this read a directory of one developer's machine, and nothing ran it.

use ai_architect_mcp::graph_store::{GraphStore, REL_TABLES};
use ai_architect_mcp::{indexer, parser::Language, resolver};
use std::path::Path;
use zera::{hello, EdgeRef, GraphState, HelloRequest, NodeRef};

/// The canonical state of the graph that the store holds.
fn graph_state_from_store(store: &GraphStore) -> GraphState {
    let labels = &[
        "File",
        "Directory",
        "Module",
        "Function",
        "Method",
        "Struct",
        "Enum",
        "Variant",
        "Trait",
        "Constant",
        "TypeAlias",
        "Import",
        "CallSite",
    ];
    let nodes: Vec<NodeRef> = iter_nodes_by_labels(store, labels)
        .into_iter()
        .map(|(label, id, _qn)| NodeRef { id, label })
        .collect();
    let edges: Vec<EdgeRef> = iter_edges(store)
        .into_iter()
        .map(|(from, to, kind)| EdgeRef {
            from,
            to,
            kind: kind.to_string(),
        })
        .collect();
    GraphState::new(nodes, edges)
}

/// Test helper: iterate every node carrying one of the given labels, returning
/// (label, id, qualified_name_or_path). Uses only GraphStore's public query
/// surface — kept here, beside its sole caller, rather than as production API
/// (it has exactly one use: building the zera GraphState for this test).
/// The schema knows which QN/path column each label exposes (File→path,
/// Import/CallSite→id, Commit→sha, everything else→qualified_name).
fn iter_nodes_by_labels(store: &GraphStore, labels: &[&str]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for label in labels {
        let qn_col = match *label {
            "File" | "Directory" => "path",
            "Import" | "CallSite" => "id",
            "Commit" => "sha",
            _ => "qualified_name",
        };
        let cypher = format!("MATCH (n:{label}) RETURN n.id, n.{qn_col}");
        for row in store.execute_query(&cypher).expect("query").rows {
            out.push((label.to_string(), row[0].clone(), row[1].clone()));
        }
    }
    out
}

/// Test helper: iterate every resolution-or-structural edge in the graph,
/// returning (from_id, to_id, rel_table_name). Public-API only; see
/// `iter_nodes_by_labels` for why it lives here.
fn iter_edges(store: &GraphStore) -> Vec<(String, String, &'static str)> {
    let mut out = Vec::new();
    for (rel, _, _) in REL_TABLES {
        let cypher = format!("MATCH (a)-[r:{rel}]->(b) RETURN a.id, b.id");
        for row in store.execute_query(&cypher).expect("query").rows {
            out.push((row[0].clone(), row[1].clone(), *rel));
        }
    }
    out
}

/// The state of the graph that one run of the indexer and of the resolver makes of the scripts.
fn indexed_scripts() -> GraphState {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
    let tmp = tempfile::tempdir().expect("tempdir");
    let graph = tmp.path().join("graph");
    let options = indexer::IndexOptions {
        language_filter: Some(Language::Python),
        ..indexer::IndexOptions::default()
    };
    indexer::index_codebase_with_language(&source, &graph, &options).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    graph_state_from_store(&store)
}

#[test]
fn hello_names_the_graph_by_its_content_and_spares_a_client_that_has_it() {
    let state = indexed_scripts();
    assert_eq!(
        state.content_id(),
        indexed_scripts().content_id(),
        "two runs over the same source"
    );

    let cold = hello(&state, &HelloRequest::default());
    let known = HelloRequest {
        cached_graph_ids: vec![state.content_id()],
        ..HelloRequest::default()
    };
    let warm = hello(&state, &known);
    assert!(!cold.cache_hit && warm.cache_hit);
    assert_eq!(cold.graph_id, warm.graph_id);
    assert_eq!(
        (cold.node_count, cold.edge_count),
        (state.nodes.len(), state.edges.len())
    );
    assert!(
        warm.manifest_bytes < cold.baseline_json_bytes / 100,
        "a manifest of {} bytes for a graph of {} bytes of JSON",
        warm.manifest_bytes,
        cold.baseline_json_bytes
    );
}

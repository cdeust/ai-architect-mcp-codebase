// token_surface_bench — falsifiable token-efficiency benchmark (issue #56).
//
// Runs a FIXED 5-query structural workload against a deterministic fixture repo,
// driving the REAL library (indexer → resolver → clustering → search) and the
// REAL `token_surface` renderer the MCP tools use — so the shapes measured here
// are the shapes the tools emit, not a re-implementation. For each query it
// serializes the tool response three ways and counts characters (the token
// proxy; ~4 chars ≈ 1 token, reported alongside):
//   * current JSON  — array of objects (today's default),
//   * tabular       — columns declared once + rows as arrays,
//   * ids           — bare identifiers.
//
// Two comparisons are reported:
//   (a) ids/tabular vs current JSON on the SAME queries — the issue's ≥30%
//       reduction criterion.
//   (b) the compact graph-tool total vs a SCRIPTED grep/read transcript for the
//       same questions — the CBM-style "graph vs files" marketing ratio. (b) is a
//       simulation of what a file-exploring agent would consume, NOT a live agent.
//
// Writes benchmarks/token_surface/results.json (reproducible: the fixture is
// generated in-code) and prints a summary.

use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::indexer::{self, IndexOptions};
use ai_architect_mcp::{clustering, resolver};
use std::path::Path;

mod fixture;
mod measure;
mod report;
mod transcript;

use fixture::write_fixture;
use measure::{
    measure_impact, measure_processes, measure_query_functions, measure_search, Measured,
};
use report::{build_results, write_and_print, Totals};
use transcript::simulate_grep_read;

fn main() {
    let tmp = tempfile::Builder::new()
        .prefix("token_surface_bench_")
        .tempdir()
        .expect("temp dir");
    let repo = tmp.path().join("repo");
    write_fixture(&repo);

    let (store, graph) = index_fixture(tmp.path(), &repo);
    let measured = run_workload(&store, &graph);
    let totals = Totals::of(&measured);
    // ---- (b) graph tools vs scripted grep/read transcript -----------------
    let files_chars = simulate_grep_read(&repo, &measured);
    let results = build_results(&measured, &totals, files_chars);
    write_and_print(&results, &totals, files_chars);
}

/// Indexes, resolves and clusters the fixture repo; returns the opened store
/// and the graph path.
fn index_fixture(root: &Path, repo: &Path) -> (GraphStore, std::path::PathBuf) {
    let out = root.join("out");
    std::fs::create_dir_all(&out).expect("mk out");
    let graph = out.join("graph");
    indexer::index_codebase_with_language(repo, &graph, &IndexOptions::default()).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open graph");
    resolver::resolve_graph(&store).expect("resolve");
    // cluster_graph runs community detection AND process tracing (it calls
    // trace_processes internally), so get_processes has data afterward.
    clustering::cluster_graph(&store, 1.0).expect("cluster");
    (store, graph)
}

/// The fixed 5-query structural workload.
fn run_workload(store: &GraphStore, graph: &Path) -> Vec<Measured> {
    vec![
        measure_search(
            store,
            graph,
            "process",
            "Q1: find functions matching 'process'",
        ),
        measure_query_functions(store, "Q2: list every function's qualified name"),
        measure_processes(store, "Q3: list all execution processes"),
        measure_impact(
            store,
            "core::core_process",
            "Q4: who depends on core_process?",
        ),
        measure_search(store, graph, "config", "Q5: find symbols matching 'config'"),
    ]
}

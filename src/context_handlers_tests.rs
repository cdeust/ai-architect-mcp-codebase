//! What `get_context` says of the relations it lists.

use super::do_get_context;
use crate::{graph_store::GraphStore, indexer, resolver};

/// The boundary and the reasons of the answer on `symbol`, for a repository of one file.
fn said_of(symbol: &str, (file, text): (&str, &str)) -> (String, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (sources, graph) = (dir.path().join("src"), dir.path().join("graph"));
    std::fs::create_dir(&sources).expect("mkdir");
    std::fs::write(sources.join(file), text).expect("write");
    indexer::index_codebase(&sources, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    drop(store);
    let asked = serde_json::json!({ "graph_path": graph, "qualified_name": symbol });
    let answer = do_get_context(&asked).expect("the context");
    let status = answer["epistemic"].as_str().unwrap_or_default().to_string();
    (status, answer["epistemic_reasons"].to_string())
}

/// The language decides alone: the same symbol is `exact` in Rust.
#[test]
fn the_context_of_a_cobol_symbol_is_a_lower_bound() {
    let program = "program-id. a. procedure division.\nidle. exit.\n";
    let (status, why) = said_of("A.CBL::A::IDLE", ("A.CBL", program));
    assert_eq!(status, "lower-bound");
    assert!(why.contains("target is COBOL"), "{why}");
}

/// The language decides alone: the same method is `exact` in Rust.
#[test]
fn the_context_of_a_csharp_symbol_is_a_lower_bound() {
    let (status, why) = said_of("A.cs::A::Idle", ("A.cs", "class A { void Idle() { } }\n"));
    assert_eq!(status, "lower-bound");
    assert!(why.contains("target is C#"), "{why}");
    let (status, why) = said_of("a.rs::idle", ("a.rs", "fn idle() {}\n"));
    assert_eq!((status.as_str(), why.as_str()), ("exact", "[]"));
}

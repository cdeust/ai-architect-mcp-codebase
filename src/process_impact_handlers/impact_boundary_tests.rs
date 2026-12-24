//! `get_impact` never answers `exact` of a graph that it could not read, its own or a sibling (ADR-0061).

use super::super::impact::{do_get_impact, run_get_impact};
use super::*;
use std::path::PathBuf;

/// A repository of one file, indexed and resolved.
fn index(root: &Path, name: &str, source: &str) -> PathBuf {
    let sources = root.join(name).join("src");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::write(sources.join("lib.rs"), source).unwrap();
    let graph = root.join(name).join("graph");
    crate::indexer::index_codebase(&sources, &graph).expect("index");
    let store = graph_store::GraphStore::open_or_create(&graph).expect("open");
    crate::resolver::resolve_graph(&store).expect("resolve");
    graph
}

/// Takes from the graph a column that its call sites are read by.
fn damage(graph: &Path) {
    let store = graph_store::GraphStore::open_or_create(graph).expect("open");
    let drop_column = "ALTER TABLE CallSite DROP callee_name";
    store.execute_query(drop_column).expect("damage");
}

fn reasons(answer: &Value) -> Vec<&str> {
    let reasons = answer["epistemic_reasons"].as_array().expect("reasons");
    reasons.iter().filter_map(Value::as_str).collect()
}

#[test]
fn a_sibling_that_does_not_answer_makes_the_impact_a_lower_bound() {
    let tmp = tempfile::tempdir().unwrap();
    let graph = index(tmp.path(), "own", "pub fn pay() -> bool {\n    true\n}\n");
    let silent = index(tmp.path(), "silent", "pub fn shop() {}\n");
    let ask = |siblings: Value| {
        let mut asked = json!({ "graph_path": graph, "qualified_name": "lib.rs::pay" });
        asked["sibling_graphs"] = siblings;
        do_get_impact(&asked).expect("impact")
    };
    let answered = ask(json!([silent]));
    assert!(answered.get("sibling_graphs_skipped").is_none());
    assert_eq!(answered["foreign_callers_total"], 0);
    let unanswered = |answer: &Value| {
        let mut said = reasons(answer).into_iter();
        said.any(|it| it.starts_with("1 sibling graph(s) did not answer"))
    };
    assert!(!unanswered(&answered), "{answered}");

    damage(&silent);
    let absent = tmp.path().join("absent");
    for sibling in [&silent, &absent] {
        let answer = ask(json!([sibling]));
        assert_eq!(answer["sibling_graphs_skipped"], json!([sibling]));
        assert_eq!(answer["epistemic"], "lower-bound", "{answer}");
        assert!(unanswered(&answer), "{answer}");
    }
}

#[test]
fn a_graph_that_cannot_be_read_has_no_impact() {
    let tmp = tempfile::tempdir().unwrap();
    let graph = index(tmp.path(), "own", "pub fn pay() -> bool {\n    true\n}\n");
    damage(&graph);
    let answer = run_get_impact(&json!({ "graph_path": graph, "qualified_name": "lib.rs::pay" }));
    assert_eq!(answer["status"], "error", "{answer}");
    let said = answer["message"].as_str().unwrap();
    assert!(said.contains("callee_name"), "{said}");
    assert!(answer.get("epistemic").is_none());
}

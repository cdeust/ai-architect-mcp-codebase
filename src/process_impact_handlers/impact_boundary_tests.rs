//! `get_impact` never answers `exact` of a graph that it could not read, its own or a sibling (ADR-0061).

use super::super::impact::{do_get_impact, run_get_impact};
use super::*;
use std::path::PathBuf;

/// A repository of one Rust file, indexed and resolved.
fn index(root: &Path, name: &str, source: &str) -> PathBuf {
    index_file(root, name, ("lib.rs", source))
}

/// A repository of one file, given as its name and its text. Its coverage is saved beside the graph, as
/// `index_codebase` does for a user: without that record every answer is a lower bound already.
fn index_file(root: &Path, name: &str, (file, source): (&str, &str)) -> PathBuf {
    let sources = root.join(name).join("src");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::write(sources.join(file), source).unwrap();
    let graph = root.join(name).join("graph");
    let indexed = crate::indexer::index_codebase(&sources, &graph).expect("index");
    let coverage = crate::indexer::coverage::coverage_path(&root.join(name));
    crate::indexer::coverage::save(&coverage, &indexed.coverage).expect("coverage");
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

/// The id of a Java method ends in a number, which no call of another repository spells.
#[test]
fn a_sibling_that_calls_a_numbered_symbol_makes_the_impact_a_lower_bound() {
    let tmp = tempfile::tempdir().unwrap();
    let library = "public class Till {\n  public static boolean pay() { return true; }\n}\n";
    let shop = "class Shop {\n  void sell() { Till.pay(); }\n}\n";
    let graph = index_file(tmp.path(), "own", ("Till.java", library));
    let sibling = index_file(tmp.path(), "shop", ("Shop.java", shop));
    let pay = json!({ "graph_path": graph, "qualified_name": "Till.java::Till::pay#1" });
    let alone = do_get_impact(&pay).expect("impact");
    assert_eq!(alone["epistemic"], "exact", "{alone}");

    let mut asked = pay;
    asked["sibling_graphs"] = json!([sibling]);
    let answer = do_get_impact(&asked).expect("impact");
    assert_eq!(answer["foreign_callers_total"], 1, "{answer}");
    assert_eq!(answer["epistemic"], "lower-bound", "{answer}");
    let crossed = |it: &&str| it.starts_with("1 cross-repo caller(s)");
    assert!(reasons(&answer).iter().any(crossed), "{answer}");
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

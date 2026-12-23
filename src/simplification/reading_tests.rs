//! What an answer over more symbols asks of the graph, and of a file.

use super::ast_metrics::{find_functions, parse_source_tree};
use super::*;
use crate::parser::Language;

/// A graph of `src/lib.rs` whose functions `f0`, `f1`... call nothing.
fn store_of_functions(count: usize) -> (tempfile::TempDir, GraphStore) {
    let dir = tempfile::tempdir().expect("a directory");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(repo.join("src")).expect("a source folder");
    let source: String = (0..count).map(|i| format!("fn f{i}() {{}}\n")).collect();
    std::fs::write(repo.join("src/lib.rs"), source).expect("a source");
    let graph = dir.path().join("graph");
    crate::indexer::index_codebase(&repo, &graph).expect("an index");
    let store = GraphStore::open_or_create(&graph).expect("a store");
    (dir, store)
}

/// `src/lib.rs::f0` to the last of `count`, with their label.
fn added(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|i| ("Function".to_string(), format!("src/lib.rs::f{i}")))
        .collect()
}

#[test]
fn a_thousand_added_symbols_take_as_many_queries_as_one() {
    let (_dir, store) = store_of_functions(1_000);
    let count = |symbols: usize| {
        let added = added(symbols);
        store.count_queries(|| {
            let dead = dead_code::find_new_dead_symbols(&store, &added, 0).expect("an answer");
            assert_eq!(dead.findings.rows.len(), symbols);
        })
    };
    assert_eq!(count(1_000), count(1));
}

#[test]
fn a_thousand_changed_functions_take_as_many_queries_as_one() {
    let (dir, store) = store_of_functions(1_000);
    let count = |symbols: usize| {
        let touched = scope::Touched {
            files: ["src/lib.rs".to_string()].into(),
            symbols: added(symbols).into_iter().map(|(_, name)| name).collect(),
        };
        let thresholds = SimplificationThresholds {
            max_cyclomatic: 0,
            ..SimplificationThresholds::default()
        };
        store.count_queries(|| {
            let root = dir.path().join("repo");
            let report = touched::analyze_touched_ast(&store, &root, &touched, &thresholds);
            let report = report.expect("a report");
            assert_eq!(report.complexity_findings.rows.len(), symbols);
        })
    };
    assert_eq!(count(1_000), count(1));
}

/// A definition is found from its lines: the outer one of a line that holds
/// two, and the inner one where it has lines of its own.
#[test]
fn a_function_is_the_smallest_definition_that_holds_its_lines() {
    let source = "\n\
                  fn outer() {\n\
                  \x20   fn inner() {\n\
                  \x20   }\n\
                  }\n\
                  fn line() { fn within() {} }\n\
                  const SIZE: usize = 1;\n";
    let tree = parse_source_tree(source, "src/lib.rs", Language::Rust).expect("a tree");
    let lines = [(1, 1), (2, 5), (3, 4), (4, 4), (6, 6), (7, 7)].into();
    let found = find_functions(tree.root_node(), &lines);
    let name = |lines| {
        let node = found.get(&lines)?;
        let name = node.child_by_field_name("name")?;
        name.utf8_text(source.as_bytes()).ok()
    };
    assert_eq!(name((1, 1)), None);
    assert_eq!(name((2, 5)), Some("outer"));
    assert_eq!(name((3, 4)), Some("inner"));
    assert_eq!(name((4, 4)), Some("inner"));
    assert_eq!(name((6, 6)), Some("line"));
    assert_eq!(name((7, 7)), Some("SIZE"));
}

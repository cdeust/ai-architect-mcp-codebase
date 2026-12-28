//! The structure that the indexer finds in every Python file of this repository's scripts, against what Python's own
//! `ast` module counts there: the imports, constants, functions, classes and methods of each file, exactly.
//!
//! `graph_accuracy` compares names and edges on small projects written for it. This compares counts on a hundred files
//! that people wrote for another purpose, and their oracle is not of our making. The counts are made during the test
//! (`tests/fixtures/graph_accuracy/python_ast_counts.py`), so they are those of the files as they are. Until ADR-0066
//! they were a list made on one machine from the files of another repository, and nothing ran the test.

use crate::common::needs;
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::indexer::{self, IndexOptions};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// Imports, constants, functions, classes, methods.
type Counts = [u64; 5];
const KINDS: [(&str, &str); 5] = [
    ("Import", "id"),
    ("Constant", "qualified_name"),
    ("Function", "qualified_name"),
    ("Struct", "qualified_name"),
    ("Method", "qualified_name"),
];

/// What `ast` counts in each file under `root`.
fn counted_by_python(root: &Path) -> BTreeMap<String, Counts> {
    needs("python3");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/graph_accuracy/python_ast_counts.py"
    );
    let output = Command::new("python3")
        .args(["-I", script])
        .arg(root)
        .output()
        .expect("python3 starts");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    serde_json::from_slice(&output.stdout).expect("the counts of each file")
}

/// What the index of `root` holds of each file.
fn counted_by_the_indexer(root: &Path) -> BTreeMap<String, Counts> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let graph = tmp.path().join("graph");
    let options = IndexOptions {
        language_filter: Some(ai_architect_mcp::parser::Language::Python),
        ..IndexOptions::default()
    };
    indexer::index_codebase_with_language(root, &graph, &options).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    let mut found: BTreeMap<String, Counts> = BTreeMap::new();
    for (kind, (label, column)) in KINDS.iter().enumerate() {
        let query = format!("MATCH (n:{label}) RETURN n.{column}");
        for row in store.execute_query(&query).expect("query").rows {
            // An identifier starts with the path of its file (parser/mod.rs::qual).
            let file = row[0].split("::").next().unwrap_or_default();
            found.entry(file.to_string()).or_default()[kind] += 1;
        }
    }
    found
}

/// Each file whose counts differ, whichever of the two names it. A file that one of them does not name holds nothing
/// there: the index has no node of the five kinds for a file without a definition.
fn differences(
    expected: &BTreeMap<String, Counts>,
    found: &BTreeMap<String, Counts>,
) -> Vec<String> {
    let files: BTreeSet<&String> = expected.keys().chain(found.keys()).collect();
    let of =
        |counts: &BTreeMap<String, Counts>, file| counts.get(file).copied().unwrap_or_default();
    files
        .into_iter()
        .map(|file| (file, of(expected, file), of(found, file)))
        .filter(|(_, ast, index)| ast != index)
        .map(|(file, ast, index)| format!("{file}: ast {ast:?}, index {index:?}"))
        .collect()
}

#[test]
fn a_file_that_one_side_alone_names_is_a_difference_unless_it_holds_nothing() {
    let counts = |files: &[(&str, Counts)]| {
        let files = files
            .iter()
            .map(|(file, counts)| (file.to_string(), *counts));
        files.collect::<BTreeMap<_, _>>()
    };
    let one = [0, 0, 1, 0, 0];
    let ast = counts(&[
        ("same", one),
        ("empty", [0; 5]),
        ("lost", one),
        ("invented", [0; 5]),
    ]);
    let index = counts(&[("same", one), ("invented", one), ("unknown", one)]);
    let named: Vec<String> = differences(&ast, &index);
    let named: Vec<&str> = named
        .iter()
        .filter_map(|line| line.split(':').next())
        .collect();
    assert_eq!(named, ["invented", "lost", "unknown"]);
}

/// A module that binds each kind of name twice.
const BOUND_AGAIN: &str = "\
import os, os
from x import y
from x import y
from x import y as z
from .x import y
LIMIT = 1
LIMIT: int = 2
LIMIT = OTHER = 3
def f(): return 1
def f(): return 2
class C:
    def m(self): return 1
    def m(self): return 2
class C:
    def n(self): return 1
";

/// source: run 52409149669, where a constant of a test file that is assigned twice was counted twice.
#[test]
fn a_name_that_is_bound_again_is_one_node_and_each_function_is_its_own() {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::write(root.path().join("again.py"), BOUND_AGAIN).expect("write");
    let expected = BTreeMap::from([("again.py".to_string(), [4, 2, 2, 1, 3])]);
    assert_eq!(counted_by_python(root.path()), expected);
    assert_eq!(counted_by_the_indexer(root.path()), expected);
}

#[test]
fn the_indexer_finds_in_each_python_file_what_pythons_own_parser_counts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
    let expected = counted_by_python(&root);
    assert!(!expected.is_empty(), "no Python file under {root:?}");
    let found = counted_by_the_indexer(&root);
    let differ = differences(&expected, &found);
    assert!(
        differ.is_empty(),
        "[imports, constants, functions, classes, methods] of {} of {} files:\n{}",
        differ.len(),
        expected.len(),
        differ.join("\n")
    );
}

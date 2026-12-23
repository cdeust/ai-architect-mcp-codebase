//! A test that did not run is not a test that passed (ADR-0066). Rust knows two ways to leave one out, and each reads as
//! a green suite: `#[ignore]`, and a `return` before the assertions when a tool or a file is missing. Fifteen tests of
//! this repository stood ignored, and fifty-three more returned early, before this guard.
//!
//! What a test needs is stated by `needs`, which fails and says how to get it. A test for one platform is compiled for
//! that platform alone (`#[cfg(unix)]`). A measure is a benchmark, and stands under `benchmarks/`.

use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};

/// Where the workspace keeps Rust sources.
const SOURCES: [&str; 5] = ["src", "tests", "crates", "benches", "benchmarks"];

fn rust_files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("read_dir") {
        let path = entry.expect("entry").path();
        // The projects under fixtures/ are what the indexer reads, not tests of this workspace.
        if path.is_dir() && !path.ends_with("fixtures") && !path.ends_with("target") {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The lines (from 1) that leave a test out: an `#[ignore]`, or a `return` of nothing in the body of a test.
fn left_out(source: &str) -> Vec<usize> {
    let mut parser = Parser::new();
    let rust = tree_sitter_rust::LANGUAGE.into();
    parser.set_language(&rust).expect("the grammar loads");
    let tree = parser.parse(source, None).expect("a tree");
    let mut lines = Vec::new();
    walk(tree.root_node(), source, false, &mut lines);
    lines
}

fn walk(node: Node, source: &str, in_a_test: bool, lines: &mut Vec<usize>) {
    let text = &source[node.byte_range()];
    let leaves_out = match node.kind() {
        "attribute_item" => text.starts_with("#[ignore"),
        "return_expression" => {
            in_a_test && ["return", "return ()", "return Ok(())"].contains(&text)
        }
        _ => false,
    };
    if leaves_out {
        lines.push(node.start_position().row + 1);
    }
    let in_a_test = match node.kind() {
        "function_item" => is_a_test(node, source),
        "closure_expression" => false, // it returns from itself alone
        _ => in_a_test,
    };
    for child in node.children(&mut node.walk()) {
        walk(child, source, in_a_test, lines);
    }
}

/// True where one of the attributes before the function is `#[test]`, or that of a test framework.
fn is_a_test(function: Node, source: &str) -> bool {
    std::iter::successors(function.prev_sibling(), Node::prev_sibling)
        .take_while(|node| ["attribute_item", "line_comment"].contains(&node.kind()))
        .any(|node| {
            source[node.byte_range()]
                .trim_end_matches(']')
                .ends_with("test")
        })
}

#[test]
fn no_test_of_the_workspace_is_left_out() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for sources in SOURCES {
        rust_files(&root.join(sources), &mut files);
    }
    let found: Vec<String> = files
        .iter()
        .flat_map(|file| {
            let source = std::fs::read_to_string(file).expect("a source is UTF-8");
            let name = file.strip_prefix(root).expect("under the root").display();
            let lines = left_out(&source).into_iter();
            lines
                .map(move |line| format!("{name}:{line}"))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        found.is_empty(),
        "a test is left out here; state what it needs with `needs` (src/test_support/needs.rs):\n{}",
        found.join("\n")
    );
}

#[test]
fn the_guard_sees_both_ways_and_nothing_else() {
    let source = r##"
fn helper() { return; }
#[test]
fn whole() {
    let text = "fn f() { return; }";
    let twice = things.iter().any(|t| { if t.is_none() { return false; } t.runs() });
    things.iter().for_each(|t| { if t.is_none() { return; } t.run() });
}
#[test]
#[ignore = "needs a tool"]
fn asked_for() {
    if !available() {
        return;
    }
    let Ok(file) = open() else { return };
}
#[tokio::test]
// A comment between the two.
async fn with_a_result() -> Result<(), Error> {
    if !available() {
        return Ok(());
    }
    run()
}
"##;
    assert_eq!(left_out(source), [10, 13, 15, 21]);
}

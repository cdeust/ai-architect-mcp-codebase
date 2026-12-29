//! A file past the bound of one file is a gap of that file alone (ADR-0061).

use super::*;
use crate::graph_store::GraphStore;

/// Past the bound of one file, what a document links to is unknown: the coverage report names the document, and the
/// others keep their links (ADR-0061).
#[test]
fn a_document_past_the_bound_of_one_file_is_named_and_the_others_keep_their_links() {
    let root = tempfile::tempdir().unwrap();
    let write = |name: &str, text: String| std::fs::write(root.path().join(name), text).unwrap();
    write("mod.py", "def f():\n    return 1\n".into());
    let line = "One line of a long document. See [the code](mod.py).\n";
    write(
        "large.md",
        line.repeat(MAX_PARSE_BYTES as usize / line.len() + 1),
    );
    write("small.md", line.into());
    let out = tempfile::tempdir().unwrap();
    let graph = out.path().join("graph");

    let result = index_codebase(root.path(), &graph).unwrap();

    let named: Vec<_> = result
        .coverage
        .files
        .iter()
        .map(|(path, file)| (path.as_str(), file.content_unread()))
        .collect();
    assert_eq!(named, [("large.md", true)]);
    let store = GraphStore::open_or_create(&graph).unwrap();
    let rows = |query: &str| {
        let mut rows = store.execute_query(query).unwrap().rows.concat();
        rows.sort();
        rows
    };
    assert_eq!(
        rows("MATCH (f:File) RETURN f.id"),
        ["large.md", "mod.py", "small.md"]
    );
    let linked = "MATCH (a:File)-[:References_File_File]->(b:File) RETURN a.id";
    assert_eq!(rows(linked), ["small.md"]);
}

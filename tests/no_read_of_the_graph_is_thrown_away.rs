//! A read of the graph that fails is an error of the tool, never "nothing found" (ADR-0061). Some forty places read
//! `store.execute_query(…)` as an empty answer where it failed, and `get_context` lost every relation of a file that
//! way: the query named a column its table does not have.
//!
//! What a read is comes from the store itself: each function under `src/graph_store` that has the store and returns a
//! `Result`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser, Tree};

/// Where a `Result` stops being one, and its error with it.
const THROWS_AWAY: [&str; 14] = [
    "ok",
    "is_ok",
    "is_err",
    "is_ok_and",
    "is_err_and",
    "iter",
    "into_iter",
    "or",
    "or_else",
    "map_or",
    "map_or_else",
    "unwrap_or",
    "unwrap_or_default",
    "unwrap_or_else",
];

/// What gives a `Result` with the same error.
const KEEPS: [&str; 5] = ["map", "map_err", "and_then", "as_ref", "inspect_err"];

fn parsed(source: &str) -> Tree {
    let mut parser = Parser::new();
    let rust = tree_sitter_rust::LANGUAGE.into();
    parser.set_language(&rust).expect("the grammar loads");
    parser.parse(source, None).expect("a tree")
}

fn visit<'t>(node: Node<'t>, see: &mut dyn FnMut(Node<'t>) -> bool) {
    if see(node) {
        for child in node.children(&mut node.walk()) {
            visit(child, see);
        }
    }
}

fn field<'t>(node: Node<'t>, name: &str) -> Option<Node<'t>> {
    node.child_by_field_name(name)
}

/// How a call names each function of `source` that has the graph and can fail: `rows` for a method and for a free function,
/// `Memberships::load` for a function of a type.
fn fallible(source: &str, names: &mut BTreeSet<String>) {
    let text = |node: Node| &source[node.byte_range()];
    let tree = parsed(source);
    visit(tree.root_node(), &mut |node| {
        let can_fail = field(node, "return_type").is_some_and(|it| text(it).starts_with("Result<"));
        let has_the_graph = field(node, "parameters")
            .is_some_and(|it| text(it).contains("self") || text(it).contains("GraphStore"));
        if node.kind() == "function_item" && can_fail && has_the_graph {
            let name = text(field(node, "name").expect("a name"));
            let parameters = field(node, "parameters").expect("parameters");
            let is_a_method = parameters
                .named_children(&mut parameters.walk())
                .any(|it| it.kind() == "self_parameter");
            let holder = std::iter::successors(node.parent(), Node::parent)
                .find(|it| it.kind() == "impl_item")
                .filter(|_| !is_a_method)
                .and_then(|it| field(it, "type"));
            names.insert(match holder {
                Some(holder) => format!("{}::{name}", text(holder)),
                None => name.to_string(),
            });
        }
        true
    });
}

struct Guard<'a> {
    source: &'a str,
    reads: &'a BTreeSet<String>,
}

impl Guard<'_> {
    fn text(&self, node: Node) -> &str {
        &self.source[node.byte_range()]
    }

    /// The name of the function that is called without a receiver, with the type or the module before it.
    fn free_function(&self, call: Node) -> Option<&str> {
        let function = field(call, "function")?;
        let is_a_name = ["identifier", "scoped_identifier"].contains(&function.kind());
        is_a_name.then(|| self.text(function))
    }

    fn is_a_read_by_name(&self, called: &str) -> bool {
        let mut from_the_right = called.rsplitn(3, "::");
        let name = from_the_right.next().unwrap_or(called);
        let of_a_type = from_the_right
            .next()
            .map(|holder| format!("{holder}::{name}"));
        self.reads.contains(name) || of_a_type.is_some_and(|name| self.reads.contains(&name))
    }

    /// The method that a call names, and what it is called on.
    fn method<'t>(&self, call: Node<'t>) -> Option<(&str, Node<'t>)> {
        let function = field(call, "function").filter(|it| it.kind() == "field_expression")?;
        let name = self.text(field(function, "field")?);
        Some((name, field(function, "value")?))
    }

    fn is_a_read(&self, node: Node) -> bool {
        match node.kind() {
            "parenthesized_expression" | "reference_expression" => {
                let inner = node.named_child(0);
                inner.is_some_and(|inner| self.is_a_read(inner))
            }
            "call_expression" => match self.method(node) {
                Some((name, on)) => {
                    self.reads.contains(name) || (KEEPS.contains(&name) && self.is_a_read(on))
                }
                None => self
                    .free_function(node)
                    .is_some_and(|name| self.is_a_read_by_name(name)),
            },
            _ => false,
        }
    }

    fn is_thrown_away(&self, node: Node) -> bool {
        let value_is_a_read = || field(node, "value").is_some_and(|value| self.is_a_read(value));
        let pattern = || field(node, "pattern").map(|it| self.text(it)).unwrap_or("");
        match node.kind() {
            "call_expression" => self
                .method(node)
                .is_some_and(|(name, on)| THROWS_AWAY.contains(&name) && self.is_a_read(on)),
            "let_declaration" => {
                (pattern() == "_" || pattern().starts_with("Ok(")) && value_is_a_read()
            }
            "let_condition" => pattern().starts_with("Ok(") && value_is_a_read(),
            "match_expression" => value_is_a_read() && self.has_an_arm_for_any_error(node),
            _ => false,
        }
    }

    fn has_an_arm_for_any_error(&self, expression: Node) -> bool {
        let Some(arms) = field(expression, "body") else {
            return false;
        };
        let patterns = arms
            .named_children(&mut arms.walk())
            .filter_map(|arm| field(arm, "pattern"))
            .map(|it| self.text(it))
            .collect::<Vec<_>>();
        patterns
            .iter()
            .any(|it| *it == "_" || it.starts_with("Err(_"))
    }

    /// The lines (from 1) of `source` that throw the error of a read away, its unit tests left out.
    fn lines(&self) -> Vec<usize> {
        let mut lines = Vec::new();
        let tree = parsed(self.source);
        visit(tree.root_node(), &mut |node| {
            if self.is_test_code(node) {
                return false;
            }
            if self.is_thrown_away(node) {
                lines.push(node.start_position().row + 1);
            }
            true
        });
        lines
    }

    fn is_test_code(&self, node: Node) -> bool {
        ["mod_item", "function_item", "impl_item"].contains(&node.kind())
            && std::iter::successors(node.prev_sibling(), Node::prev_sibling)
                .take_while(|it| ["attribute_item", "line_comment"].contains(&it.kind()))
                .any(|it| self.text(it) == "#[cfg(test)]")
    }
}

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("read_dir") {
        let path = entry.expect("entry").path();
        let name = path
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        if path.is_dir() {
            sources(&path, found);
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            found.push(path);
        }
    }
}

#[test]
fn no_read_of_the_graph_is_thrown_away() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    let read = |file: &PathBuf| std::fs::read_to_string(file).expect("a source is UTF-8");
    let mut reads = BTreeSet::new();
    for file in files
        .iter()
        .filter(|it| it.starts_with(root.join("src/graph_store")))
    {
        fallible(&read(file), &mut reads);
    }
    assert!(
        reads.contains("execute_query") && reads.contains("held_rows"),
        "{reads:?}"
    );
    let mut found = Vec::new();
    for file in &files {
        let source = read(file);
        let guard = Guard {
            source: &source,
            reads: &reads,
        };
        let name = file.strip_prefix(root).expect("under the root").display();
        found.extend(
            guard
                .lines()
                .into_iter()
                .map(|line| format!("{name}:{line}")),
        );
    }
    assert!(
        found.is_empty(),
        "the error of a read of the graph is thrown away here. Pass it on with `?`; where an older graph may lack \
         the table, `held_rows` answers no row, and `node_column_exists` asks for a column:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_guard_sees_each_way_and_nothing_else() {
    let source = r#"
impl GraphStore {
    fn rows(&self) -> Result<Vec<String>, String> { todo!() }
    fn name(&self) -> String { todo!() }
}
impl Owned { fn load(store: &GraphStore) -> Result<Owned, String> { todo!() } }
fn schema_of(label: &str) -> Result<String, String> { todo!() }
fn community_of(store: &GraphStore) -> Result<String, String> { todo!() }
fn thrown_away(store: &GraphStore) {
    store.rows().ok();
    store.rows().map_err(|e| format!("rows: {e}")).unwrap_or_default();
    let Ok(rows) = store.rows() else { return };
    if let Ok(rows) = (store.rows()) {}
    let _ = store.rows();
    for row in store.rows().into_iter().flatten() {}
    match store.rows() { Ok(rows) => rows, Err(_) => Vec::new() };
    let owned = graph_store::Owned::load(store).ok();
    let community = community_of(store).unwrap_or_default();
}
fn passed_on(store: &GraphStore) -> Result<(), String> {
    let rows = store.rows()?.into_iter().next().unwrap_or_default();
    let named = store.name().ok();
    if let Err(e) = store.rows() { eprintln!("{e}"); }
    match store.rows() { Ok(rows) => rows, Err(e) => return Err(e) };
    let another = Other::load(path).ok();
    let schema = schema_of("File").ok();
    store.rows().map(drop)
}
#[cfg(test)]
mod tests { fn of_a_test(store: &GraphStore) { store.rows().ok(); } }
"#;
    let mut reads = BTreeSet::new();
    fallible(source, &mut reads);
    let named = ["Owned::load", "community_of", "passed_on", "rows"];
    assert_eq!(reads, named.map(String::from).into());
    let guard = Guard {
        source,
        reads: &reads,
    };
    assert_eq!(guard.lines(), [10, 11, 12, 13, 14, 15, 16, 17, 18]);
}

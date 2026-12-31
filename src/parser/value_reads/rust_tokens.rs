//! The names that a Rust macro is given, which the grammar leaves as a flat list of tokens.

use tree_sitter::Node;

use super::{Name, Walk};

pub(super) const TOKEN_TREE: &str = "token_tree";
pub(super) const MACRO_DEFINITION: &str = "macro_definition";

impl Walk<'_> {
    /// `criterion_group!(benches, bench_parse)`, `#[arg(value_parser = parse_size)]`, `#[serde(default = "limit")]`: a
    /// macro that nobody expands here can call any function that it is given.
    pub(super) fn tokens(&mut self, tree: Node) {
        let is_attribute = tree.parent().is_some_and(|p| p.kind() == "attribute");
        let mut cursor = tree.walk();
        let children: Vec<Node> = tree.children(&mut cursor).collect();
        for (index, child) in children.iter().enumerate() {
            let before = index.checked_sub(1).map(|i| children[i]);
            let after = children.get(index + 1);
            match child.kind() {
                TOKEN_TREE => self.tokens(*child),
                "identifier"
                    if is_a_value(before, after) || self.is_called_by_a_macro(before, after) =>
                {
                    if before.is_some_and(|b| b.kind() == ".") {
                        self.record(Name::Member(self.text(*child).to_string()));
                        continue;
                    }
                    let owner = before
                        .filter(|b| b.kind() == "::")
                        .and(index.checked_sub(2));
                    match owner.map(|i| self.text(children[i])) {
                        Some(owner) => self
                            .record(Name::Path(owner.to_string(), self.text(*child).to_string())),
                        None => self.bare(self.text(*child)),
                    }
                }
                "string_literal" if is_attribute => {
                    let path = self.text(*child).trim_matches('"');
                    self.both(path.rsplit("::").next().unwrap_or(path));
                }
                _ => {}
            }
        }
    }
}

impl Walk<'_> {
    /// `f(..)` in the definition of a macro: the graph holds no call there.
    fn is_called_by_a_macro(&self, before: Option<Node>, after: Option<&Node>) -> bool {
        let is_defined = before.is_some_and(|b| b.kind() == "fn");
        self.in_macro && !is_defined && after.is_some_and(|a| a.kind() == TOKEN_TREE)
    }
}

/// Whether an identifier among tokens stands alone: not a member, a label, the start of a path or of a call.
fn is_a_value(before: Option<Node>, after: Option<&Node>) -> bool {
    let is_part = before.is_some_and(|b| matches!(b.kind(), "." | "fn" | "let" | "mut" | "'"));
    let goes_on = after.is_some_and(|a| {
        matches!(a.kind(), TOKEN_TREE | "::" | "!" | ":" | "=>" | "=") // a call, a path, a macro, a field, a pattern, a key
    });
    !is_part && !goes_on
}

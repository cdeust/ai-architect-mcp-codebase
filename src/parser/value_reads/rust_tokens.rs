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
        let mut types_end = 0;
        for (index, child) in children.iter().enumerate() {
            let before = index.checked_sub(1).map(|i| children[i]);
            let next = after_type_arguments(&children, index + 1);
            let after = children.get(next);
            // No type argument is a value.
            let is_a_type = index < types_end;
            types_end = types_end.max(next);
            match child.kind() {
                TOKEN_TREE => self.tokens(*child),
                "identifier" if is_a_type => {}
                "identifier"
                    if is_a_value(before, after) || self.is_called_by_a_macro(before, after) =>
                {
                    self.named_after(&children[..index], self.text(*child));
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
    /// Records `name`, which stands after the tokens `before`: a member, the end of a path, or a name alone.
    fn named_after(&mut self, before: &[Node], name: &str) {
        match before {
            [.., dot] if dot.kind() == "." => self.record(Name::Member(name.to_string())),
            // The path of a type with arguments (`Vec::<T>::new`) names no single owner here.
            [.., end, colons] if colons.kind() == "::" && end.kind() == ">" => {
                self.record(Name::Member(name.to_string()));
            }
            [.., owner, colons] if colons.kind() == "::" => {
                let owner = self.text(*owner).to_string();
                self.record(Name::Path(owner, name.to_string()));
            }
            _ => self.bare(name),
        }
    }

    /// `f(..)` in the definition of a macro: the graph holds no call there.
    fn is_called_by_a_macro(&self, before: Option<Node>, after: Option<&Node>) -> bool {
        let is_defined = before.is_some_and(|b| b.kind() == "fn");
        self.in_macro && !is_defined && after.is_some_and(|a| a.kind() == TOKEN_TREE)
    }
}

/// How many tokens of type arguments are followed, so that a text that opens many and closes none is read in linear time.
const TYPE_TOKENS: usize = 64;

/// The index of the token after the type arguments that start at `start` (`::<u8>`), or `start` when there are none.
fn after_type_arguments(tokens: &[Node], start: usize) -> usize {
    let kind = |index: usize| tokens.get(index).map(|token| token.kind());
    if kind(start) != Some("::") || kind(start + 1) != Some("<") {
        return start;
    }
    let mut depth = 0_usize;
    let opened = tokens.iter().enumerate().skip(start + 1);
    for (index, token) in opened.take(TYPE_TOKENS) {
        match token.kind() {
            "<" => depth += 1,
            ">" => depth = depth.saturating_sub(1),
            ">>" => depth = depth.saturating_sub(2),
            _ => {}
        }
        if depth == 0 {
            return index + 1;
        }
    }
    start
}

/// Whether an identifier among tokens stands alone: not a member, a label, the start of a path or of a call.
fn is_a_value(before: Option<Node>, after: Option<&Node>) -> bool {
    let is_part = before.is_some_and(|b| matches!(b.kind(), "." | "fn" | "let" | "mut" | "'"));
    let goes_on = after.is_some_and(|a| {
        matches!(a.kind(), TOKEN_TREE | "::" | "!" | ":" | "=>" | "=") // a call, a path, a macro, a field, a pattern, a key
    });
    !is_part && !goes_on
}

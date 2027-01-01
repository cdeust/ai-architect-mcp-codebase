//! The names that a Rust macro is given, which the grammar leaves as a flat list of tokens.

use tree_sitter::Node;

use super::{Name, Walk};

pub(super) const TOKEN_TREE: &str = "token_tree";
pub(super) const MACRO_DEFINITION: &str = "macro_definition";

/// What a list of tokens is given to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tokens {
    Attribute,
    /// The body of a macro, which is written as code is.
    Definition,
    /// The macro takes any token, and can read `route::<save>` as a label and a function.
    Invocation,
}

impl Walk<'_> {
    /// `criterion_group!(benches, bench_parse)`, `#[arg(value_parser = parse_size)]`, `#[serde(default = "limit")]`: a
    /// macro that nobody expands here can call any function that it is given.
    pub(super) fn tokens(&mut self, tree: Node, given_to: Tokens) {
        let mut cursor = tree.walk();
        let children: Vec<Node> = tree.children(&mut cursor).collect();
        let ends = ends_of_type_arguments(&children);
        let mut types_end = 0;
        for (index, child) in children.iter().enumerate() {
            let before = index.checked_sub(1).map(|i| children[i]);
            let next = ends[index + 1];
            let after = children.get(next);
            let is_a_type = given_to == Tokens::Definition && index < types_end;
            types_end = types_end.max(next);
            match child.kind() {
                TOKEN_TREE => {
                    let is_a_body = given_to == Tokens::Definition;
                    let is_given = before.is_some_and(|b| b.kind() == "!");
                    self.tokens(
                        *child,
                        match is_a_body && !is_given {
                            true => Tokens::Definition,
                            false => Tokens::Invocation,
                        },
                    );
                }
                "identifier" if is_a_type => {}
                "identifier"
                    if is_a_value(before, after) || self.is_called_by_a_macro(before, after) =>
                {
                    self.named_after(&children[..index], self.text(*child));
                }
                "string_literal" if given_to == Tokens::Attribute => {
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
            [.., end, colons] if colons.kind() == "::" && matches!(end.kind(), ">" | ">>") => {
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

/// For each index, that of the token after the type arguments that start there (`::<u8>`), or the index itself when none
/// do. One pass over the tokens, so a text that opens many and closes none costs no more.
fn ends_of_type_arguments(tokens: &[Node]) -> Vec<usize> {
    let mut ends: Vec<usize> = (0..=tokens.len()).collect();
    let mut open: Vec<usize> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let follows_a_path = |at: usize| at > 0 && tokens[at - 1].kind() == "::";
        let closed = match token.kind() {
            // Elsewhere `<` compares two numbers.
            "<" if !open.is_empty() || follows_a_path(index) => {
                open.push(index);
                0
            }
            ">" => 1,
            ">>" => 2,
            _ => 0,
        };
        for _ in 0..closed {
            if let Some(start) = open.pop().filter(|start| follows_a_path(*start)) {
                ends[start - 1] = index + 1;
            }
        }
    }
    ends
}

/// Whether an identifier among tokens stands alone: not a member, a label, the start of a path or of a call.
fn is_a_value(before: Option<Node>, after: Option<&Node>) -> bool {
    let is_part = before.is_some_and(|b| matches!(b.kind(), "." | "fn" | "let" | "mut" | "'"));
    let goes_on = after.is_some_and(|a| {
        matches!(a.kind(), TOKEN_TREE | "::" | "!" | ":" | "=>" | "=") // a call, a path, a macro, a field, a pattern, a key
    });
    !is_part && !goes_on
}

//! The node kinds of the TS/TSX grammars that every fact reads, and what is asked of a node.

use tree_sitter::Node;

/// Node kinds that open a new function scope in the TS/TSX grammars.
pub(super) const FUNCTION_KINDS: &[&str] = &[
    "function_declaration",
    "function_expression",
    "generator_function_declaration",
    "generator_function",
    "arrow_function",
    "method_definition",
];

/// Expression wrappers that leave their operand an assignment target:
/// `(w) = ..`, `w! = ..`, `(w as any) = ..`, `(w satisfies T) = ..`,
/// `(<any>w) = ..`. An occurrence under them is classified as its outermost
/// wrapper would be.
pub(super) const TARGET_WRAPPER_KINDS: &[&str] = &[
    "parenthesized_expression",
    "non_null_expression",
    "as_expression",
    "satisfies_expression",
    "type_assertion",
];

/// Class declarations and class expressions, whose `name` is a
/// `type_identifier` in both grammars.
pub(super) const CLASS_KINDS: &[&str] =
    &["class_declaration", "abstract_class_declaration", "class"];

/// A byte span `[start, end)`.
pub(super) type Span = (usize, usize);

/// The operand of a `TARGET_WRAPPER_KINDS` node: the last non-extra named child of
/// `type_assertion` (its first is the `type_arguments`), the first otherwise.
pub(super) fn operand(wrapper: Node) -> Option<Node> {
    let mut cursor = wrapper.walk();
    // Comments are named extras, never the wrapped expression.
    let mut children = wrapper
        .named_children(&mut cursor)
        .filter(|child| !child.is_extra());
    if wrapper.kind() == "type_assertion" {
        children.last()
    } else {
        children.next()
    }
}

pub(super) fn is_field_of(parent: Node, field: &str, child: Node) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|c| c.id() == child.id())
}

pub(super) fn span(n: Node) -> Span {
    (n.start_byte(), n.end_byte())
}

pub(super) fn text<'s>(source: &'s str, n: Node) -> &'s str {
    source.get(n.start_byte()..n.end_byte()).unwrap_or("")
}

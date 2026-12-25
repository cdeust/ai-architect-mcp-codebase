//! The positions in which a Python name or attribute is only read. The parent
//! module says why this is an allowlist: every other position is a binding.

use super::facts::Frame;

/// True when a node in `field` of a `parent_kind` node is evaluated for its
/// value and nothing else: it is not bound, written, deleted or declared
/// there. The list is an allowlist: a position it does not name is not a read.
pub(super) fn is_read(parent_kind: &str, field: Option<&str>) -> bool {
    READ_FIELDS.contains(&(parent_kind, field.unwrap_or("")))
        || READ_PARENT_KINDS.contains(&parent_kind)
}

/// (parent kind, field) pairs under which a node is only evaluated.
pub(super) const READ_FIELDS: &[(&str, &str)] = &[
    ("attribute", "object"),
    ("call", "function"),
    ("keyword_argument", "value"),
    ("assignment", "right"),
    ("augmented_assignment", "right"),
    ("named_expression", "value"),
    ("subscript", "value"),
    ("subscript", "subscript"),
    ("pair", "key"),
    ("pair", "value"),
    ("if_statement", "condition"),
    ("elif_clause", "condition"),
    ("while_statement", "condition"),
    ("for_statement", "right"),
    ("for_in_clause", "right"),
    ("with_item", "value"),
    ("lambda", "body"),
    ("list_comprehension", "body"),
    ("set_comprehension", "body"),
    ("generator_expression", "body"),
];

/// Parent kinds every child of which is only evaluated.
pub(super) const READ_PARENT_KINDS: &[&str] = &[
    "argument_list",
    "return_statement",
    "expression_statement",
    "expression_list",
    "tuple",
    "list",
    "set",
    "parenthesized_expression",
    "binary_operator",
    "boolean_operator",
    "comparison_operator",
    "not_operator",
    "unary_operator",
    "conditional_expression",
    "await",
    "yield",
    "slice",
    "assert_statement",
    "raise_statement",
    "if_clause",
    "interpolation",
    "list_splat",
    "dictionary_splat",
    "type",
    "generic_type",
];

/// True when the identifier names no variable: the attribute name of
/// `a.name` (its writes are recorded on the `attribute` node) or the keyword
/// of an argument `f(name=..)`.
pub(super) fn names_no_variable(f: &Frame) -> bool {
    matches!(
        (f.parent_kind, f.field),
        ("attribute", Some("attribute")) | ("keyword_argument", Some("name"))
    )
}

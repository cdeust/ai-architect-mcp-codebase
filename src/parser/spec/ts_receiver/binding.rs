//! Whether an occurrence of a name binds it, writes it or reads it, and what a declarator says of its value.

use tree_sitter::Node;

use super::facts::{Declared, FileFacts, Occurrence};
use super::member_write::identifier_key;
use super::pass::Frame;
use super::syntax::{is_field_of, operand, span, text, CLASS_KINDS};

/// Parent kinds under which an identifier is a binding or a write that is not
/// the single `variable_declarator` this module accepts.
const BINDING_PARENT_KINDS: &[&str] = &[
    "required_parameter",
    "optional_parameter",
    "rest_pattern",
    "object_pattern",
    "array_pattern",
    "pair_pattern",
    "assignment_pattern",
    "object_assignment_pattern",
    "catch_clause",
    "for_in_statement",
    "update_expression",
    "function_declaration",
    "generator_function_declaration",
    "namespace_import",
    "import_clause",
];

/// Record lexical identity, not source spelling. A recovered binding we
/// cannot decode leaves no trustworthy constructor proof in this file.
pub(super) fn record_binding(source: &str, frame: &Frame<'_>, facts: &mut FileFacts) {
    let node = frame.node;
    if !is_name_node(node) {
        return;
    }
    let role = binding_role(frame);
    if matches!(role, Role::Read) {
        return;
    }
    let Some(name) = identifier_key(text(source, node)) else {
        facts.unknown_binding = true;
        return;
    };
    let declared = matches!(role, Role::Declarator).then(|| Declared {
        end_byte: frame.parent.map_or(node.end_byte(), |d| d.end_byte()),
        block: frame.great_grandparent.map(span),
        constructor: frame.parent.and_then(|d| constructor_of(source, d)),
    });
    facts
        .names
        .entry(name.into_owned())
        .or_default()
        .push(Occurrence {
            start: node.start_byte(),
            declared,
        });
}

/// `T` when the declarator's value is `new T(..)` with `T` a plain identifier.
/// Parentheses change neither the constructor nor its result; do not unwrap
/// other expressions such as a conditional, a sequence or a type assertion.
fn constructor_of(source: &str, declarator: Node) -> Option<String> {
    let mut value = declarator.child_by_field_name("value")?;
    while value.kind() == "parenthesized_expression" {
        value = operand(value)?;
    }
    (value.kind() == "new_expression")
        .then(|| value.child_by_field_name("constructor"))
        .flatten()
        .filter(|c| c.kind() == "identifier")
        .and_then(|c| identifier_key(text(source, c)).map(|name| name.into_owned()))
}

/// What one occurrence of a name does.
enum Role {
    /// The `name` of a `variable_declarator` (the frame's parent).
    Declarator,
    /// A parameter, pattern, assignment target or other declaration.
    OtherBinding,
    /// A use that does not bind or write the name.
    Read,
}

fn binding_role(f: &Frame) -> Role {
    let n = f.node;
    if n.kind() == "type_identifier" {
        return match f.parent {
            Some(p) if CLASS_KINDS.contains(&p.kind()) && is_field_of(p, "name", n) => {
                Role::OtherBinding
            }
            _ => Role::Read,
        };
    }
    let Some((parent, target)) = f.target else {
        return Role::Read;
    };
    let is_field = |field: &str| is_field_of(parent, field, target);
    match parent.kind() {
        "variable_declarator" if is_field("name") => Role::Declarator,
        "assignment_expression" | "augmented_assignment_expression" if is_field("left") => {
            Role::OtherBinding
        }
        "update_expression" if is_field("argument") => Role::OtherBinding,
        "arrow_function" if is_field("parameter") => Role::OtherBinding,
        "function_expression" | "generator_function" if is_field("name") => Role::OtherBinding,
        "for_in_statement" if !is_field("left") => Role::Read,
        "catch_clause" if !is_field("parameter") => Role::Read,
        "required_parameter" | "optional_parameter" if is_field("value") => Role::Read,
        "assignment_pattern" | "object_assignment_pattern" if is_field("right") => Role::Read,
        // In `import { Worker as Local }`, only Local is a local binding.
        "import_specifier" => {
            if parent
                .child_by_field_name("alias")
                .map_or_else(|| is_field("name"), |alias| alias.id() == target.id())
            {
                Role::OtherBinding
            } else {
                Role::Read
            }
        }
        kind if BINDING_PARENT_KINDS.contains(&kind) => Role::OtherBinding,
        _ if n.kind() == "shorthand_property_identifier_pattern" => Role::OtherBinding,
        _ => Role::Read,
    }
}

/// True for the node kinds that can spell a local variable's or a class's
/// name.
fn is_name_node(n: Node) -> bool {
    matches!(
        n.kind(),
        "identifier" | "shorthand_property_identifier_pattern" | "type_identifier"
    )
}

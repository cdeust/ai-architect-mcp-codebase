//! Whether an expression can reach a prototype, which would leave no inheritance proved.

use tree_sitter::Node;

use super::syntax::text;

/// Explicit access can alias or replace a prototype; the same-file inheritance
/// proof conservatively declines the whole file in that case.
pub(super) fn observes_prototype(source: &str, n: Node<'_>) -> bool {
    let property = match n.kind() {
        "member_expression" => n.child_by_field_name("property"),
        "subscript_expression" => {
            return n
                .child_by_field_name("index")
                .is_some_and(|key| computed_key_may_observe_prototype(source, key));
        }
        "call_expression" => {
            let Some(callee) = n.child_by_field_name("function") else {
                return false;
            };
            if callee.kind() != "member_expression"
                || callee
                    .child_by_field_name("object")
                    .is_none_or(|object| text(source, object) != "Reflect")
                || callee
                    .child_by_field_name("property")
                    .is_none_or(|property| text(source, property) != "get")
            {
                return false;
            }
            return n.child_by_field_name("arguments").is_some_and(|args| {
                let mut cursor = args.walk();
                let key = args
                    .named_children(&mut cursor)
                    .filter(|arg| !arg.is_extra())
                    .nth(1);
                key.is_some_and(|key| computed_key_may_observe_prototype(source, key))
            });
        }
        "pair_pattern" => n.child_by_field_name("key"),
        "shorthand_property_identifier_pattern" => Some(n),
        _ => None,
    };
    property.is_some_and(|key| {
        if key.kind() == "computed_property_name" {
            // A computed destructuring key can denote a prototype at runtime.
            return true;
        }
        possible_prototype_name(text(source, key))
    })
}

// A dynamic key can denote a prototype through an alias, so a plain
// inheritance proof must decline. Literal numeric and primitive keys cannot.
fn computed_key_may_observe_prototype(source: &str, key: Node<'_>) -> bool {
    match key.kind() {
        "string" => possible_prototype_name(text(source, key)),
        "number" | "true" | "false" | "null" => false,
        _ => true,
    }
}

fn possible_prototype_name(spelling: &str) -> bool {
    let spelling = spelling.trim_matches(['\'', '"']);
    matches!(
        spelling,
        "prototype" | "__proto__" | "setPrototypeOf" | "getPrototypeOf"
    ) || spelling.contains(r"\")
}

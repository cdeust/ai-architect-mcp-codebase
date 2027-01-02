//! The name under which a Java constructor or a method reference is called.
//!
//! A constructor has the simple name of its class (JLS §8.8), whatever the site writes: `new a.b.C<>()`, `this(..)`,
//! `super(..)`, `C::new`, or an enum constant. The graph names the declaration so, and a reader who asks for the callers of
//! `C` must find the sites that stay open.
use tree_sitter::Node;

use crate::parser::identity::shortened;

/// None for a method invocation, whose callee is the name it writes. An enum constant, `this(..)` and `super(..)` do not
/// write the name: each holds a copy of it.
pub(super) fn callee(source: &str, node: Node) -> Option<String> {
    name_of(source, node).map(shortened)
}

fn name_of<'s>(source: &'s str, node: Node) -> Option<&'s str> {
    let text = |it: Node| source.get(it.byte_range());
    let name = |it: Node| text(it.child_by_field_name("name")?);
    match node.kind() {
        "object_creation_expression" => simple_name(source, node.child_by_field_name("type")?),
        "enum_constant" => enclosing(node, &["enum_declaration"]).and_then(name),
        "explicit_constructor_invocation" => {
            let class = enclosing(node, &["class_declaration", "record_declaration"]);
            let is_this = node
                .child_by_field_name("constructor")
                .is_some_and(|it| it.kind() == "this");
            if is_this {
                let class = class.or_else(|| enclosing(node, &["enum_declaration"]))?;
                return name(class);
            }
            let above = class?.child_by_field_name("superclass")?;
            simple_name(source, above.named_child(0)?)
        }
        "method_reference" => {
            let last = node.child(node.child_count().checked_sub(1)?)?;
            if last.kind() == "new" {
                return simple_name(source, node.named_child(0)?);
            }
            text(last)
        }
        _ => None,
    }
}

/// The nearest declaration around `node`; none past the body of an anonymous class, which has no name.
fn enclosing<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut at = node.parent();
    while let Some(it) = at {
        if kinds.contains(&it.kind()) {
            return Some(it);
        }
        if it.kind().ends_with("_declaration") && it.kind() != "constructor_declaration" {
            return None;
        }
        at = it.parent();
    }
    None
}

/// `C` for `a.b.C<D>[]`.
fn simple_name<'s>(source: &'s str, ty: Node) -> Option<&'s str> {
    let mut at = ty;
    loop {
        let mut cursor = at.walk();
        let inner = at.named_children(&mut cursor);
        let names = inner.filter(|it| {
            matches!(
                it.kind(),
                "type_identifier" | "scoped_type_identifier" | "generic_type" | "identifier"
            )
        });
        match names.last() {
            Some(it) => at = it,
            None => break,
        }
    }
    source.get(at.byte_range()).filter(|it| !it.is_empty())
}

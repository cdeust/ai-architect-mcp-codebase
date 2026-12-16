// Java's written receiver is not necessarily a type. This first proof covers
// only an ordinary same-package, zero-argument static call whose caller has
// no lexical value binding that could make the qualifier an expression.
use tree_sitter::Node;

use crate::parser::node_text;

fn children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let count = node.named_child_count();
    (0..count).filter_map(move |i| node.named_child(i as u32))
}

fn identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'$')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

fn dotted_name(value: &str) -> bool {
    value.split('.').all(identifier)
}

fn package(source: &str, root: Node<'_>) -> Option<String> {
    let mut packages = children(root).filter(|n| n.kind() == "package_declaration");
    let Some(pkg) = packages.next() else {
        return Some(String::new());
    };
    if packages.next().is_some() {
        return None;
    }
    let names = |n: &Node<'_>| matches!(n.kind(), "identifier" | "scoped_identifier");
    let mut parts = children(pkg).filter(names);
    let name = node_text(source, parts.next()?);
    (parts.next().is_none() && dotted_name(&name)).then_some(name)
}

fn top_level_class(node: Node<'_>) -> Option<Node<'_>> {
    (node.kind() == "class_declaration" && node.parent()?.kind() == "program").then_some(node)
}

fn plain_class(node: Node<'_>) -> bool {
    ["superclass", "interfaces", "type_parameters"]
        .into_iter()
        .all(|field| node.child_by_field_name(field).is_none())
}

fn ordinary_empty_list(node: Node<'_>) -> bool {
    children(node).all(|n| matches!(n.kind(), "line_comment" | "block_comment"))
}

/// Records the semantic name for *every* top-level type admitted by the
/// Java walker, even if none of its methods can be resolved by this slice.
pub(super) fn type_key(source: &str, node: Node<'_>) -> Option<String> {
    let root = node.parent()?;
    if root.kind() != "program" {
        return None;
    }
    // Distinguish a nested type (no fact) from a top-level type whose
    // spelling this slice cannot classify. The latter blocks the proof.
    Some(
        node.child_by_field_name("name")
            .map(|n| node_text(source, n))
            .filter(|name| identifier(name))
            .and_then(|name| package(source, root).map(|p| format!("{p}:{name}")))
            .unwrap_or_else(|| "?".to_owned()),
    )
}

/// A direct declaration with a body, written static, and no arguments.
/// The resolver must count *all* same-named declarations before selecting it.
pub(super) fn static_zero_args(node: Node<'_>) -> bool {
    let Some(class) = node
        .parent()
        .and_then(|body| body.parent())
        .and_then(top_level_class)
    else {
        return false;
    };
    if node.kind() != "method_declaration"
        || !plain_class(class)
        || node.child_by_field_name("body").is_none()
        || node.child_by_field_name("type_parameters").is_some()
        || !node
            .child_by_field_name("parameters")
            .is_some_and(ordinary_empty_list)
    {
        return false;
    }
    let Some(modifiers) = children(node).find(|n| n.kind() == "modifiers") else {
        return false;
    };
    let mut walk = modifiers.walk();
    let written_static = modifiers.children(&mut walk).any(|n| n.kind() == "static");
    written_static
}

/// A deliberately small proof: an argument-free call is the sole returned
/// expression in a parameterless method of a top-level class with no fields,
/// nested types or ancestors. Any import that could introduce another meaning
/// for the qualifier makes the result unknown.
pub(super) fn written_type(source: &str, call: Node<'_>) -> Option<String> {
    if call.kind() != "method_invocation" || call.child_by_field_name("type_arguments").is_some() {
        return None;
    }
    let receiver = call.child_by_field_name("object")?;
    let name = node_text(source, receiver);
    if receiver.kind() != "identifier"
        || !identifier(&name)
        || !ordinary_empty_list(call.child_by_field_name("arguments")?)
    {
        return None;
    }
    let ret = call.parent().filter(|n| n.kind() == "return_statement")?;
    let block = ret.parent().filter(|n| n.kind() == "block")?;
    if children(block)
        .filter(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
        .ne(std::iter::once(ret))
    {
        return None;
    }
    let method = block
        .parent()
        .filter(|n| n.kind() == "method_declaration")?;
    if method.child_by_field_name("body")? != block
        || method.child_by_field_name("type_parameters").is_some()
        || !ordinary_empty_list(method.child_by_field_name("parameters")?)
    {
        return None;
    }
    let body = method.parent().filter(|n| n.kind() == "class_body")?;
    let class = top_level_class(body.parent()?)?;
    if !plain_class(class)
        || !children(body).all(|n| {
            matches!(
                n.kind(),
                "method_declaration" | "constructor_declaration" | "line_comment" | "block_comment"
            )
        })
    {
        return None;
    }
    let root = class.parent()?;
    for import in children(root).filter(|n| n.kind() == "import_declaration") {
        let statement = node_text(source, import);
        let written = statement
            .strip_prefix("import")?
            .trim()
            .strip_suffix(';')?
            .trim();
        if !dotted_name(written) || written.rsplit('.').next() == Some(name.as_str()) {
            return None;
        }
    }
    Some(format!("{}:{name}", package(source, root)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_sitter::{Parser, Tree};

    fn tree(source: &str) -> Tree {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_java::LANGUAGE.into())
            .unwrap();
        let tree = parser.parse(source, None).unwrap();
        assert!(
            !tree.root_node().has_error(),
            "{}",
            tree.root_node().to_sexp()
        );
        tree
    }

    fn find<'t>(node: Node<'t>, kind: &str) -> Node<'t> {
        fn walk<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
            (node.kind() == kind)
                .then_some(node)
                .or_else(|| children(node).find_map(|child| walk(child, kind)))
        }
        walk(node, kind).unwrap()
    }

    #[test]
    fn only_proves_the_written_type_in_the_supported_lexical_shape() {
        let source = "package demo; import org.example.Decoration; class Checkout {
            @Decoration D checkout() { return Pricing.current(); }
        }";
        assert_eq!(
            written_type(source, find(tree(source).root_node(), "method_invocation")),
            Some("demo:Pricing".to_owned())
        );
        for source in [
            "package demo; class C { D checkout(Other Pricing) { return Pricing.current(); } }",
            "package demo; class C { Other Pricing; D checkout() { return Pricing.current(); } }",
            "package demo; class C { D checkout() { Other Pricing = new Other(); return Pricing.current(); } }",
            "package demo; class C extends Base { D checkout() { return Pricing.current(); } }",
            "package demo; import other.Pricing; class C { D checkout() { return Pricing.current(); } }",
            "package demo; import other.*; class C { D checkout() { return Pricing.current(); } }",
            "package demo; import static other.C.Pricing; class C { D checkout() { return Pricing.current(); } }",
        ] {
            assert_eq!(written_type(source, find(tree(source).root_node(), "method_invocation")), None, "{source}");
        }
    }

    #[test]
    fn identity_and_static_eligibility_are_independent() {
        for (source, expected) in [
            (
                "package demo; class Pricing { static D current() { return null; } }",
                true,
            ),
            (
                "package demo; class Pricing { D current() { return null; } }",
                false,
            ),
            (
                "package demo; class Pricing { static D current(int x) { return null; } }",
                false,
            ),
            (
                "package demo; class Pricing extends Base { static D current() { return null; } }",
                false,
            ),
        ] {
            let ast = tree(source);
            assert_eq!(
                type_key(source, find(ast.root_node(), "class_declaration")),
                Some("demo:Pricing".to_owned())
            );
            assert_eq!(
                static_zero_args(find(ast.root_node(), "method_declaration")),
                expected,
                "{source}"
            );
        }
    }
}

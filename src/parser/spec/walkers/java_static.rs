// Java's written receiver is not necessarily a type. This first proof covers
// only an ordinary same-package, zero-argument static call whose caller has
// no lexical value binding that could make the qualifier an expression.
use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::parser::node_text;

/// Named siblings in source order, without restarting the walk at each index.
fn children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut cursor = node.walk();
    let mut next = cursor.goto_first_child();
    std::iter::from_fn(move || {
        while next {
            let item = cursor.node();
            next = cursor.goto_next_sibling();
            if item.is_named() {
                return Some(item);
            }
        }
        None
    })
}

#[derive(Default)]
pub(super) struct JavaStaticProofs {
    programs: HashMap<usize, ProgramFacts>,
    eligible_bodies: HashMap<usize, bool>,
    sole_statements: HashMap<usize, Option<usize>>,
    #[cfg(test)]
    scans: (usize, usize, usize),
}

struct ProgramFacts {
    package: Option<String>,
    named_imports: HashSet<String>,
    unsupported_import: bool,
}

impl JavaStaticProofs {
    fn program(&mut self, source: &str, root: Node<'_>) -> &ProgramFacts {
        self.programs.entry(root.id()).or_insert_with(|| {
            #[cfg(test)]
            {
                self.scans.0 += 1;
            }
            ProgramFacts::read(source, root)
        })
    }

    /// Each block's sole statement (including a negative result) is computed once per tree.
    fn sole_statement(&mut self, block: Node<'_>) -> Option<usize> {
        *self.sole_statements.entry(block.id()).or_insert_with(|| {
            #[cfg(test)]
            {
                self.scans.2 += 1;
            }
            let mut statements = children(block)
                .filter(|node| !matches!(node.kind(), "line_comment" | "block_comment"));
            let only = statements.next()?;
            statements.next().is_none().then(|| only.id())
        })
    }

    fn eligible_body(&mut self, body: Node<'_>) -> bool {
        *self.eligible_bodies.entry(body.id()).or_insert_with(|| {
            #[cfg(test)]
            {
                self.scans.1 += 1;
            }
            children(body).all(|n| {
                matches!(
                    n.kind(),
                    "method_declaration"
                        | "constructor_declaration"
                        | "line_comment"
                        | "block_comment"
                )
            })
        })
    }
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

fn package_name(source: &str, pkg: Node<'_>) -> Option<String> {
    let names = |n: &Node<'_>| matches!(n.kind(), "identifier" | "scoped_identifier");
    let mut parts = children(pkg).filter(names);
    let name = node_text(source, parts.next()?);
    (parts.next().is_none() && dotted_name(&name)).then_some(name)
}

fn import_name(source: &str, node: Node<'_>) -> Option<String> {
    let statement = node_text(source, node);
    let written = statement
        .strip_prefix("import")?
        .trim()
        .strip_suffix(';')?
        .trim();
    if !dotted_name(written) {
        return None;
    }
    written.rsplit('.').next().map(str::to_owned)
}

impl ProgramFacts {
    fn read(source: &str, root: Node<'_>) -> Self {
        let mut package = Some(String::new());
        let mut seen_package = false;
        let mut named_imports = HashSet::new();
        let mut unsupported_import = false;
        for node in children(root) {
            match node.kind() {
                "package_declaration" => {
                    package = if seen_package {
                        None
                    } else {
                        package_name(source, node)
                    };
                    seen_package = true;
                }
                "import_declaration" => {
                    if let Some(name) = import_name(source, node) {
                        named_imports.insert(name);
                    } else {
                        unsupported_import = true;
                    }
                }
                _ => {}
            }
        }
        Self {
            package,
            named_imports,
            unsupported_import,
        }
    }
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
pub(super) fn type_key(
    proofs: &mut JavaStaticProofs,
    source: &str,
    node: Node<'_>,
) -> Option<String> {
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
            .and_then(|name| {
                proofs
                    .program(source, root)
                    .package
                    .as_ref()
                    .map(|p| format!("{p}:{name}"))
            })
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
pub(super) fn written_type(
    proofs: &mut JavaStaticProofs,
    source: &str,
    call: Node<'_>,
) -> Option<String> {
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
        || !proofs.eligible_body(body)
        || proofs.sole_statement(block) != Some(ret.id())
    {
        return None;
    }
    let facts = proofs.program(source, class.parent()?);
    if facts.unsupported_import || facts.named_imports.contains(&name) {
        return None;
    }
    Some(format!("{}:{name}", facts.package.as_ref()?))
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
            written_type(
                &mut JavaStaticProofs::default(),
                source,
                find(tree(source).root_node(), "method_invocation")
            ),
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
            assert_eq!(written_type(&mut JavaStaticProofs::default(), source, find(tree(source).root_node(), "method_invocation")), None, "{source}");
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
                type_key(
                    &mut JavaStaticProofs::default(),
                    source,
                    find(ast.root_node(), "class_declaration")
                ),
                Some("demo:Pricing".to_owned())
            );
            assert_eq!(
                static_zero_args(find(ast.root_node(), "method_declaration")),
                expected,
                "{source}"
            );
        }
    }
    #[test]
    fn visits_each_program_and_eligible_class_body_once_for_ordinary_calls() {
        let source = "package demo; import other.Decoration;
            class Checkout {
                @Decoration D first() { return Pricing.current(); }
                D second() { return Pricing.previous(); }
            }
            class Billing { D invoice() { return Pricing.current(); } }
            class Pricing { static D current() { return null; } }";
        let ast = tree(source);
        let mut facts = JavaStaticProofs::default();
        let classes: Vec<_> = children(ast.root_node())
            .filter(|node| node.kind() == "class_declaration")
            .collect();
        let mut keys = Vec::new();
        let mut receivers = Vec::new();
        for class in classes {
            keys.push(type_key(&mut facts, source, class).unwrap());
            for method in children(class.child_by_field_name("body").unwrap())
                .filter(|item| item.kind() == "method_declaration")
            {
                let body = method.child_by_field_name("body").unwrap();
                if let Some(call) = children(body)
                    .flat_map(children)
                    .find(|node| node.kind() == "method_invocation")
                {
                    receivers.push(written_type(&mut facts, source, call).unwrap());
                }
            }
        }
        assert_eq!(keys, ["demo:Checkout", "demo:Billing", "demo:Pricing"]);
        assert_eq!(receivers, ["demo:Pricing"; 3]);
        assert_eq!(facts.scans, (1, 2, 3));
    }

    #[test]
    fn caches_keep_rejected_and_eligible_java_facts_separate() {
        let source = "package demo; import other.ArchivedPricing;
            class WithField {
                int count;
                D rejected() { return Pricing.current(); }
            }
            class Checkout {
                D imported() { return ArchivedPricing.current(); }
                D multiple() { int count = 1; return Pricing.current(); }
                D eligible() { /* load current price */ return Pricing.current(); }
            }";
        let ast = tree(source);
        let mut proofs = JavaStaticProofs::default();
        let calls: Vec<_> = children(ast.root_node())
            .filter_map(|class| class.child_by_field_name("body"))
            .flat_map(children)
            .filter_map(|method| method.child_by_field_name("body"))
            .flat_map(children)
            .filter(|statement| statement.kind() == "return_statement")
            .flat_map(children)
            .filter(|node| node.kind() == "method_invocation")
            .collect();
        let expected = [None, None, None, Some("demo:Pricing".to_owned())];
        for _ in 0..2 {
            let actual: Vec<_> = calls
                .iter()
                .map(|&call| written_type(&mut proofs, source, call))
                .collect();
            assert_eq!(actual, expected);
        }
        // Both positive and negative block results were reused. The field-bearing
        // class was rejected before a block scan.
        assert_eq!(proofs.scans, (1, 2, 3));
    }
}

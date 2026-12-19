//! Proof of inert TypeScript module evaluation, excluding its named dependencies (#623).
//!
//! Source: TypeScript 0.23.2 node-types.json, ECMAScript ModuleEvaluation and
//! ClassDefinitionEvaluation. Function bodies do not run at declaration. An
//! initializer or class definition can run code; accept only the forms below.

use tree_sitter::Node;

pub(crate) fn sibling_imports(source: &str, root: Node<'_>) -> Option<Vec<String>> {
    if root.has_error() {
        return None;
    }
    let mut imports = Vec::new();
    for node in root.named_children(&mut root.walk()) {
        match node.kind() {
            "import_statement" | "export_statement" => {
                if let Some(stem) = module_statement(source, node)? {
                    imports.push(stem.to_owned());
                }
            }
            _ if inert_declaration(node) => {}
            _ => return None,
        }
    }
    imports.sort_unstable();
    imports.dedup();
    Some(imports)
}

/// None is unknown; Some(None) is a declaration with no evaluated import.
fn module_statement<'a>(source: &'a str, node: Node<'_>) -> Option<Option<&'a str>> {
    if child_kind(node, "import_attribute") {
        return None;
    }
    if child_kind(node, "type") {
        return Some(None);
    }
    if let Some(path) = node.child_by_field_name("source") {
        return stem(source.get(path.byte_range())?).map(Some);
    }
    (node.kind() == "export_statement"
        && node
            .named_children(&mut node.walk())
            .all(|child| child.kind() == "export_clause" || inert_declaration(child)))
    .then_some(None)
}

fn child_kind(node: Node<'_>, kind: &str) -> bool {
    node.children(&mut node.walk())
        .any(|child| child.kind() == kind)
}

fn stem(literal: &str) -> Option<&str> {
    let quote = literal.chars().next()?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    let stem = literal
        .strip_prefix(quote)?
        .strip_suffix(quote)?
        .strip_prefix("./")?;
    let mut bytes = stem.bytes();
    (bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$'))
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')))
    .then_some(stem)
}

fn inert_declaration(node: Node<'_>) -> bool {
    match node.kind() {
        "comment"
        | "hash_bang_line"
        | "empty_statement"
        | "interface_declaration"
        | "type_alias_declaration"
        | "ambient_declaration"
        | "function_declaration"
        | "generator_function_declaration"
        | "function_signature" => true,
        "expression_statement" => node
            .named_children(&mut node.walk())
            .filter(|child| child.kind() != "comment")
            .all(|child| child.kind() == "string"),
        "lexical_declaration" | "variable_declaration" => node
            .named_children(&mut node.walk())
            .all(|child| child.kind() == "comment" || inert_variable(child)),
        "class_declaration" | "abstract_class_declaration" => inert_class(node),
        _ => false,
    }
}

fn inert_variable(node: Node<'_>) -> bool {
    node.kind() == "variable_declarator"
        && node
            .child_by_field_name("name")
            .is_some_and(|name| name.kind() == "identifier")
        && node.child_by_field_name("value").is_none_or(literal_value)
}

fn literal_value(node: Node<'_>) -> bool {
    if primitive_literal(node) {
        return true;
    }
    if node.kind() != "as_expression" {
        return false;
    }
    let mut cursor = node.walk();
    let mut children = node.children(&mut cursor).filter(|child| !child.is_extra());
    matches!(
        (children.next(), children.next(), children.next(), children.next()),
        (Some(value), Some(as_token), Some(const_token), None)
            if value.is_named()
                && primitive_literal(value)
                && !as_token.is_named()
                && as_token.kind() == "as"
                && !const_token.is_named()
                && const_token.kind() == "const"
    )
}

fn primitive_literal(node: Node<'_>) -> bool {
    matches!(node.kind(), "number" | "string" | "true" | "false" | "null")
}

fn inert_class(node: Node<'_>) -> bool {
    node.named_children(&mut node.walk())
        .all(|child| match child.kind() {
            "class_body" => child.named_children(&mut child.walk()).all(inert_member),
            "class_heritage" => child
                .named_children(&mut child.walk())
                .all(|clause| matches!(clause.kind(), "implements_clause" | "comment")),
            "type_identifier" | "type_parameters" | "comment" => true,
            _ => false,
        })
}

fn inert_member(node: Node<'_>) -> bool {
    if node.kind() == "comment" {
        return true;
    }
    let plain_key = node.child_by_field_name("name").is_some_and(|key| {
        matches!(
            key.kind(),
            "property_identifier" | "private_property_identifier" | "string" | "number"
        )
    });
    if !plain_key || child_kind(node, "decorator") {
        return false;
    }
    match node.kind() {
        "method_definition" | "abstract_method_signature" | "method_signature" => {
            node.child_by_field_name("parameters").is_none_or(|params| {
                params
                    .named_children(&mut params.walk())
                    .all(|param| !child_kind(param, "decorator"))
            })
        }
        "public_field_definition" => node.child_by_field_name("value").is_none_or(literal_value),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::parser::{parse_file_for_index, Language};

    fn summary(source: &str) -> Option<Vec<String>> {
        parse_file_for_index(source, "module.ts", Language::TypeScript)
            .unwrap()
            .ts_module_imports
    }

    #[test]
    fn inert_module_records_only_evaluated_sibling_dependencies() {
        assert_eq!(
            summary("import type { Remote } from 'package'; import './setup'; export {x} from './values';\n\
                     export class Worker { run(v = calculate()) { return v; } }\n\
                     export const x = 1;"),
            Some(vec!["setup".into(), "values".into()])
        );
        assert_eq!(summary("// nothing evaluated\n"), Some(vec![]));
    }

    #[test]
    fn inert_module_accepts_only_direct_const_assertions_of_primitives() {
        for value in [
            "'demo' as const",
            "42 /* value */ as const",
            "true as const",
        ] {
            assert_eq!(
                summary(&format!("export const value = {value};")),
                Some(vec![])
            );
        }
        for value in [
            "'demo' as string",
            "('demo') as const",
            "'demo' + 'x' as const",
            "'demo'.length as const",
            "String('demo') as const",
        ] {
            assert_eq!(
                summary(&format!("export const value = {value};")),
                None,
                "{value}"
            );
        }
    }

    #[test]
    fn no_inert_fact_for_unknown_evaluation() {
        for source in [
            "initialize();",
            "const result = initialize();",
            "const {x} = object;",
            "class Worker extends Base {}",
            "class Worker { static { initialize(); } }",
            "class Worker { static value = initialize(); }",
            "class Worker { [initialize()]() {} }",
            "class Worker { run(@registered x: number) {} }",
            "import './nested/setup';",
            "import 'framework';",
            "export * from 'framework';",
            "import legacy = require('framework');",
        ] {
            assert_eq!(summary(source), None, "{source}");
        }
    }
}

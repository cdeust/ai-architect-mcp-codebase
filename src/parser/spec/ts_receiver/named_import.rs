//! The names that a file imports from a module beside it.

use std::collections::HashMap;

use tree_sitter::Node;

use super::member_write::identifier_key;
use super::syntax::text;

/// The local name of each import, with the offset that binds it and `<module>::<name>`, the class it stands for.
pub(super) type NamedImports = HashMap<String, (usize, String)>;

pub(super) fn plain_word(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$'))
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
}

/// Source: tree-sitter-typescript 0.23.2 node-types.json, import_statement,
/// source, import_clause, named_imports, and import_specifier.name/alias.
pub(super) fn record_named_import(source: &str, node: Node, imports: &mut NamedImports) {
    if node
        .children(&mut node.walk())
        .any(|n| matches!(n.kind(), "type" | "import_attribute"))
    {
        return;
    }
    let Some(path) = node.child_by_field_name("source") else {
        return;
    };
    let literal = text(source, path);
    let Some(stem) = literal
        .get(1..literal.len().saturating_sub(1))
        .and_then(|path| path.strip_prefix("./"))
    else {
        return;
    };
    if !plain_word(stem) {
        return;
    }
    let Some(clause) = node
        .named_children(&mut node.walk())
        .find(|n| n.kind() == "import_clause")
    else {
        return;
    };
    let Some(list) = clause
        .named_children(&mut clause.walk())
        .find(|n| n.kind() == "named_imports")
    else {
        return;
    };
    for item in list
        .named_children(&mut list.walk())
        .filter(|n| n.kind() == "import_specifier")
    {
        if item.children(&mut item.walk()).any(|n| n.kind() == "type") {
            continue;
        }
        let Some(name) = item
            .child_by_field_name("name")
            .filter(|n| n.kind() == "identifier")
        else {
            continue;
        };
        let local = item.child_by_field_name("alias").unwrap_or(name);
        let Some(imported) = identifier_key(text(source, name)) else {
            continue;
        };
        let Some(binding) = identifier_key(text(source, local)) else {
            continue;
        };
        if plain_word(&imported) && plain_word(&binding) {
            imports.insert(
                binding.into_owned(),
                (local.start_byte(), format!("{stem}::{imported}")),
            );
        }
    }
}

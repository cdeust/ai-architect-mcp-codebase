//! The semantic name `package:Type` of a top-level Java type, which the HTTP contracts of Spring compare.
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write;

use tree_sitter::Node;

use crate::parser::node_text;

/// A package as each type of a file holds it: itself, or its digest when that is shorter. The graph keeps one for each type,
/// and a package of 360,000 letters over 24,000 classes took 8 GB. No package has the form of a digest: `#` is no letter.
pub(crate) fn package_key(package: &str) -> String {
    let mut key = String::from("#");
    for byte in Sha256::digest(package.as_bytes()) {
        // Writing to a text does not fail.
        let _ = write!(key, "{byte:02x}");
    }
    if package.len() <= key.len() {
        package.to_owned()
    } else {
        key
    }
}

/// The package of each tree, by its root, as [`package_key`] writes it. `None`: one that this module cannot read.
#[derive(Default)]
pub(super) struct Packages(HashMap<usize, Option<String>>);

impl Packages {
    /// `None` for a nested type. "?" for a top-level type whose name or package this module cannot read.
    pub(super) fn type_key(&mut self, source: &str, node: Node<'_>) -> Option<String> {
        let root = node.parent().filter(|it| it.kind() == "program")?;
        let package = self.0.entry(root.id());
        let package = package
            .or_insert_with(|| {
                let written = package_of(source, root);
                written.map(|it| package_key(&it))
            })
            .as_ref();
        let name = node.child_by_field_name("name");
        let name = name
            .map(|it| node_text(source, it))
            .filter(|it| identifier(it));
        let key = package
            .zip(name)
            .map(|(package, name)| format!("{package}:{name}"));
        Some(key.unwrap_or_else(|| "?".to_owned()))
    }
}

fn package_of(source: &str, root: Node<'_>) -> Option<String> {
    let mut cursor = root.walk();
    let mut written = root
        .named_children(&mut cursor)
        .filter(|it| it.kind() == "package_declaration");
    let Some(package) = written.next() else {
        return Some(String::new());
    };
    let is_alone = written.next().is_none();
    let mut cursor = package.walk();
    let mut names = package
        .named_children(&mut cursor)
        .filter(|it| matches!(it.kind(), "identifier" | "scoped_identifier"));
    let name = node_text(source, names.next()?);
    (is_alone && names.next().is_none() && name.split('.').all(identifier)).then_some(name)
}

fn identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'$')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(source: &str) -> Vec<Option<String>> {
        let mut parser = tree_sitter::Parser::new();
        let language = tree_sitter_java::LANGUAGE.into();
        parser.set_language(&language).expect("the grammar");
        let tree = parser.parse(source, None).expect("a tree");
        let mut packages = Packages::default();
        let mut found = Vec::new();
        let mut left = vec![tree.root_node()];
        while let Some(node) = left.pop() {
            if node.kind() == "class_declaration" {
                found.push(packages.type_key(source, node));
            }
            let mut cursor = node.walk();
            left.extend(node.named_children(&mut cursor));
        }
        found
    }

    #[test]
    fn a_top_level_type_has_a_key_and_a_nested_one_has_none() {
        let own = |it: &str| Some(it.to_owned());
        assert_eq!(
            keys("package a.b; class A { class B {} }"),
            [own("a.b:A"), None]
        );
        assert_eq!(keys("class A {}"), [own(":A")]);
        let (long, longer) = ("a.".repeat(32) + "b", "a.".repeat(32) + "bc");
        let of = |package: &str| keys(&format!("package {package}; class A {{}}"));
        assert_eq!(of(&long), [own(&format!("{long}:A"))]);
        assert_eq!(of(&longer), [own(&format!("{}:A", package_key(&longer)))]);
        assert_eq!(package_key(&longer).len(), 65);
        assert_ne!(package_key(&longer), package_key(&(longer.clone() + "d")));
        assert_eq!(keys("package a; class \u{c9} {}"), [own("?")]);
        assert_eq!(keys("package \u{e9}; class A {}"), [own("?")]);
    }
}

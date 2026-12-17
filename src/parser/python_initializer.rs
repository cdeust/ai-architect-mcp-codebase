//! Narrow source proof that a Python package initializer performs no imports,
//! binding changes or calls. Only comments and an optional literal docstring.

use super::parse_with_timeout;
use tree_sitter::{Node, Parser};

pub(crate) fn is_path(path: &str) -> bool {
    path.rsplit('/').next() == Some("__init__.py")
}

pub(crate) fn is_inert(source: &str) -> bool {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return false;
    }
    let Ok(tree) = parse_with_timeout(&mut parser, source) else {
        return false;
    };
    let root = tree.root_node();
    if root.kind() != "module" || root.has_error() {
        return false;
    }
    let mut cursor = root.walk();
    let mut statements = root
        .named_children(&mut cursor)
        .filter(|node| node.kind() != "comment");
    match statements.next() {
        None => true,
        Some(statement) => plain_docstring(statement, source) && statements.next().is_none(),
    }
}

fn plain_docstring(statement: Node<'_>, source: &str) -> bool {
    if statement.kind() != "expression_statement" || statement.named_child_count() != 1 {
        return false;
    }
    let Some(string) = statement
        .named_child(0)
        .filter(|node| node.kind() == "string")
    else {
        return false;
    };
    let Some(start) = string
        .named_child(0)
        .filter(|node| node.kind() == "string_start")
    else {
        return false;
    };
    // Reject f/t strings, byte strings and new grammar forms by default.
    let Ok(start) = start.utf8_text(source.as_bytes()) else {
        return false;
    };
    if !matches!(
        start.trim_end_matches(['\'', '"']),
        "" | "r" | "R" | "u" | "U"
    ) {
        return false;
    }
    let mut cursor = string.walk();
    let plain = string.named_children(&mut cursor).all(|node| {
        matches!(
            node.kind(),
            "string_start" | "string_content" | "string_end"
        )
    });
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_comments_and_one_plain_docstring_are_inert() {
        for source in [
            "",
            "# comment\n\n",
            "\"pkg\"\n",
            "# note\nr\"\"\"Package.\"\"\"\n# end\n",
        ] {
            assert!(is_inert(source), "{source:?}");
        }
        for source in [
            "from . import child\n",
            "\"pkg\"\nchild = other\n",
            "f\"{callback()}\"\n",
            "t\"{callback()}\"\n",
            "b\"not a docstring\"\n",
            "def f():\n    pass\n",
            "\"a\"\n\"b\"\n",
            "\"unterminated\n",
        ] {
            assert!(!is_inert(source), "{source:?}");
        }
    }
}

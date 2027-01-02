//! Which variable of a file a name is, by where it stands (JLS §6.3, §6.4.1). A parameter of another method has the name of a
//! package or of an inherited constant, and is neither.
use super::lower::{child, fields};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

/// What the file says of a name at one place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Named {
    /// A variable that may be constant (JLS §4.12.4).
    Constant,
    Variable,
    /// A variable that this file does not show, one of a pattern or a lambda, or no variable.
    Unseen,
}

#[derive(Debug)]
struct Scope {
    end: usize,
    parent: Option<usize>,
    /// The body of a class with a supertype: a name that it does not declare may be a member that it inherits, which hides
    /// those around the class.
    is_heir: bool,
}

#[derive(Debug)]
struct Declared {
    /// Where it begins to be in scope.
    from: usize,
    is_constant: bool,
}

#[derive(Debug, Default)]
pub(super) struct Scopes {
    /// In the order of the text, with the start of each.
    starts: Vec<usize>,
    all: Vec<Scope>,
    names: HashMap<String, usize>,
    /// By scope and name.
    declared: HashMap<(usize, usize), Declared>,
}

impl Scopes {
    pub(super) fn of(source: &str, root: Node) -> Self {
        let (mut found, mut open, mut heirs) = (Self::default(), Vec::new(), HashSet::new());
        let mut cursor = root.walk();
        loop {
            let node = cursor.node();
            while open
                .last()
                .is_some_and(|it: &usize| found.ends_before(*it, node))
            {
                open.pop();
            }
            heirs.extend(heir(node));
            if is_scope(node.kind()) {
                found.starts.push(node.start_byte());
                found.all.push(Scope {
                    end: node.end_byte(),
                    parent: open.last().copied(),
                    is_heir: heirs.contains(&node.id()),
                });
                open.push(found.all.len() - 1);
            }
            if let Some(scope) = open.last() {
                found.declare(source, node, *scope);
            }
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return found;
                }
            }
        }
    }

    fn ends_before(&self, scope: usize, node: Node) -> bool {
        self.all[scope].end <= node.start_byte()
    }

    /// The variables that this node declares.
    fn declare(&mut self, source: &str, node: Node, scope: usize) {
        let mut add = |name: Node, from: usize, is_constant: bool| {
            let text = source.get(name.byte_range()).unwrap_or_default();
            let next = self.names.len();
            let name = *self.names.entry(text.to_owned()).or_insert(next);
            let it = Declared { from, is_constant };
            self.declared.entry((scope, name)).or_insert(it);
        };
        match node.kind() {
            "field_declaration" | "constant_declaration" | "local_variable_declaration" => {
                let is_final = node.kind() == "constant_declaration"
                    || child(node, "modifiers").is_some_and(|it| child(it, "final").is_some());
                let is_local = node.kind() == "local_variable_declaration";
                for it in fields(node, "declarator") {
                    let is_constant = is_final && it.child_by_field_name("value").is_some();
                    if let Some(name) = it.child_by_field_name("name") {
                        let from = if is_local { name.start_byte() } else { 0 };
                        add(name, from, is_constant);
                    }
                }
            }
            "formal_parameter"
            | "catch_formal_parameter"
            | "enhanced_for_statement"
            | "resource" => {
                if let Some(name) = node.child_by_field_name("name") {
                    add(name, 0, false);
                }
            }
            _ => {}
        }
    }

    pub(super) fn named(&self, source: &str, node: Node) -> Named {
        let name = source.get(node.byte_range()).unwrap_or_default();
        let Some(name) = self.names.get(name) else {
            return Named::Unseen;
        };
        let at = node.start_byte();
        let mut next = self.starts.partition_point(|it| *it <= at).checked_sub(1);
        while let Some(index) = next {
            let scope = &self.all[index];
            next = scope.parent;
            if scope.end <= at {
                continue;
            }
            match self.declared.get(&(index, *name)) {
                Some(it) if it.from > at => {}
                Some(it) if it.is_constant => return Named::Constant,
                Some(_) => return Named::Variable,
                None => {}
            }
            if scope.is_heir {
                return Named::Unseen;
            }
        }
        Named::Unseen
    }
}

/// The body of a class that has a supertype, by its declaration.
fn heir(node: Node) -> Option<usize> {
    let body = match node.kind() {
        "object_creation_expression" => child(node, "class_body"),
        "class_declaration"
        | "record_declaration"
        | "enum_declaration"
        | "interface_declaration" => {
            let above = ["superclass", "super_interfaces", "extends_interfaces"];
            let is_heir = above.iter().any(|it| child(node, it).is_some());
            node.child_by_field_name("body").filter(|_| is_heir)
        }
        _ => None,
    };
    body.map(|it| it.id())
}

fn is_scope(kind: &str) -> bool {
    matches!(
        kind,
        "class_body"
            | "interface_body"
            | "annotation_type_body"
            | "enum_body"
            | "record_declaration"
            | "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration"
            | "lambda_expression"
            | "block"
            | "constructor_body"
            | "switch_block"
            | "for_statement"
            | "enhanced_for_statement"
            | "try_with_resources_statement"
            | "catch_clause"
    )
}

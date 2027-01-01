//! A node with what the walk knows of its place, so that it never asks the tree for a parent or a sibling.

use tree_sitter::Node;

use super::grammars::Where;

#[derive(Clone, Copy)]
pub(super) struct Stand<'t> {
    pub node: Node<'t>,
    pub parent: Option<Node<'t>>,
    /// No sibling before it is of its kind.
    is_first_of_its_kind: bool,
}

impl<'t> Stand<'t> {
    pub(super) fn root(node: Node<'t>) -> Self {
        Stand {
            node,
            parent: None,
            is_first_of_its_kind: true,
        }
    }

    pub(super) fn is_in(&self, kind: &str) -> bool {
        self.parent.is_some_and(|parent| parent.kind() == kind)
    }
}

/// A named child, as its parent holds it.
pub(super) struct Child<'t> {
    pub stand: Stand<'t>,
    field: Option<&'t str>,
    /// What stands before it, but for type arguments (`A::<String>of`), a brace and comments.
    after: &'t str,
    is_first: bool,
}

/// The named children of `parent`, in one pass.
pub(super) fn children_of<'t>(parent: Node<'t>) -> Vec<Child<'t>> {
    let mut cursor = parent.walk();
    let mut children: Vec<Child> = Vec::new();
    let mut kinds: Vec<u16> = Vec::new();
    let mut after = "";
    let mut goes_on = cursor.goto_first_child();
    while goes_on {
        let node = cursor.node();
        if node.is_named() {
            // As many as the grammar has, and not as the file has.
            let is_first_of_its_kind = !kinds.contains(&node.kind_id());
            if is_first_of_its_kind {
                kinds.push(node.kind_id());
            }
            children.push(Child {
                stand: Stand {
                    node,
                    parent: Some(parent),
                    is_first_of_its_kind,
                },
                field: cursor.field_name(),
                after,
                is_first: children.is_empty(),
            });
        }
        if !matches!(node.kind(), "type_arguments" | "{") && !node.is_extra() {
            after = node.kind();
        }
        goes_on = cursor.goto_next_sibling();
    }
    children
}

impl Child<'_> {
    pub(super) fn is_at(&self, place: Where, parent: Stand) -> bool {
        match place {
            Where::Any => true,
            Where::Field(name) => self.field == Some(name),
            Where::Leaf => self.stand.node.child_count() == 0,
            Where::Kind(kind) => self.stand.node.kind() == kind,
            Where::Only(name) => self.field == Some(name) && parent.node.named_child_count() == 1,
            Where::First => self.is_first,
            Where::After(token) => self.after == token,
            Where::Leading(name) => self.field == Some(name) && parent.is_first_of_its_kind,
        }
    }
}

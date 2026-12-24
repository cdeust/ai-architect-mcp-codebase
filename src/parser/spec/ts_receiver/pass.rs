//! The one depth-first pass over the tree of a file that reads its facts.

use tree_sitter::Node;

use super::binding::record_binding;
use super::class_facts::record_class;
use super::facts::FileFacts;
use super::member_write;
use super::named_import::record_named_import;
use super::prototype::observes_prototype;
use super::syntax::{operand, span, text, Span, CLASS_KINDS, FUNCTION_KINDS, TARGET_WRAPPER_KINDS};

/// One node of the pass, with what its ancestors say about it.
#[derive(Clone, Copy)]
pub(super) struct Frame<'t> {
    pub(super) node: Node<'t>,
    pub(super) parent: Option<Node<'t>>,
    pub(super) grandparent: Option<Node<'t>>,
    pub(super) great_grandparent: Option<Node<'t>>,
    /// `(p, t)`: `t` is `node` or the outermost `TARGET_WRAPPER_KINDS` node of
    /// which `node` is the operand, and `p` is `t`'s parent.
    pub(super) target: Option<(Node<'t>, Node<'t>)>,
    /// (innermost, outermost) function span enclosing `node`.
    pub(super) scope: Option<(Span, Span)>,
    /// Class whose lexical instance `this` reaches this node, if proven.
    pub(super) this_owner: Option<usize>,
}

impl Frame<'_> {
    fn instance_member_owner(self) -> Option<usize> {
        if self.parent?.kind() != "class_body"
            || self
                .node
                .children(&mut self.node.walk())
                .any(|child| child.kind() == "static")
        {
            return None;
        }
        let class = self.grandparent?;
        CLASS_KINDS.contains(&class.kind()).then(|| class.id())
    }
}

/// The facts of the tree under `root`, in one depth-first pass, and the number
/// of nodes visited.
pub(super) fn build_facts(source: &str, root: Node) -> (FileFacts, usize) {
    let mut facts = FileFacts::default();
    let mut visits = 0;
    let mut stack = vec![Frame {
        node: root,
        parent: None,
        grandparent: None,
        great_grandparent: None,
        target: None,
        scope: None,
        this_owner: None,
    }];
    while let Some(f) = stack.pop() {
        visits += 1;
        let n = f.node;
        if let Some(key) = member_write::write_key(source, &f) {
            if let Some(key) = key {
                facts.written_field_keys.insert(key.to_owned());
            } else {
                facts.unknown_field_write = true;
            }
        }
        record_binding(source, &f, &mut facts);
        if n.kind() == "call_expression" {
            if let Some(scope) = f.scope {
                facts.calls.insert(n.id(), scope);
            }
        }
        facts.prototype_observed |= observes_prototype(source, n);
        if f.parent.is_some_and(|parent| parent.kind() == "program") && !n.has_error() {
            if n.kind() == "import_statement" {
                record_named_import(source, n, &mut facts.imports);
            } else if n.kind() == "export_statement"
                && !n
                    .children(&mut n.walk())
                    .any(|child| matches!(child.kind(), "default" | "declare"))
            {
                if let Some(class) = n
                    .child_by_field_name("declaration")
                    .filter(|child| child.kind() == "class_declaration")
                {
                    if let Some(name) = class.child_by_field_name("name") {
                        facts.exported_classes.insert(text(source, name).to_owned());
                    }
                }
            }
        }
        facts.member_writes.record(source, &f);
        record_class(source, &f, &mut facts.classes);
        let operand = if TARGET_WRAPPER_KINDS.contains(&n.kind()) {
            operand(n).map(|o| o.id())
        } else {
            None
        };
        let scope = if FUNCTION_KINDS.contains(&n.kind()) {
            let s = span(n);
            Some((s, f.scope.map_or(s, |(_, outer)| outer)))
        } else {
            f.scope
        };
        let this_owner = match n.kind() {
            "method_definition" | "public_field_definition" => f.instance_member_owner(),
            kind if CLASS_KINDS.contains(&kind)
                || (kind != "arrow_function" && FUNCTION_KINDS.contains(&kind)) =>
            {
                None
            }
            _ => f.this_owner,
        };
        let mut cursor = n.walk();
        for c in n.children(&mut cursor) {
            stack.push(Frame {
                node: c,
                parent: Some(n),
                grandparent: f.parent,
                great_grandparent: f.grandparent,
                target: if operand == Some(c.id()) {
                    f.target
                } else {
                    Some((n, c))
                },
                scope,
                // The base expression is evaluated before the nested class
                // binds its own instance. Only its body changes the owner.
                this_owner: if c.kind() == "class_heritage" && CLASS_KINDS.contains(&n.kind()) {
                    f.this_owner
                } else {
                    this_owner
                },
            });
        }
    }
    for occurrences in facts.names.values_mut() {
        occurrences.sort_by_key(|o| o.start);
    }
    facts.member_writes.sort();
    (facts, visits)
}

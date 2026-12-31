//! The entry of the reader, and what each part of it shares.
use super::{Expr, ExprId, Name, Stmt, StmtId, TypeId, Unit};
use std::collections::HashMap;
use tree_sitter::Node;

/// The ids that the walk of the same tree gave to its declarations and its call sites, by node of the tree. A site is
/// thus known by identity, and never by its line and its name, which `a.b().b()` gives twice.
#[derive(Debug, Default)]
pub(crate) struct GraphIds {
    pub(crate) declarations: HashMap<usize, Name>,
    pub(crate) sites: HashMap<usize, u32>,
}

/// Where the reader is: the type and the method whose body it reads.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Place {
    pub(super) of: Option<TypeId>,
    pub(super) method: Option<u32>,
}

pub(super) struct Lower<'a> {
    pub(super) source: &'a str,
    pub(super) ids: &'a GraphIds,
    pub(super) unit: Unit,
    pub(super) place: Place,
}

/// Reads one file. precondition: `root` is the root of the Java tree of `source`, within the depth limit of the parser,
/// and `ids` come from the walk of this same tree.
pub(crate) fn lower(source: &str, root: Node, ids: &GraphIds) -> Unit {
    let mut lower = Lower {
        source,
        ids,
        unit: Unit::default(),
        place: Place::default(),
    };
    for child in children(root) {
        match child.kind() {
            "package_declaration" => lower.package(child),
            "import_declaration" => lower.import(child),
            _ => {
                lower.type_declaration(child);
            }
        }
    }
    lower.named_by_annotations(root);
    if root.has_error() || is_generated(source, root) {
        lower.unit.mentions.extend(super::mentions::names(source));
    }
    super::generated::complete(&mut lower.unit);
    lower.unit
}

/// Whether a tool wrote the file, by a comment before the first type or by the annotation `@Generated` on it.
fn is_generated(source: &str, root: Node) -> bool {
    let mut cursor = root.walk();
    let found = root.named_children(&mut cursor).any(|it| {
        let text = || source.get(it.byte_range()).unwrap_or_default();
        match it.kind() {
            "line_comment" | "block_comment" => super::mentions::says_generated(text()),
            _ => child(it, "modifiers").is_some_and(|marks| {
                let ends = |it: &str| it == "Generated" || it.ends_with(".Generated");
                let name = |it: Node| it.child_by_field_name("name").map(|it| it.byte_range());
                let names = children(marks).into_iter().filter_map(name);
                names.filter_map(|it| source.get(it)).any(ends)
            }),
        }
    });
    found
}

/// The named children, without the comments that a grammar allows everywhere.
pub(super) fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .filter(|it| !it.is_extra())
        .collect();
    found
}

pub(super) fn child<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).find(|it| it.kind() == kind);
    found
}

pub(super) fn fields<'t>(node: Node<'t>, field: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    let found = node
        .children_by_field_name(field, &mut cursor)
        .filter(|it| it.is_named())
        .collect();
    found
}

impl Lower<'_> {
    pub(super) fn text(&self, node: Node) -> Name {
        self.text_of(node).into()
    }

    pub(super) fn field_text(&self, node: Node, field: &str) -> Name {
        node.child_by_field_name(field)
            .map_or_else(Name::default, |it| self.text(it))
    }

    pub(super) fn add(&mut self, expr: Expr) -> ExprId {
        self.unit.exprs.push(expr);
        (self.unit.exprs.len() - 1) as ExprId
    }

    pub(super) fn add_stmt(&mut self, stmt: Stmt) -> StmtId {
        self.unit.stmts.push(stmt);
        (self.unit.stmts.len() - 1) as StmtId
    }

    /// A dotted name without the space and the comments that may stand in it.
    fn path(&self, node: Node) -> String {
        if node.kind() == "identifier" {
            return self.text(node).into();
        }
        let parts: Vec<String> = children(node).into_iter().map(|it| self.path(it)).collect();
        parts.join(".")
    }

    fn package(&mut self, node: Node) {
        let named = |it: &Node| matches!(it.kind(), "identifier" | "scoped_identifier");
        if let Some(name) = children(node).into_iter().find(named) {
            self.unit.package = self.path(name).into();
        }
    }

    fn import(&mut self, node: Node) {
        let named = |it: &Node| matches!(it.kind(), "identifier" | "scoped_identifier");
        let Some(name) = children(node).into_iter().find(named) else {
            return;
        };
        let import = super::Import {
            path: self.path(name).into(),
            is_static: child(node, "static").is_some(),
            on_demand: child(node, "asterisk").is_some(),
        };
        self.unit.imports.push(import);
    }
}

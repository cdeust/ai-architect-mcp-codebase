//! The entry of the reader, and what each part of it shares.
use super::{Expr, ExprId, Name, Stmt, StmtId, TypeId, Unit};
use std::collections::{HashMap, HashSet};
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
    /// The type of each body, by node of the tree.
    pub(super) bodies: HashMap<usize, TypeId>,
    /// The methods that the source gives a type to which a processor adds some, by their names in lower case.
    pub(super) written: HashMap<TypeId, HashSet<String>>,
    /// What the annotations ask of the imports, which a file may have as many of.
    pub(super) imported: Imported,
}

#[derive(Default)]
pub(super) struct Imported {
    /// The names that an import takes from Lombok.
    pub(super) of_lombok: HashSet<String>,
    pub(super) all_of_lombok: bool,
    /// An `Immutable` that is not the one of the library Immutables.
    pub(super) immutable: bool,
}

/// Reads one file. precondition: `root` is the root of the Java tree of `source`, within the depth limit of the parser,
/// and `ids` come from the walk of this same tree.
pub(crate) fn lower(source: &str, root: Node, ids: &GraphIds) -> Unit {
    let mut lower = Lower {
        source,
        ids,
        unit: Unit::default(),
        place: Place::default(),
        bodies: HashMap::new(),
        written: HashMap::new(),
        imported: Imported::default(),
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
    if root.has_error() {
        lower.unit.mentions.extend(super::mentions::names(source));
        // A mark outside of a comment and of a literal is a syntax error, and a name may have lost letters there.
        if source.contains(super::LOST) {
            lower.unit.mentions.push(super::ANY.into());
        }
    }
    super::generated::complete(&mut lower.unit);
    lower.unit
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
            return self.text(node).to_string();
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
        let is_lombok = |it: &str| it == "lombok" || it.starts_with("lombok.");
        let (path, seen) = (&*import.path, &mut self.imported);
        match path.rsplit_once('.') {
            _ if import.on_demand => seen.all_of_lombok |= is_lombok(path),
            Some((package, name)) if is_lombok(package) => {
                seen.of_lombok.insert(name.to_owned());
            }
            _ => {}
        }
        seen.immutable |= path.ends_with(".Immutable") && !path.contains(".Value.");
        self.unit.imports.push(import);
    }
}

//! The entry of the reader, and what each part of it shares.
use super::{Expr, ExprId, Name, Stmt, StmtId, TypeDecl, TypeId, Unit};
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
    /// The first member type of each name in a type.
    pub(super) members: HashMap<(TypeId, Name), TypeId>,
    /// The methods that a processor gave to a type, by their names and the number of their parameters.
    pub(super) generated: HashSet<(TypeId, Name, usize)>,
    /// The methods of a builder that the source gives it, by name, without those that are marked.
    pub(super) unmarked: HashMap<TypeId, HashMap<Name, Vec<usize>>>,
    /// What the annotations ask of the imports, which a file may have as many of.
    pub(super) imported: Imported,
    /// The root of the tree.
    pub(super) root: Node<'a>,
    /// What the file declares, once the condition of a loop asks for it.
    pub(super) scopes: Option<super::scopes::Scopes>,
    /// The builder that Lombok writes for each class, when nothing names it.
    pub(super) builders: HashMap<TypeId, TypeId>,
    /// How many names and types stand in members that no text writes.
    copied: usize,
    /// How many bytes of arguments the members that Lombok writes ask.
    pub(super) asked: usize,
}

/// How many names and types a file may have in members that it does not write: a compact constructor has every component of
/// its record, and a builder every type parameter of its class, so a short text can ask for the square of its length. A
/// type that asks for more has members that are not all known.
/// source: a policy value: twice what a class of 40,000 fields asks under `@Data` and `@Builder`.
const MOST_COPIED: usize = 1 << 20;

#[derive(Default)]
pub(super) struct Imported {
    /// The names that an import takes from Lombok.
    pub(super) of_lombok: HashSet<String>,
    pub(super) all_of_lombok: bool,
    /// An import names something of Lombok, or the text does so in full.
    pub(super) any_of_lombok: bool,
    pub(super) in_full: bool,
    /// An `Immutable` that is not the one of the library Immutables.
    pub(super) immutable: bool,
}

/// Reads one file. precondition: `root` is the root of the Java tree of `source`, within the depth limit of the parser,
/// and `ids` come from the walk of this same tree.
pub(crate) fn lower<'a>(source: &'a str, root: Node<'a>, ids: &'a GraphIds) -> Unit {
    let mut lower = Lower {
        source,
        ids,
        unit: Unit::default(),
        place: Place::default(),
        bodies: HashMap::new(),
        written: HashMap::new(),
        members: HashMap::new(),
        generated: HashSet::new(),
        unmarked: HashMap::new(),
        imported: Imported {
            in_full: source.contains("@lombok."),
            ..Imported::default()
        },
        root,
        scopes: None,
        builders: HashMap::new(),
        copied: 0,
        asked: 0,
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
        let text = super::mentions::unescaped(source);
        lower.unit.mentions.extend(super::mentions::names(&text));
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

    /// Whether the type may have `count` more names and types that no text writes; the members of one that may not are not
    /// all known. They are not counted past the limit: the count itself reads each of them.
    pub(super) fn may_copy(&mut self, id: TypeId, count: impl Fn(&TypeDecl) -> usize) -> bool {
        if self.copied <= MOST_COPIED {
            let count = count(&self.unit.types[id as usize]);
            self.copied = self.copied.saturating_add(count);
        }
        let may = self.copied <= MOST_COPIED;
        if !may {
            self.mark_broken(id);
        }
        may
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
        seen.any_of_lombok |= is_lombok(path);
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

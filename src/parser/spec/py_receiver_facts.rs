//! The pass that reads the facts of a file, once for each tree: the bindings,
//! the classes, the calls and the attribute writes that the parent's rule asks.

use std::collections::HashMap;

use tree_sitter::Node;

use super::imported::{self, record_direct_imports};
use super::owner::ClassPosition;
use super::read::{is_read, names_no_variable};
use super::{field_chain, span, text, ClassFacts, FileFacts, Occurrence, Span};

pub(super) const FUNCTION_KINDS: &[&str] = &["function_definition", "lambda"];

/// One node of the pass, with what its parent says about it.
pub(super) struct Frame<'t> {
    node: Node<'t>,
    pub(super) parent_kind: &'t str,
    /// The field of the parent this node fills, if any.
    pub(super) field: Option<&'t str>,
    /// The node sits under a `del` statement.
    deleted: bool,
    /// (innermost, outermost) function span enclosing the node.
    scope: Option<(Span, Span)>,
    /// Position in the namespace of a module-level class, if any.
    class_body: Option<ClassPosition>,
}

impl Frame<'_> {
    /// A nested def/class binds its name in the enclosing namespace, not
    /// its parameters or locals. Defaults and bases evaluate there, too.
    fn child_in_class(&self, field: Option<&str>) -> Option<ClassPosition> {
        match (self.node.kind(), field) {
            ("class_definition", Some("body")) => {
                (self.parent_kind == "module").then_some(ClassPosition::Direct)
            }
            ("function_definition" | "class_definition", Some("name")) | ("block", _) => {
                self.class_body
            }
            ("function_definition" | "lambda", Some("parameters"))
            | ("function_definition", Some("return_type"))
            | ("class_definition", Some("superclasses")) => {
                self.class_body.map(|_| ClassPosition::Expression)
            }
            ("function_definition" | "class_definition" | "lambda", _) => None,
            _ => self.class_body.map(ClassPosition::nested),
        }
    }
}

/// The facts of the tree under `root`, in one depth-first pass.
pub(super) fn build_facts(source: &str, root: Node) -> FileFacts {
    let mut facts = FileFacts::default();
    // Target identifier node id → `T`, for each statement `x = T(..)`; filled
    // when the statement is visited, read when its target is (a child, later).
    let mut constructed: HashMap<usize, String> = HashMap::new();
    let mut stack = vec![Frame {
        node: root,
        parent_kind: "",
        field: None,
        deleted: false,
        scope: None,
        class_body: None,
    }];
    while let Some(f) = stack.pop() {
        record(source, &f, &mut facts, &mut constructed);
        let n = f.node;
        let scope = if FUNCTION_KINDS.contains(&n.kind()) {
            let s = span(n);
            Some((s, f.scope.map_or(s, |(_, outer)| outer)))
        } else {
            f.scope
        };
        let deleted = f.deleted || n.kind() == "delete_statement";
        let mut cursor = n.walk();
        if !cursor.goto_first_child() {
            continue;
        }
        loop {
            let field = cursor.field_name();
            stack.push(Frame {
                node: cursor.node(),
                parent_kind: n.kind(),
                field,
                class_body: f.child_in_class(field),
                deleted,
                scope,
            });
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    for occurrences in facts.names.values_mut() {
        occurrences.sort_by_key(|o| o.start);
    }
    facts
}

fn record(
    source: &str,
    f: &Frame,
    facts: &mut FileFacts,
    constructed: &mut HashMap<usize, String>,
) {
    let n = f.node;
    if !facts.import_context_written {
        facts.import_context_written = imported::writes_import_context(source, n);
    }
    let read = is_read(f.parent_kind, f.field) && !f.deleted;
    match n.kind() {
        "identifier" if !read && !names_no_variable(f) => {
            let name = text(source, n).to_string();
            facts.names.entry(name).or_default().push(Occurrence {
                start: n.start_byte(),
                constructor: constructed.remove(&n.id()),
                member: f
                    .class_body
                    .and_then(|position| position.member(f.parent_kind, f.field)),
            });
        }
        "attribute" => {
            if let Some(attribute) = n.child_by_field_name("attribute") {
                let name = text(source, attribute);
                facts.instance_dict_visible |= name == "__dict__";
                if !read {
                    facts.attribute_writes.insert(name.to_owned());
                    facts
                        .unique_field_write
                        .entry(name.to_owned())
                        .and_modify(|first| *first = None)
                        .or_insert(Some(n.start_byte()));
                }
            }
        }
        "assignment" if f.parent_kind == "expression_statement" => {
            if let Some((target, ty)) = constructed_target(source, n) {
                constructed.insert(target, ty);
            }
        }
        "call" => {
            if !facts.instance_dict_visible {
                facts.instance_dict_visible = field_chain::exposes_instance_dict(source, n);
            }
            if let Some(scope) = f.scope {
                facts.calls.insert(n.id(), scope);
            }
        }
        "class_definition" => record_class(source, n, f, &mut facts.classes),
        "import_from_statement" if f.parent_kind == "module" => {
            record_direct_imports(source, n, &mut facts.direct_imports);
        }
        "wildcard_import" => facts.star_import = true,
        _ => {}
    }
}

/// (target identifier node id, `T`) when `assignment` is `x = T(..)` with `x`
/// and `T` plain identifiers.
fn constructed_target(source: &str, assignment: Node) -> Option<(usize, String)> {
    let target = assignment.child_by_field_name("left")?;
    let value = assignment.child_by_field_name("right")?;
    if target.kind() != "identifier" || value.kind() != "call" {
        return None;
    }
    let constructor = value.child_by_field_name("function")?;
    if constructor.kind() != "identifier" {
        return None;
    }
    Some((target.id(), text(source, constructor).to_string()))
}

/// Records the class statement `n` under its name.
fn record_class(source: &str, n: Node, f: &Frame, classes: &mut HashMap<String, Vec<ClassFacts>>) {
    let Some(name) = n.child_by_field_name("name") else {
        return;
    };
    let bases = match n.child_by_field_name("superclasses") {
        None => Some(Vec::new()),
        Some(list) => {
            let mut cursor = list.walk();
            list.named_children(&mut cursor)
                .map(|base| (base.kind() == "identifier").then(|| text(source, base).to_string()))
                .collect()
        }
    };
    classes
        .entry(text(source, name).to_string())
        .or_default()
        .push(ClassFacts {
            span: span(n),
            decorated: f.parent_kind == "decorated_definition",
            module_level: is_module_statement(n),
            bases,
            field: field_chain::field_init(source, n),
        });
}

/// True when `n` (or the `decorated_definition` wrapping it) is a direct
/// statement of the module.
fn is_module_statement(n: Node) -> bool {
    let mut statement = n;
    if let Some(p) = n.parent().filter(|p| p.kind() == "decorated_definition") {
        statement = p;
    }
    statement.parent().is_some_and(|p| p.kind() == "module")
}

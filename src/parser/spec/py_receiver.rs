// parser::spec::py_receiver — the type of a Python local receiver that the
// enclosing function states by construction (issue #444).
//
// `w = Worker()` then `w.run(3)`: the callee reaches the resolver as `w.run`,
// bound by name only, so with two classes owning `run` the call stayed
// unresolved. This is the Python twin of `ts_receiver`: it attaches
// `receiver_hint = T` with `receiver_hint_via = constructed`, limited to what
// the file proves on its own.
//
// - The receiver is a plain identifier `x` and the call sits in a function
//   (`def` or `lambda`); module-level code gets no hint, a global can be
//   rebound from anywhere.
// - In the call's nearest enclosing function, the only occurrence of `x` that
//   is not a plain read is one statement `x = T(..)` with `T` a plain
//   identifier. A name assigned anywhere in a Python function is local to the
//   whole function (reference: "Naming and binding", section 4.2.2), so a
//   call that runs at all runs after that one binding, wherever it is written.
//   Any other occurrence declines: a second assignment, an augmented one, a
//   parameter, a `for`/`with`/`except`/`import` target, a comprehension
//   variable, `:=`, `del`, `global`/`nonlocal`, a nested `def` or `class` of
//   that name, a `match` capture.
// - `T` is the class of this file and nothing else: the file binds `T` once,
//   by a `class T` statement, no function enclosing the call binds it, and the
//   file has no `from m import *`.
// - `T(..)` builds an instance of `T` and `x.m` is the `m` of one class `O`
//   of the file: neither `T` nor a class on its base chain is decorated, takes
//   a class keyword (`metaclass=`), or binds `__new__` or `__getattribute__`;
//   every base is a class this file declares once (a base it cannot see
//   declines); no statement of the file writes an attribute named `m` or
//   `__class__` (`self.run = fn`, `Worker.run = fn`); and either `T`'s body
//   binds `m` exactly once (`O = T`), or `T`'s body does not bind `m` and
//   exactly one class `O` among `T`'s bases and their bases binds it, exactly
//   once. Attribute lookup on an instance walks `T`'s method resolution order,
//   which holds `T` and every class on its base chain and nothing else but
//   `object` (reference: Python data model, section 3.2, "Custom classes",
//   and the C3 MRO of Python 2.3); when one class of that set binds `m`, the
//   lookup finds that class's `m` whatever the order. Two ancestors binding
//   `m` decline: the order would decide, and it is not computed here. An
//   inherited `m` also declines when a class of the chain declares
//   `__slots__` (a slot named `m` would shadow it). A private `m` (`__m`,
//   mangled by the class the call is written in) declines in every case.
//   Every class of the chain is a statement of the module, and each base is
//   written before the class that names it: a class statement evaluates its
//   bases when it runs, so a later or nested class of that name is not the
//   base (a builtin `ValueError` or `object` would be).
//   Only a bare def directly in the class body proves an owner. A
//   conditional def may not run, and a decorator may replace the method.
//   Parameters, method locals and members of nested classes do not bind
//   names on the enclosing class (Python reference, 4.2.2). Other bindings
//   of the same name in the class namespace make the lookup uncertain.
//   The hint names `O`, the class whose own `m` the call reaches.
//
// "Not a plain read" is decided by an allowlist of read positions
// (`py_receiver_read.rs`): an occurrence in a position the list does not name
// counts as a binding. A grammar construct this module has never heard of therefore
// declines instead of being read through. Reflection (`setattr`, `globals()`,
// `exec`) is not seen, as in `ts_receiver`.
//
// Cost: ONE depth-first pass over the tree (`py_receiver_facts.rs`), on the
// first query, cached in the walk context; a query is hash lookups and binary
// searches.
//
// A wrong hint would bind a call to a method it does not reach (a wrong single
// edge is worse than none), which is why every doubtful case declines.
//
// source: tree-sitter-python 0.25.0 node-types.json — `call.function`,
// `attribute.object`/`attribute`, `assignment.left`/`right`,
// `class_definition.name`/`superclasses`, `decorated_definition.definition`,
// `function_definition`, `lambda`, `delete_statement`, `wildcard_import`, and
// the kinds and field names listed in `py_receiver_read.rs`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::graph_store::{RECEIVER_HINT_VIA_CONSTRUCTED, RECEIVER_HINT_VIA_PY_DIRECT_IMPORT};

#[path = "py_receiver_facts.rs"]
mod facts;
#[path = "py_receiver_field.rs"]
mod field_chain;
#[path = "py_receiver_import.rs"]
mod imported;
#[path = "py_receiver_owner.rs"]
mod owner;
#[path = "py_receiver_read.rs"]
mod read;

use facts::build_facts;
use imported::DirectImport;

type Span = (usize, usize);

/// Per-tree cache of the facts the hint reads, built in one pass on the first
/// query. Valid for ONE tree only: node ids are unique within a tree.
#[derive(Default)]
pub(crate) struct PyReceiverScopes {
    facts: Option<FileFacts>,
}

#[derive(Default)]
struct FileFacts {
    /// Every occurrence of a name that is not a plain read, sorted by start.
    names: HashMap<String, Vec<Occurrence>>,
    /// First source-visible write, or None after a second write.
    unique_field_write: HashMap<String, Option<usize>>,
    /// A source-visible access can expose an instance dictionary for mutation.
    instance_dict_visible: bool,
    /// Call node id → (innermost, outermost) enclosing function span. Calls
    /// outside every function are absent.
    calls: HashMap<usize, (Span, Span)>,
    /// The classes the file declares, by name.
    classes: HashMap<String, Vec<ClassFacts>>,
    /// Attribute names some statement writes or deletes (`a.m = ..`).
    attribute_writes: HashSet<String>,
    /// A target visibly changes the context used by a relative import.
    import_context_written: bool,
    /// The file has a `from m import *`: any name may be bound by it.
    star_import: bool,
    /// Direct module-level bindings of the form `from provider import Worker`.
    direct_imports: HashMap<String, DirectImport>,
    /// `method_owner` answers by `(T, m)`: they depend on the file alone, so
    /// many calls of one method on one class walk the chain once.
    owners: RefCell<HashMap<(String, String), Option<String>>>,
}

struct Occurrence {
    start: usize,
    /// `T` when the occurrence is the target of a statement `x = T(..)`.
    constructor: Option<String>,
    /// A binding in the namespace of a module-level class, if any.
    member: Option<Member>,
}

#[derive(Clone, Copy)]
enum Member {
    Method,
    Other,
}

struct ClassFacts {
    span: Span,
    decorated: bool,
    /// The class statement is a statement of the module (decorated or not),
    /// so its name is a module global once it has run.
    module_level: bool,
    /// The base names; `None` when a base is not a plain identifier or the
    /// class statement takes a keyword (`metaclass=..`).
    bases: Option<Vec<String>>,
    field: Option<field_chain::FieldInit>,
}

impl PyReceiverScopes {
    /// The `receiver_hint` and `receiver_hint_via` properties of the call
    /// `call_node`, or none. See the module header for the rule.
    ///
    /// postcondition: empty unless the receiver's type is a `T(..)` the
    /// enclosing function proves; otherwise exactly
    /// `[("receiver_hint", T), ("receiver_hint_via", "constructed")]`.
    pub(crate) fn constructed_receiver_properties(
        &mut self,
        source: &str,
        call_node: Node,
    ) -> Vec<(String, String)> {
        match self.constructed_receiver_type(source, call_node) {
            Some((ty, provenance)) => vec![
                ("receiver_hint".to_string(), ty),
                ("receiver_hint_via".to_string(), provenance.to_string()),
            ],
            None => Vec::new(),
        }
    }

    fn constructed_receiver_type(
        &mut self,
        source: &str,
        call_node: Node,
    ) -> Option<(String, &'static str)> {
        let function = call_node.child_by_field_name("function")?;
        if function.kind() != "attribute" {
            return None;
        }
        let object = function.child_by_field_name("object")?;
        if object.kind() != "identifier" {
            return None;
        }
        let method = text(source, function.child_by_field_name("attribute")?);
        let name = text(source, object);
        let facts = self.facts(source, call_node);
        let &(inner, outer) = facts.calls.get(&call_node.id())?;
        let [only] = within(facts.names.get(name)?, inner) else {
            return None;
        };
        let ty = only.constructor.as_deref()?;
        if facts.is_the_file_class(ty, outer) {
            if facts.star_import {
                return None;
            }
            return facts
                .cached_method_owner(ty, method)
                .map(|owner| (owner, RECEIVER_HINT_VIA_CONSTRUCTED));
        }
        let origin = facts.direct_import_origin(ty, method)?;
        Some((origin, RECEIVER_HINT_VIA_PY_DIRECT_IMPORT))
    }

    fn facts(&mut self, source: &str, call_node: Node) -> &FileFacts {
        if self.facts.is_none() {
            // Once per tree: the climb to the root is paid on the first query.
            let mut root = call_node;
            while let Some(p) = root.parent() {
                root = p;
            }
            self.facts = Some(build_facts(source, root));
        }
        self.facts.get_or_insert_with(FileFacts::default)
    }
}

impl FileFacts {
    fn occurrences(&self, name: &str) -> &[Occurrence] {
        self.names.get(name).map_or(&[][..], Vec::as_slice)
    }

    /// The file's one declaration of a class `name`, when the file binds
    /// `name` once and that binding is the class statement.
    fn sole_class(&self, name: &str) -> Option<&ClassFacts> {
        match (self.occurrences(name), self.classes.get(name)?.as_slice()) {
            ([_], [class]) => Some(class),
            _ => None,
        }
    }

    /// True when `ty` at the call names the class this file declares: the
    /// file binds it once, by its class statement, and the outermost function
    /// enclosing the call (every enclosing one lies inside it) does not.
    fn is_the_file_class(&self, ty: &str, outer: Span) -> bool {
        self.sole_class(ty).is_some() && within(self.occurrences(ty), outer).is_empty()
    }
}

/// The occurrences that start inside `span` (`occurrences` sorted by start).
fn within(occurrences: &[Occurrence], (start, end): Span) -> &[Occurrence] {
    let lo = occurrences.partition_point(|o| o.start < start);
    let hi = occurrences.partition_point(|o| o.start < end);
    &occurrences[lo..hi]
}

fn span(n: Node) -> Span {
    (n.start_byte(), n.end_byte())
}

fn text<'s>(source: &'s str, n: Node) -> &'s str {
    source.get(n.start_byte()..n.end_byte()).unwrap_or("")
}

#[cfg(test)]
#[path = "py_receiver_tests.rs"]
mod tests;

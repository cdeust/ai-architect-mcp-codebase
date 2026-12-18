// parser::spec::ts_receiver — the type of a TypeScript/JavaScript local receiver
// that the enclosing function states by construction (issue #444, first slice).
//
// `const w = new Worker(); w.run()`: the callee reaches the resolver as `w.run`,
// and before this module no TypeScript call site carried the receiver's type, so
// `w.run` was bound by name only — or not at all when two classes own `run`. The
// Rust walkers (`rust_receiver`) and the C++ walkers (`cpp_receiver`) already
// attach a `receiver_hint`; this is the same contract for the TS family, limited
// to what the source proves on its own:
//
// - the receiver is a plain identifier `x` (not `this`, not a chain);
// - in the call's nearest enclosing function, `x` is declared exactly once, by a
//   `const`/`let`/`var` declarator whose value is optionally parenthesized
//   `new T(..)` with `T` a plain
//   identifier, written before the call, in a block that contains the call;
// - nothing else in that function binds or writes `x`: no second declarator, no
//   assignment (also through `(x)`, `x!`, `x as T`, `x satisfies T`, `<T>x`), no
//   `++`/`--`, no parameter (bare arrow parameters included), no destructuring
//   pattern, no `catch` or `for .. in/of` binding, no function declaration or
//   named function expression, no class declaration or named class expression
//   of that name;
// - no assignment, update or deletion can overwrite the called member where
//   the function can see it. An unknown subscript is a write to any member;
// - `T` itself is not rebound on the way to the program: no function scope that
//   encloses the call binds or writes `T` (`function f(Worker: typeof Other)`,
//   `const g = function Worker() {..}`), and the program holds at most one
//   binding of `T` (its class declaration);
// - `new T(..)` is an instance of `T` whose `m` is an instance method: when the
//   file declares `T`, `T` has no `static` member `m` (the instance call would
//   reach an inherited `m`, not `static m`), and no constructor on its `extends`
//   chain returns a value (`constructor() { return new Other(); }` replaces the
//   instance). A base the file does not declare (imported, or not a plain
//   identifier) cannot be checked, so it declines. For a chain of plain local
//   class declarations, the nearest base with one ordinary instance method
//   supplies the owner hint if the constructed class does not declare it.
//
// Cost: ONE depth-first pass over the tree, on the first query (`FileFacts`,
// cached in the walk context). Each frame carries its parent, its two next
// ancestors and its enclosing function spans down the stack, so no node climbs
// with `Node::parent()` (which tree-sitter answers by descending from the root,
// review of PR #479), and no scope is rescanned for a nested one. A query is two
// hash lookups and binary searches over the occurrences of the relevant names.
//
// Anything else yields no hint, so the resolver keeps its by-name path. A hint
// that is wrong would bind a call to a method it does not reach (a wrong single
// edge is worse than none), which is why a shadowed or reassigned name declines
// even when a finer scope analysis could type it.
//
// source: tree-sitter-typescript 0.23.2 node-types.json — `call_expression.function`,
// `member_expression.object`/`property`, `variable_declarator.name`/`value`,
// `new_expression.constructor`, `assignment_expression.left`,
// `augmented_assignment_expression.left`, `update_expression.argument`,
// `arrow_function.parameter`, `function_expression.name` (an `identifier`),
// `class_declaration.name` and `class.name` (a `type_identifier`), `class.body`,
// `class_heritage` > `extends_clause.value`, `type_assertion` (children
// `type_arguments` then the operand), `method_definition.name`/`body`,
// `public_field_definition.name`.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::graph_store::RECEIVER_HINT_VIA_CONSTRUCTED;

mod field_chain;
mod member_write;
use member_write::{identifier_key, MemberWrites};

/// Node kinds that open a new function scope in the TS/TSX grammars.
const FUNCTION_KINDS: &[&str] = &[
    "function_declaration",
    "function_expression",
    "generator_function_declaration",
    "generator_function",
    "arrow_function",
    "method_definition",
];

/// Parent kinds under which an identifier is a binding or a write that is not
/// the single `variable_declarator` this module accepts.
const BINDING_PARENT_KINDS: &[&str] = &[
    "required_parameter",
    "optional_parameter",
    "rest_pattern",
    "object_pattern",
    "array_pattern",
    "pair_pattern",
    "assignment_pattern",
    "object_assignment_pattern",
    "catch_clause",
    "for_in_statement",
    "update_expression",
    "function_declaration",
    "generator_function_declaration",
    "namespace_import",
    "import_clause",
];

/// Expression wrappers that leave their operand an assignment target:
/// `(w) = ..`, `w! = ..`, `(w as any) = ..`, `(w satisfies T) = ..`,
/// `(<any>w) = ..`. An occurrence under them is classified as its outermost
/// wrapper would be.
const TARGET_WRAPPER_KINDS: &[&str] = &[
    "parenthesized_expression",
    "non_null_expression",
    "as_expression",
    "satisfies_expression",
    "type_assertion",
];

/// Class declarations and class expressions, whose `name` is a
/// `type_identifier` in both grammars.
const CLASS_KINDS: &[&str] = &["class_declaration", "abstract_class_declaration", "class"];

/// A byte span `[start, end)`.
type Span = (usize, usize);

/// Per-tree cache of the facts the hint reads, built in one pass on the first
/// query. Valid for ONE tree only: node ids are unique within a tree, not
/// across trees.
#[derive(Default)]
pub(crate) struct ReceiverScopes {
    facts: Option<FileFacts>,
    /// Number of passes over a tree (one per `ReceiverScopes`).
    #[cfg(test)]
    builds: usize,
    /// Nodes visited by those passes.
    #[cfg(test)]
    visits: usize,
}

#[derive(Default)]
struct FileFacts {
    written_field_keys: HashSet<String>,
    unknown_field_write: bool,
    /// Every binding or write of a name in the file, sorted by start byte.
    names: HashMap<String, Vec<Occurrence>>,
    unknown_binding: bool,
    /// Call node id → (innermost, outermost) enclosing function span. Calls
    /// outside every function are absent.
    calls: HashMap<usize, (Span, Span)>,
    /// What the file says of each class it declares by that name.
    classes: HashMap<String, Vec<ClassFacts>>,
    member_writes: MemberWrites,
    /// Explicit operations on prototypes invalidate the additional inheritance proof.
    prototype_observed: bool,
    imports: HashMap<String, (usize, String)>,
    exported_classes: HashSet<String>,
}

/// One binding or write of a name.
struct Occurrence {
    start: usize,
    /// Set when the occurrence is the `name` of a `variable_declarator`.
    declared: Option<Declared>,
}

/// What `declaration_reaches` and the constructor check need of a declarator.
struct Declared {
    end_byte: usize,
    /// Byte span of the block that holds the declaration; `None` at the root.
    block: Option<Span>,
    /// `T` when the value is `new T(..)` with `T` a plain identifier.
    constructor: Option<String>,
}

#[derive(Default)]
struct ClassFacts {
    /// Exact spelling in the graph's qualified name, not the lexical identity key.
    graph_name: String,
    /// Names of the class's `static` methods and fields.
    statics: HashSet<String>,
    /// Ordinary instance methods and whether their name is declared exactly once.
    methods: HashMap<String, bool>,
    /// A declaration with no class/member feature that can replace an inherited member.
    plain_for_inheritance: bool,
    /// A constructor of the class returns a value (it may replace `this`).
    ctor_returns_value: bool,
    base: Base,
    field: Option<field_chain::FieldInit>,
}

#[derive(Default)]
enum Base {
    #[default]
    None,
    /// `extends B` with `B` a plain identifier.
    Named(String),
    /// `extends <expression>`: a mixin call, a member access, ...
    Unknown,
}

impl ReceiverScopes {
    /// The `receiver_hint` and `receiver_hint_via` properties of the call
    /// `call_node`, or none. See the module header for the rule.
    ///
    /// postcondition: empty unless the receiver's type is a `new T(..)` the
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

    /// The class name `T` of `x` in `x.m(..)` when the enclosing function binds
    /// `x` once to `new T(..)`, no scope on the way to the program rebinds `T`,
    /// and `m` is not a static member of `T`; `None` otherwise.
    fn constructed_receiver_type(
        &mut self,
        source: &str,
        call_node: Node,
    ) -> Option<(String, &'static str)> {
        let function = call_node.child_by_field_name("function")?;
        if function.kind() != "member_expression" {
            return None;
        }
        let object = function.child_by_field_name("object")?;
        if object.kind() != "identifier" {
            return None;
        }
        let method = text(source, function.child_by_field_name("property")?);
        let name = identifier_key(text(source, object))?;
        let facts = self.facts(source, call_node);
        let &(inner, outer) = facts.calls.get(&call_node.id())?;
        let [only] = within(facts.names.get(name.as_ref())?, inner) else {
            return None;
        };
        let declared = only.declared.as_ref()?;
        if !declaration_reaches(declared, call_node) {
            return None;
        }
        let ty = declared.constructor.as_deref()?;
        if facts.rebound(ty, outer)
            || facts
                .member_writes
                .may_replace(name.as_ref(), method, inner)
            || !facts.instance_method_of(ty, method)
        {
            return None;
        }
        if let Some((offset, evidence)) = facts.imports.get(ty) {
            let [binding] = facts.names.get(ty)?.as_slice() else {
                return None;
            };
            if binding.start == *offset && !facts.prototype_observed && plain_word(method) {
                return Some((
                    evidence.clone(),
                    crate::graph_store::RECEIVER_HINT_VIA_TS_DIRECT_IMPORT,
                ));
            }
            return None;
        }
        Some((
            facts
                .inherited_owner(ty, method)
                .unwrap_or_else(|| facts.graph_class_name(ty))
                .to_string(),
            RECEIVER_HINT_VIA_CONSTRUCTED,
        ))
    }

    /// The imported target must be an ordinary method actually exported by a
    /// plain module-level class, not an accessor, inherited method or field.
    pub(crate) fn proves_imported_target(
        &mut self,
        source: &str,
        node: Node,
        class: &str,
        method: &str,
    ) -> bool {
        let facts = self.facts(source, node);
        !facts.prototype_observed
            && !facts.unknown_binding
            && facts.exported_classes.contains(class)
            && facts
                .names
                .get(class)
                .is_some_and(|bindings| bindings.len() == 1)
            && facts
                .classes
                .get(class)
                .is_some_and(|classes| match classes.as_slice() {
                    [own] => {
                        own.plain_for_inheritance
                            && matches!(own.base, Base::None)
                            && own.methods.get(method) == Some(&true)
                            && !own.statics.contains(method)
                    }
                    _ => false,
                })
    }

    /// Any visible write to `this.<field>` inside the consumer class makes
    /// its readonly injection non-definitive, even in a legal constructor.
    /// A dynamic subscript is conservative evidence for all fields.
    pub(crate) fn this_member_may_be_written(
        &mut self,
        source: &str,
        class: Node<'_>,
        field: &str,
    ) -> bool {
        self.facts(source, class)
            .member_writes
            .class_may_replace(class.id(), field)
    }

    fn facts(&mut self, source: &str, call_node: Node) -> &FileFacts {
        if self.facts.is_none() {
            // Once per tree: the climb to the root is paid on the first query
            // only.
            let mut root = call_node;
            while let Some(p) = root.parent() {
                root = p;
            }
            let (facts, visits) = build_facts(source, root);
            #[cfg(test)]
            {
                self.builds += 1;
                self.visits += visits;
            }
            #[cfg(not(test))]
            let _ = visits;
            self.facts = Some(facts);
        }
        self.facts.get_or_insert_with(FileFacts::default)
    }
}

impl FileFacts {
    /// True when the constructor's name `ty` may not denote the file's class
    /// `ty` at the call: the outermost function enclosing the call binds or
    /// writes it (every enclosing function lies inside that one), or the
    /// program holds more than its one declaration (`Worker = Other`).
    fn rebound(&self, ty: &str, outer: Span) -> bool {
        let occurrences = self.names.get(ty).map_or(&[][..], Vec::as_slice);
        self.unknown_binding || occurrences.len() > 1 || !within(occurrences, outer).is_empty()
    }

    fn graph_class_name<'a>(&'a self, identity: &'a str) -> &'a str {
        match self.classes.get(identity).map(Vec::as_slice) {
            Some([class]) => &class.graph_name,
            _ => identity,
        }
    }

    /// Owner for the narrow local inheritance case. Existing own-method resolution
    /// stays untouched; only switch to a base that declares one ordinary method.
    /// Call after `instance_method_of` has rejected cycles and unproven bases.
    fn inherited_owner<'a>(&'a self, ty: &str, method: &str) -> Option<&'a str> {
        if self.prototype_observed {
            return None;
        }
        let [child] = self.classes.get(ty)?.as_slice() else {
            return None;
        };
        if !child.plain_for_inheritance || child.methods.contains_key(method) {
            return None;
        }
        let Base::Named(first) = &child.base else {
            return None;
        };
        let mut name = first;
        let mut owner = None;
        loop {
            let [class] = self.classes.get(name)?.as_slice() else {
                return None;
            };
            // Even above the nearest declaring prototype, instance initialization
            // can shadow its method. Prove the whole ancestry before using it.
            if !class.plain_for_inheritance || class.statics.contains(method) {
                return None;
            }
            if owner.is_none() {
                if let Some(unique) = class.methods.get(method) {
                    if !unique {
                        return None;
                    }
                    owner = Some(class.graph_name.as_str());
                }
            }
            match &class.base {
                Base::Named(parent) => name = parent,
                Base::None => return owner,
                Base::Unknown => return None,
            }
        }
    }

    /// True unless the file's class `ty` makes `new ty(..).m` something other
    /// than an instance method of `ty`'s own chain: `m` is static on `ty`, a
    /// constructor on the chain returns a value, or the chain leaves the file.
    /// A `ty` the file does not declare is true: the resolver's gate binds in
    /// the caller's file only, so it finds no class to bind to.
    fn instance_method_of(&self, ty: &str, m: &str) -> bool {
        let Some(own) = self.classes.get(ty) else {
            return true;
        };
        if own.iter().any(|c| c.statics.contains(m)) {
            return false;
        }
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending = vec![ty];
        while let Some(name) = pending.pop() {
            // A cycle, or a base the file does not declare once.
            if !seen.insert(name) || (name != ty && self.names.get(name).map_or(0, Vec::len) != 1) {
                return false;
            }
            let Some(chain) = self.classes.get(name) else {
                return false;
            };
            for class in chain {
                if class.ctor_returns_value {
                    return false;
                }
                match &class.base {
                    Base::None => {}
                    Base::Named(base) => pending.push(base),
                    Base::Unknown => return false,
                }
            }
        }
        true
    }
}

/// The occurrences that start inside `span` (`occurrences` sorted by start).
fn within(occurrences: &[Occurrence], (start, end): Span) -> &[Occurrence] {
    let lo = occurrences.partition_point(|o| o.start < start);
    let hi = occurrences.partition_point(|o| o.start < end);
    &occurrences[lo..hi]
}

/// One node of the pass, with what its ancestors say about it.
#[derive(Clone, Copy)]
struct Frame<'t> {
    node: Node<'t>,
    parent: Option<Node<'t>>,
    grandparent: Option<Node<'t>>,
    great_grandparent: Option<Node<'t>>,
    /// `(p, t)`: `t` is `node` or the outermost `TARGET_WRAPPER_KINDS` node of
    /// which `node` is the operand, and `p` is `t`'s parent.
    target: Option<(Node<'t>, Node<'t>)>,
    /// (innermost, outermost) function span enclosing `node`.
    scope: Option<(Span, Span)>,
    /// Class whose lexical instance `this` reaches this node, if proven.
    this_owner: Option<usize>,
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
fn build_facts(source: &str, root: Node) -> (FileFacts, usize) {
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

/// Record lexical identity, not source spelling. A recovered binding we
/// cannot decode leaves no trustworthy constructor proof in this file.
fn record_binding(source: &str, frame: &Frame<'_>, facts: &mut FileFacts) {
    let node = frame.node;
    if !is_name_node(node) {
        return;
    }
    let role = binding_role(frame);
    if matches!(role, Role::Read) {
        return;
    }
    let Some(name) = identifier_key(text(source, node)) else {
        facts.unknown_binding = true;
        return;
    };
    let declared = matches!(role, Role::Declarator).then(|| Declared {
        end_byte: frame.parent.map_or(node.end_byte(), |d| d.end_byte()),
        block: frame.great_grandparent.map(span),
        constructor: frame.parent.and_then(|d| constructor_of(source, d)),
    });
    facts
        .names
        .entry(name.into_owned())
        .or_default()
        .push(Occurrence {
            start: node.start_byte(),
            declared,
        });
}

/// The operand of a `TARGET_WRAPPER_KINDS` node: the last non-extra named child of
/// `type_assertion` (its first is the `type_arguments`), the first otherwise.
fn operand(wrapper: Node) -> Option<Node> {
    let mut cursor = wrapper.walk();
    // Comments are named extras, never the wrapped expression.
    let mut children = wrapper
        .named_children(&mut cursor)
        .filter(|child| !child.is_extra());
    if wrapper.kind() == "type_assertion" {
        children.last()
    } else {
        children.next()
    }
}

/// `T` when the declarator's value is `new T(..)` with `T` a plain identifier.
/// Parentheses change neither the constructor nor its result; do not unwrap
/// other expressions such as a conditional, a sequence or a type assertion.
fn constructor_of(source: &str, declarator: Node) -> Option<String> {
    let mut value = declarator.child_by_field_name("value")?;
    while value.kind() == "parenthesized_expression" {
        value = operand(value)?;
    }
    (value.kind() == "new_expression")
        .then(|| value.child_by_field_name("constructor"))
        .flatten()
        .filter(|c| c.kind() == "identifier")
        .and_then(|c| identifier_key(text(source, c)).map(|name| name.into_owned()))
}

fn plain_word(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$'))
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
}

/// Source: tree-sitter-typescript 0.23.2 node-types.json, import_statement,
/// source, import_clause, named_imports, and import_specifier.name/alias.
fn record_named_import(source: &str, node: Node, imports: &mut HashMap<String, (usize, String)>) {
    if node
        .children(&mut node.walk())
        .any(|n| matches!(n.kind(), "type" | "import_attribute"))
    {
        return;
    }
    let Some(path) = node.child_by_field_name("source") else {
        return;
    };
    let literal = text(source, path);
    let Some(stem) = literal
        .get(1..literal.len().saturating_sub(1))
        .and_then(|path| path.strip_prefix("./"))
    else {
        return;
    };
    if !plain_word(stem) {
        return;
    }
    let Some(clause) = node
        .named_children(&mut node.walk())
        .find(|n| n.kind() == "import_clause")
    else {
        return;
    };
    let Some(list) = clause
        .named_children(&mut clause.walk())
        .find(|n| n.kind() == "named_imports")
    else {
        return;
    };
    for item in list
        .named_children(&mut list.walk())
        .filter(|n| n.kind() == "import_specifier")
    {
        if item.children(&mut item.walk()).any(|n| n.kind() == "type") {
            continue;
        }
        let Some(name) = item
            .child_by_field_name("name")
            .filter(|n| n.kind() == "identifier")
        else {
            continue;
        };
        let local = item.child_by_field_name("alias").unwrap_or(name);
        let Some(imported) = identifier_key(text(source, name)) else {
            continue;
        };
        let Some(binding) = identifier_key(text(source, local)) else {
            continue;
        };
        if plain_word(&imported) && plain_word(&binding) {
            imports.insert(
                binding.into_owned(),
                (local.start_byte(), format!("{stem}::{imported}")),
            );
        }
    }
}

/// Explicit access can alias or replace a prototype; the same-file inheritance
/// proof conservatively declines the whole file in that case.
fn observes_prototype(source: &str, n: Node<'_>) -> bool {
    let property = match n.kind() {
        "member_expression" => n.child_by_field_name("property"),
        "subscript_expression" => {
            return n
                .child_by_field_name("index")
                .is_some_and(|key| computed_key_may_observe_prototype(source, key));
        }
        "call_expression" => {
            let Some(callee) = n.child_by_field_name("function") else {
                return false;
            };
            if callee.kind() != "member_expression"
                || callee
                    .child_by_field_name("object")
                    .is_none_or(|object| text(source, object) != "Reflect")
                || callee
                    .child_by_field_name("property")
                    .is_none_or(|property| text(source, property) != "get")
            {
                return false;
            }
            return n.child_by_field_name("arguments").is_some_and(|args| {
                let mut cursor = args.walk();
                let key = args
                    .named_children(&mut cursor)
                    .filter(|arg| !arg.is_extra())
                    .nth(1);
                key.is_some_and(|key| computed_key_may_observe_prototype(source, key))
            });
        }
        "pair_pattern" => n.child_by_field_name("key"),
        "shorthand_property_identifier_pattern" => Some(n),
        _ => None,
    };
    property.is_some_and(|key| {
        if key.kind() == "computed_property_name" {
            // A computed destructuring key can denote a prototype at runtime.
            return true;
        }
        possible_prototype_name(text(source, key))
    })
}

// A dynamic key can denote a prototype through an alias, so a plain
// inheritance proof must decline. Literal numeric and primitive keys cannot.
fn computed_key_may_observe_prototype(source: &str, key: Node<'_>) -> bool {
    match key.kind() {
        "string" => possible_prototype_name(text(source, key)),
        "number" | "true" | "false" | "null" => false,
        _ => true,
    }
}

fn possible_prototype_name(spelling: &str) -> bool {
    let spelling = spelling.trim_matches(['\'', '"']);
    matches!(
        spelling,
        "prototype" | "__proto__" | "setPrototypeOf" | "getPrototypeOf"
    ) || spelling.contains(r"\")
}

/// Records the class \`n\` declares under its name: a class declaration or a
/// named class expression, and a `const T = class {..}` declarator.
fn record_class(source: &str, frame: &Frame<'_>, classes: &mut HashMap<String, Vec<ClassFacts>>) {
    let n = frame.node;
    let (name, class) = if CLASS_KINDS.contains(&n.kind()) {
        (n.child_by_field_name("name"), n)
    } else if n.kind() == "variable_declarator" {
        match n.child_by_field_name("value") {
            Some(v) if v.kind() == "class" => (n.child_by_field_name("name"), v),
            _ => return,
        }
    } else {
        return;
    };
    let Some(name) = name else {
        return;
    };
    let at_module = frame.parent.is_some_and(|p| {
        p.kind() == "program"
            || (p.kind() == "export_statement"
                && frame.grandparent.is_some_and(|pp| pp.kind() == "program")
                && !p.children(&mut p.walk()).any(|t| t.kind() == "decorator"))
    });
    let graph_name = text(source, name);
    let Some(identity) = identifier_key(graph_name) else {
        return;
    };
    classes
        .entry(identity.into_owned())
        .or_default()
        .push(class_facts(source, class, at_module, graph_name));
}

fn class_facts(source: &str, class: Node, at_module: bool, graph_name: &str) -> ClassFacts {
    let mut facts = ClassFacts {
        graph_name: graph_name.to_owned(),
        ..ClassFacts::default()
    };
    let mut cursor = class.walk();
    facts.plain_for_inheritance = class.kind() == "class_declaration"
        && at_module
        && !class
            .named_children(&mut cursor)
            .any(|c| c.kind() == "decorator");
    for heritage in class
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "class_heritage")
    {
        let mut inner = heritage.walk();
        for clause in heritage
            .named_children(&mut inner)
            .filter(|c| c.kind() == "extends_clause")
        {
            facts.base = match clause.child_by_field_name("value") {
                Some(v) if v.kind() == "identifier" => identifier_key(text(source, v))
                    .map_or(Base::Unknown, |name| Base::Named(name.into_owned())),
                _ => Base::Unknown,
            };
        }
    }
    let Some(body) = class.child_by_field_name("body") else {
        return facts;
    };
    // The field-chain proof keeps its existing plain declaration boundary;
    // escaped lexical class names are needed here only for inheritance.
    facts.field = field_chain::field_init(
        source,
        body,
        facts.plain_for_inheritance && !graph_name.contains('\\'),
    );
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        if !matches!(member.kind(), "method_definition" | "comment") {
            facts.plain_for_inheritance = false;
        }
        if !matches!(
            member.kind(),
            "method_definition" | "public_field_definition"
        ) {
            continue;
        }
        let Some(key) = member.child_by_field_name("name") else {
            continue;
        };
        let name = text(source, key);
        let plain_name = key.kind() == "property_identifier" && !name.contains('\\');
        let mut tokens = member.walk();
        let is_static = member.children(&mut tokens).any(|t| t.kind() == "static");
        if !plain_name
            || name == "constructor"
            || member.child_by_field_name("body").is_none()
            || member
                .children(&mut tokens)
                .any(|t| matches!(t.kind(), "get" | "set" | "decorator"))
        {
            facts.plain_for_inheritance = false;
        } else if !is_static && member.kind() == "method_definition" {
            facts
                .methods
                .entry(name.to_string())
                .and_modify(|unique| *unique = false)
                .or_insert(true);
        }
        if is_static {
            facts.statics.insert(name.to_string());
        } else if member.kind() == "method_definition" && may_name_constructor(source, key) {
            facts.ctor_returns_value |= member
                .child_by_field_name("body")
                .is_some_and(returns_value);
        }
    }
    facts
}

/// A non-computed instance method can be the constructor even when quoted.
/// Leave unproved string escapes conservative without treating computed keys as constructors.
fn may_name_constructor(source: &str, key: Node) -> bool {
    let name = text(source, key);
    match key.kind() {
        "property_identifier" => identifier_key(name).is_none_or(|name| name == "constructor"),
        "string" => name
            .get(1..name.len().saturating_sub(1))
            .is_none_or(|name| {
                !name.is_empty() && identifier_key(name).is_none_or(|name| name == "constructor")
            }),
        _ => false,
    }
}

/// True when a `return <value>;` of `body` itself (not of a nested function or
/// class) exists.
fn returns_value(body: Node) -> bool {
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        if n.kind() == "return_statement" && n.named_child_count() > 0 {
            return true;
        }
        let mut cursor = n.walk();
        for c in n.children(&mut cursor) {
            if !FUNCTION_KINDS.contains(&c.kind()) && !CLASS_KINDS.contains(&c.kind()) {
                stack.push(c);
            }
        }
    }
    false
}

/// What one occurrence of a name does.
enum Role {
    /// The `name` of a `variable_declarator` (the frame's parent).
    Declarator,
    /// A parameter, pattern, assignment target or other declaration.
    OtherBinding,
    /// A use that does not bind or write the name.
    Read,
}

fn binding_role(f: &Frame) -> Role {
    let n = f.node;
    if n.kind() == "type_identifier" {
        return match f.parent {
            Some(p) if CLASS_KINDS.contains(&p.kind()) && is_field_of(p, "name", n) => {
                Role::OtherBinding
            }
            _ => Role::Read,
        };
    }
    let Some((parent, target)) = f.target else {
        return Role::Read;
    };
    let is_field = |field: &str| is_field_of(parent, field, target);
    match parent.kind() {
        "variable_declarator" if is_field("name") => Role::Declarator,
        "assignment_expression" | "augmented_assignment_expression" if is_field("left") => {
            Role::OtherBinding
        }
        "update_expression" if is_field("argument") => Role::OtherBinding,
        "arrow_function" if is_field("parameter") => Role::OtherBinding,
        "function_expression" | "generator_function" if is_field("name") => Role::OtherBinding,
        "for_in_statement" if !is_field("left") => Role::Read,
        "catch_clause" if !is_field("parameter") => Role::Read,
        "required_parameter" | "optional_parameter" if is_field("value") => Role::Read,
        "assignment_pattern" | "object_assignment_pattern" if is_field("right") => Role::Read,
        // In `import { Worker as Local }`, only Local is a local binding.
        "import_specifier" => {
            if parent
                .child_by_field_name("alias")
                .map_or_else(|| is_field("name"), |alias| alias.id() == target.id())
            {
                Role::OtherBinding
            } else {
                Role::Read
            }
        }
        kind if BINDING_PARENT_KINDS.contains(&kind) => Role::OtherBinding,
        _ if n.kind() == "shorthand_property_identifier_pattern" => Role::OtherBinding,
        _ => Role::Read,
    }
}

fn is_field_of(parent: Node, field: &str, child: Node) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|c| c.id() == child.id())
}

/// True for the node kinds that can spell a local variable's or a class's
/// name.
fn is_name_node(n: Node) -> bool {
    matches!(
        n.kind(),
        "identifier" | "shorthand_property_identifier_pattern" | "type_identifier"
    )
}

/// True when the declarator ends before `call` starts and the declaration's
/// own block contains `call`: the name `call` reads is this declaration's.
fn declaration_reaches(declared: &Declared, call: Node) -> bool {
    if declared.end_byte > call.start_byte() {
        return false;
    }
    let Some((start, end)) = declared.block else {
        return false;
    };
    start <= call.start_byte() && call.end_byte() <= end
}

fn span(n: Node) -> Span {
    (n.start_byte(), n.end_byte())
}

fn text<'s>(source: &'s str, n: Node) -> &'s str {
    source.get(n.start_byte()..n.end_byte()).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint_of(src: &str, callee: &str) -> Vec<(String, String)> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .expect("typescript grammar");
        let tree = parser.parse(src, None).expect("parse");
        let mut stack = vec![tree.root_node()];
        while let Some(n) = stack.pop() {
            if n.kind() == "call_expression"
                && n.child_by_field_name("function")
                    .is_some_and(|f| text(src, f) == callee)
            {
                return ReceiverScopes::default().constructed_receiver_properties(src, n);
            }
            let mut cursor = n.walk();
            for c in n.children(&mut cursor) {
                stack.push(c);
            }
        }
        panic!("no call {callee} in fixture");
    }

    fn constructed(ty: &str) -> Vec<(String, String)> {
        vec![
            ("receiver_hint".to_string(), ty.to_string()),
            ("receiver_hint_via".to_string(), "constructed".to_string()),
        ]
    }

    #[test]
    fn only_a_static_name_on_an_instance_method_can_replace_this() {
        for ctor in [
            r#""constructor"() { return new Other(); }"#,
            "'constructor'() { return new Other(); }",
            r"constr\u0075ctor() { return new Other(); }",
            r#""constr\x75ctor"() { return new Other(); }"#,
        ] {
            let code = format!(
                "class Other {{ run() {{}} }} class Worker {{ {ctor} run() {{}} }} \
                 function go() {{ const work = new Worker(); work.run(); }}"
            );
            assert!(hint_of(&code, "work.run").is_empty(), "{ctor}");
        }
        for member in [
            r#"static "constructor"() { return new Other(); }"#,
            r#"["constructor"]() { return new Other(); }"#,
            r#""helper"() { return new Other(); }"#,
            r#""he\u006cper"() { return new Other(); }"#,
            "'constructor'() { this.ready = true; }",
        ] {
            let code = format!(
                "class Other {{ run() {{}} }} class Worker {{ {member} run() {{}} }} \
                 function go() {{ const work = new Worker(); work.run(); }}"
            );
            assert_eq!(
                hint_of(&code, "work.run"),
                constructed("Worker"),
                "{member}"
            );
        }
    }

    #[test]
    fn an_empty_quoted_member_name_is_not_a_constructor() {
        for name in ["''", "\"\""] {
            let code = format!(
                "class Other {{ run() {{}} }} \
                 class Worker {{ {name}() {{ return new Other(); }} run() {{}} }} \
                 function go() {{ const work = new Worker(); work.run(); }}"
            );
            assert_eq!(hint_of(&code, "work.run"), constructed("Worker"), "{name}");
        }
    }

    #[test]
    fn default_values_read_escaped_bindings_without_declaring_them() {
        for parameters in [r"value = W\u006frker", r"{ value = W\u006frker } = {}"] {
            let code = format!(
                "class Worker {{ run() {{}} }} function go({parameters}) {{ \
                 const work = new Worker(); work.run(); }}"
            );
            assert_eq!(
                hint_of(&code, "work.run"),
                constructed("Worker"),
                "{parameters}"
            );
        }
        let shadow = r"class Other { run() {} } class Worker { run() {} }
            function go(W\u006frker = Other) { const work = new Worker(); work.run(); }";
        assert!(hint_of(shadow, "work.run").is_empty());
    }

    #[test]
    fn imported_spelling_has_its_own_lexical_identity() {
        let expected = vec![
            ("receiver_hint".to_owned(), "worker::Worker".to_owned()),
            (
                "receiver_hint_via".to_owned(),
                crate::graph_store::RECEIVER_HINT_VIA_TS_DIRECT_IMPORT.to_owned(),
            ),
        ];
        for (spec, local) in [
            (r"Wor\u006ber as Local", "Local"),
            (r"W\u006frker", "Worker"),
        ] {
            let code = format!(
                "import {{ {spec} }} from './worker'; \
                 function go() {{ const work = new {local}(); work.run(); }}"
            );
            assert_eq!(hint_of(&code, "work.run"), expected, "{spec}");
        }
    }

    #[test]
    fn const_let_and_var_from_new_carry_the_class() {
        for kw in ["const", "let", "var"] {
            let src = format!("function f() {{ {kw} w = new Worker(1); return w.run(); }}");
            assert_eq!(hint_of(&src, "w.run"), constructed("Worker"), "{kw}");
        }
    }

    #[test]
    fn generic_construction_carries_the_class_name() {
        let src = "const f = () => { const w = new Box<number>(); w.get(); };";
        assert_eq!(hint_of(src, "w.get"), constructed("Box"));
    }

    #[test]
    fn what_the_function_does_not_prove_carries_nothing() {
        let cases = [
            (
                "function f() { let w = new A(); w = new B(); w.run(); }",
                "reassigned",
            ),
            (
                "function f() { const w = new A(); { const w = new B(); w.run(); } }",
                "shadowed",
            ),
            ("function f(w) { w.run(); }", "parameter"),
            ("function f() { const w = make(); w.run(); }", "call value"),
            (
                "function f() { const w = new ns.A(); w.run(); }",
                "qualified ctor",
            ),
            (
                "function f() { w.run(); const w = new A(); }",
                "after the call",
            ),
            (
                "function f() { { const w = new A(); } w.run(); }",
                "inner block",
            ),
            ("function f() { const { w } = o; w.run(); }", "destructured"),
            ("function f() { let w = new A(); w++; w.run(); }", "updated"),
            (
                "function f() { let w = new A(); g(() => { w = 1; }); w.run(); }",
                "closure write",
            ),
            (
                "const w = new A(); function f() { w.run(); }",
                "module scope",
            ),
            ("function f() { const w = new A(); this.w.run(); }", "chain"),
            (
                "function f() { let w = new A(); (w) = new B(); w.run(); }",
                "parenthesized write",
            ),
            (
                "function f() { let w = new A(); w! = new B(); w.run(); }",
                "non-null write",
            ),
            (
                "function f() { let w = new A(); (w as any) = new B(); w.run(); }",
                "as write",
            ),
            (
                "function f() { let w = new A(); (w)++; w.run(); }",
                "parenthesized update",
            ),
            (
                "function f() { const w = new A(); { class w { static run() {} } w.run(); } }",
                "class declaration",
            ),
            (
                "function f() { const w = new A(); g(w => 1); w.run(); }",
                "bare arrow parameter",
            ),
            (
                "class A {} class B {} function f(A: typeof B) { const w = new A(); w.run(); }",
                "constructor parameter",
            ),
            (
                "class A {} function o(A) { function f() { const w = new A(); w.run(); } }",
                "constructor bound by an outer function",
            ),
            (
                "class A {} class B {} A = B; function f() { const w = new A(); w.run(); }",
                "constructor reassigned in the program",
            ),
            (
                "function f() { let w = new A(); (<any>w) = new B(); w.run(); }",
                "type-assertion write",
            ),
            (
                "function f() { let w = new A(); (w satisfies A) = new B(); w.run(); }",
                "satisfies write",
            ),
            (
                "class A { run() {} } function f() { const w = new A(); return class w { static s = w.run(); }; }",
                "named class expression",
            ),
            (
                "class A { run() {} } const g = function A() { const w = new A(); w.run(); };",
                "constructor named by a function expression",
            ),
            (
                "class Other { run() {} } class Worker extends Other { static run() {} } function f() { const w = new Worker(); w.run(); }",
                "static member of the constructed class",
            ),
            (
                "class Worker { static run = () => 1; } function f() { const w = new Worker(); w.run(); }",
                "static field of the constructed class",
            ),
            (
                "class Other { run() {} } class Worker { constructor() { return new Other(); } run() {} } function f() { const w = new Worker(); w.run(); }",
                "constructor returns a replacement",
            ),
            (
                "class B { constructor() { return {}; } } class W extends B { run() {} } function f() { const w = new W(); w.run(); }",
                "base constructor returns a replacement",
            ),
            (
                "import { Base } from './b'; class W extends Base { run() {} } function f() { const w = new W(); w.run(); }",
                "base declared elsewhere",
            ),
            (
                "class W extends mix(A) { run() {} } function f() { const w = new W(); w.run(); }",
                "base is an expression",
            ),
        ];
        for (src, why) in cases {
            let callee = if why == "chain" {
                "this.w.run"
            } else {
                "w.run"
            };
            assert_eq!(hint_of(src, callee), Vec::new(), "{why}");
        }
    }

    #[test]
    fn a_file_local_class_constructed_in_a_function_carries_the_class() {
        let src = "class A { run() {} } function f() { const w = new A(); w.run(); }";
        assert_eq!(hint_of(src, "w.run"), constructed("A"));
    }

    #[test]
    fn an_in_file_chain_without_replacement_carries_the_class() {
        let src = "class B { constructor() { this.x = 1; this.f = () => { return 2; }; } } \
                   class W extends B { run() {} } \
                   function f() { const w = new W(); w.run(); }";
        assert_eq!(hint_of(src, "w.run"), constructed("W"));
    }

    #[test]
    fn explicit_prototype_access_does_not_add_an_inherited_owner() {
        let source = "class Base { run() {} } class W extends Base {} \
                      Base.prototype.run = replacement; \
                      function f() { const w = new W(); w.run(); }";
        assert_eq!(hint_of(source, "w.run"), constructed("W"));
    }

    #[test]
    fn inherited_owner_requires_plain_ancestors_above_the_declaring_class() {
        let cases = [
            ("run = () => 2;", "W"),
            ("constructor() { this.run = () => 2; }", "W"),
            ("unrelated() {}", "Mid"),
        ];
        for (root_member, expected) in cases {
            let code = format!(
                "class Root {{ {root_member} }} class Mid extends Root {{ run() {{}} }} \
                 class W extends Mid {{}} function f() {{ const w = new W(); w.run(); }}"
            );
            assert_eq!(
                hint_of(&code, "w.run"),
                constructed(expected),
                "{root_member}"
            );
        }
    }

    #[test]
    fn destructuring_a_prototype_does_not_add_an_inherited_owner() {
        let cases = [
            ("const { prototype: methods } = Base;", "W"),
            ("const { prototype } = Base;", "W"),
            ("const { prototype = {} } = Base;", "W"),
            ("const { 'prototype': methods } = Base;", "W"),
            ("const { ['prototype']: methods } = Base;", "W"),
            ("const { [key]: methods } = Base;", "W"),
            ("const { label: prototype } = Base;", "Base"),
        ];
        for (binding, expected) in cases {
            let code = format!(
                "class Base {{ run() {{}} }} class W extends Base {{}} {binding} \
                 function f() {{ const w = new W(); w.run(); }}"
            );
            assert_eq!(hint_of(&code, "w.run"), constructed(expected), "{binding}");
        }
    }

    #[test]
    fn computed_prototype_keys_do_not_add_an_inherited_owner() {
        let cases = [
            ("const key = 'prototype'; const value = Base[key];", "W"),
            (
                "const alias = Base; const value = alias['proto' + 'type'];",
                "W",
            ),
            ("const value = Reflect.get(Base, 'prototype');", "W"),
            ("const key = 'prototype'; Reflect.get(Base, key);", "W"),
            ("const value = Reflect.get(Base, 'label');", "Base"),
            ("const value = Base['label'];", "Base"),
            ("const items = [13]; const value = items[0];", "Base"),
        ];
        for (binding, expected) in cases {
            let code = format!(
                "class Base {{ run() {{}} }} class W extends Base {{}} {binding}                  function f() {{ const w = new W(); w.run(); }}"
            );
            assert_eq!(hint_of(&code, "w.run"), constructed(expected), "{binding}");
        }
    }

    #[test]
    fn a_static_member_of_another_name_does_not_decline() {
        let src =
            "class W { static make() {} run() {} } function f() { const w = new W(); w.run(); }";
        assert_eq!(hint_of(src, "w.run"), constructed("W"));
    }

    #[test]
    fn member_writes_withdraw_only_the_affected_call_hint() {
        let cases = [
            ("w.run = replacement;", false),
            ("(w).run = replacement;", false),
            ("w!.run = replacement;", false),
            ("(w as A).run = replacement;", false),
            (r"w.r\u0075n = replacement;", false),
            (r"w['r\u0075n'] = replacement;", false),
            ("(w).other = replacement;", true),
            ("const prior = (w).run;", true),
            ("(w.run) = replacement;", false),
            ("w.run += replacement;", false),
            ("++w.run;", false),
            ("delete w.run;", false),
            ("w['run'] = replacement;", false),
            ("w[key] = replacement;", false),
            ("[w.run] = values;", false),
            ("for (w.run of values) {}", false),
            ("function later() { w.run = replacement; }", false),
            ("const prior = w.run;", true),
            ("w.other = replacement;", true),
            ("w['other'] = replacement;", true),
            ("other.run = replacement;", true),
        ];
        for (middle, keeps_hint) in cases {
            let code = format!(
                "class A {{ run() {{}} }} function f() {{ const w = new A(); {middle} w.run(); }}"
            );
            let expected = if keeps_hint {
                constructed("A")
            } else {
                Vec::new()
            };
            assert_eq!(hint_of(&code, "w.run"), expected, "{middle}");
        }
    }

    #[test]
    fn member_write_uses_the_canonical_receiver_identity() {
        let cases = [
            ("(/* note */ w).run = replacement;", false),
            (r"\u0077.run = replacement;", false),
            (r"\u{77}.run = replacement;", false),
            (r"\u{78}.run = replacement;", true),
        ];
        let hints = cases.map(|(middle, _)| {
            let code = format!(
                "class A {{ run() {{}} }} function f() {{ const w = new A(); {middle} w.run(); }}"
            );
            !hint_of(&code, "w.run").is_empty()
        });
        assert_eq!(hints, cases.map(|(_, expected)| expected));
    }

    #[test]
    fn member_writes_outside_the_local_function_leave_the_hint() {
        let src = "class A { run() {} } function f() { const w = new A(); w.run(); } \
                   function g() { const w = new A(); w.run = replacement; }";
        assert_eq!(hint_of(src, "w.run"), constructed("A"));
    }

    #[test]
    fn reads_through_wrappers_do_not_decline() {
        let src = "function f() { const w = new A(); g((w as any), w!); w.run(); }";
        assert_eq!(hint_of(src, "w.run"), constructed("A"));
    }

    /// Review of PR #479: the hint used to rescan the whole enclosing function
    /// for every member call. Each scope's table is now built once, whatever
    /// the number of calls in it.
    #[test]
    fn each_scope_is_scanned_once_per_tree() {
        let body = "console.log(i); ".repeat(2_000);
        let src = format!("function f() {{ const w = new A(); {body} w.run(); }}");
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .expect("typescript grammar");
        let tree = parser.parse(&src, None).expect("parse");
        let mut scopes = ReceiverScopes::default();
        let mut hints = 0;
        let mut calls = 0;
        let mut stack = vec![tree.root_node()];
        while let Some(n) = stack.pop() {
            if n.kind() == "call_expression" {
                calls += 1;
                if !scopes.constructed_receiver_properties(&src, n).is_empty() {
                    hints += 1;
                }
            }
            let mut cursor = n.walk();
            for c in n.children(&mut cursor) {
                stack.push(c);
            }
        }
        assert_eq!(calls, 2_001);
        assert_eq!(hints, 1, "only w.run carries a hint");
        assert_eq!(scopes.builds, 1, "one pass per tree");
    }

    /// Review of PR #479 (Codex security finding): nested functions made every
    /// scope's table walk the whole subtree again, 23.5 s on a 270 KB file of
    /// 40 nested functions. The pass now visits each node once, whatever the
    /// nesting, and no query adds a visit.
    #[test]
    fn nested_scopes_are_not_rescanned() {
        let depth = 40;
        let bindings: String = (0..2_000).map(|i| format!("let v{i} = {i}; ")).collect();
        let mut src = String::new();
        for d in 0..depth {
            src.push_str(&format!(
                "function f{d}() {{ const w{d} = new A(); w{d}.run(); "
            ));
        }
        src.push_str(&bindings);
        src.push_str(&"}".repeat(depth));
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .expect("typescript grammar");
        let tree = parser.parse(&src, None).expect("parse");
        let mut scopes = ReceiverScopes::default();
        let mut nodes = 0;
        let mut hints = 0;
        let mut stack = vec![tree.root_node()];
        while let Some(n) = stack.pop() {
            nodes += 1;
            if n.kind() == "call_expression"
                && !scopes.constructed_receiver_properties(&src, n).is_empty()
            {
                hints += 1;
            }
            let mut cursor = n.walk();
            for c in n.children(&mut cursor) {
                stack.push(c);
            }
        }
        assert_eq!(hints, depth, "every w<d>.run carries A");
        assert_eq!(scopes.builds, 1);
        assert_eq!(scopes.visits, nodes, "each node visited once");
    }

    #[test]
    fn reads_of_the_name_elsewhere_do_not_decline() {
        let src = "function f() { const w = new A(); log(w); const o = { w }; return w.run(); }";
        assert_eq!(hint_of(src, "w.run"), constructed("A"));
    }
}

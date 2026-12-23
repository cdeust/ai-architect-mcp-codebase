// parser::spec::rust_scope — which names are BOUND at a call site, so the
// speculative by-value argument scan (issue #87) can tell a value from a
// function reference.
// source: ADR-9836, measured on 2026-09-09 against DYResearch/dy-wcet @ 1e93ccd.

use std::collections::HashSet;

use tree_sitter::Node;

use super::rust_file::{RustFile, Site};
use crate::parser::node_text;

/// The node kind that bounds a binding scope for this analysis. A closure
/// does NOT: its body sees every name its enclosing function binds, so
/// stopping there hid those bindings from a call inside the closure (issue
/// #329, measured on DYResearch/dy-wcet v4.1.2 `examples/rta_probe.rs:85`).
/// source: tree-sitter-rust 0.24.2 src/node-types.json.
const FUNCTION_KIND: &str = "function_item";

/// A closure, the scope root only when no function encloses it (a closure
/// in a `const`/`static` initializer).
const CLOSURE_KIND: &str = "closure_expression";

/// Node kinds that introduce bindings through a `pattern` field.
/// source: tree-sitter-rust 0.24.2 src/node-types.json (`parameter` and
/// `let_declaration` both declare a required `pattern` field).
const BINDING_KINDS: [&str; 2] = ["parameter", "let_declaration"];

/// Node kinds that bind names through a `pattern` field in addition to
/// `BINDING_KINDS`: `if let` / `while let` (`let_condition`), a `match` arm and
/// a `for` loop. Counted only where a name must be bound EXACTLY ONCE
/// (`binding_of`), so that a name rebound by one of them cannot keep the type of
/// an earlier binding. `bound_in_scope` keeps its narrower set: adding names
/// there would change which by-value arguments count as function references.
/// source: tree-sitter-rust 0.24.2 src/node-types.json (`let_condition`,
/// `match_arm` and `for_expression` each declare a `pattern` field).
const EXTRA_BINDING_KINDS: [&str; 3] = ["let_condition", "match_arm", "for_expression"];

/// A closure's parameter list. Its children are `parameter` (typed, `|x: T|`,
/// already a `BINDING_KINDS` node) or a bare `_pattern` (untyped, `|x|`),
/// which has no `pattern` field because it IS the pattern.
/// source: tree-sitter-rust 0.24.2 src/node-types.json (`closure_parameters`
/// children: `_pattern` | `parameter`).
const CLOSURE_PARAMETERS_KIND: &str = "closure_parameters";

/// The `pattern` field name shared by both binding kinds.
const PATTERN_FIELD: &str = "pattern";

/// Leaf kinds that NAME a binding inside a pattern. A struct pattern's
/// shorthand field (`Point { x, y }`) is its own kind, not an `identifier`,
/// so collecting only the latter silently misses it.
/// source: tree-sitter-rust 0.24.2 src/node-types.json.
const BINDING_LEAF_KINDS: [&str; 2] = ["identifier", "shorthand_field_identifier"];

/// True when the function enclosing `call_node` binds `name`: by a parameter, a
/// `let`, or those of a closure inside it.
///
/// precondition: `call_node` is a node inside the tree of `file`.
/// postcondition: `false` when `call_node` sits outside any function or closure.
/// Scope is approximated at function granularity by design; see ADR-9836.
pub(super) fn bound_in_scope(file: &RustFile, call_node: Node, name: &str) -> bool {
    enclosing_scope(call_node)
        .is_some_and(|scope| file.sites(scope, name).iter().any(|site| site.plain))
}

/// True when a `use` declaration inside the function that encloses `node`
/// mentions any `::` segment of `path` as a whole word. The index records the
/// `use` items of files and modules but not those of function bodies, so such
/// a declaration may rebind the name in a way the resolver cannot see.
/// source: measured on tree-sitter-rust 0.24.2 through `parse_file` (issue #339).
pub(super) fn scope_use_mentions(file: &RustFile, node: Node, path: &str) -> bool {
    enclosing_scope(node).is_some_and(|scope| {
        path.split("::")
            .any(|segment| file.use_mentions(scope, segment))
    })
}

/// The nearest enclosing `function_item`, `call_node` itself included; when
/// none encloses it, the outermost enclosing closure.
fn enclosing_scope(call_node: Node) -> Option<Node> {
    let mut outermost_closure = None;
    let mut node = Some(call_node);
    while let Some(current) = node {
        match current.kind() {
            FUNCTION_KIND => return Some(current),
            CLOSURE_KIND => outermost_closure = Some(current),
            _ => {}
        }
        node = current.parent();
    }
    outermost_closure
}

/// True for a node that binds names by itself: a `parameter`, a `let`, or an
/// untyped closure parameter, which is its own pattern.
pub(super) fn binds_plainly(node: Node, parent: Option<Node>) -> bool {
    BINDING_KINDS.contains(&node.kind())
        || parent.is_some_and(|p| p.kind() == CLOSURE_PARAMETERS_KIND)
}

/// The pattern of a node that binds names, whatever its form; `None` for any
/// other node.
pub(super) fn pattern_of<'t>(node: Node<'t>, parent: Option<Node>) -> Option<Node<'t>> {
    let kind = node.kind();
    if BINDING_KINDS.contains(&kind) || EXTRA_BINDING_KINDS.contains(&kind) {
        return node.child_by_field_name(PATTERN_FIELD);
    }
    binds_plainly(node, parent).then_some(node)
}

/// True when `ancestor` is `node` or holds it.
pub(super) fn is_ancestor(ancestor: Node, node: Node) -> bool {
    std::iter::successors(Some(node), |n| n.parent()).any(|n| n.id() == ancestor.id())
}

/// Harvests every `identifier` leaf inside one pattern, so destructuring
/// binds all of its names rather than only the simple case.
pub(super) fn collect_identifiers(source: &str, pattern: Node, out: &mut HashSet<String>) {
    let mut stack = vec![pattern];
    while let Some(node) = stack.pop() {
        if BINDING_LEAF_KINDS.contains(&node.kind()) {
            let text = node_text(source, node);
            if !text.is_empty() {
                out.insert(text);
            }
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            stack.push(child);
        }
    }
}

// ---------------------------------------------------------------------------
// Typed local bindings: issue #283 palier 3 (lot 6).
//
// `bound_in_scope` (above) answers "is this name bound at all" for issue #87's
// by-value-argument scan; `receiver_hint` (issue #283 palier 3) needs a strictly
// stronger answer: which binding does the name denote at this call, and what
// type does it declare. Both read the same sites (`RustFile`), so they can never
// disagree about what "bound" means (ADR-9836's own rationale).
// ---------------------------------------------------------------------------

/// The `type` field name shared by `parameter` (required) and
/// `let_declaration` (optional). source: tree-sitter-rust 0.24.2
/// src/node-types.json.
const TYPE_FIELD: &str = "type";
/// `let_declaration`'s optional initializer field.
const VALUE_FIELD: &str = "value";
/// `call_expression`'s callee field (`T::assoc` in `let s = T::assoc(...)`).
const FUNCTION_FIELD: &str = "function";
/// The prefix field shared by `scoped_identifier` (expression paths) and
/// `scoped_type_identifier` (type paths) — everything before the path's
/// final `::` segment.
const PATH_FIELD: &str = "path";
/// The final-segment field shared by the same two node kinds.
const NAME_FIELD: &str = "name";

/// The binding `name` denotes at `call_node`, whatever its pattern: the only one
/// of the enclosing function (closures included, issue #329), or, of several, the
/// one live at the call (issue #350). `None` when something other than a pattern
/// may bind the name too: an item of the function (`const`, `static`, const
/// generic, `use`) or a macro.
///
/// precondition: `call_node` is a node inside the tree of `file`.
pub(super) fn binding_of<'t>(file: &RustFile<'t>, call_node: Node, name: &str) -> Option<Site<'t>> {
    let scope = enclosing_scope(call_node)?;
    if file.may_be_rebound(scope, name) {
        return None;
    }
    match file.sites(scope, name) {
        [] => None,
        [only] => Some(*only),
        _ => file.live_site(scope, name, call_node),
    }
}

/// The type the binding of `name` at `call_node` declares, when it is a plain
/// (optionally `mut`) identifier pattern in one of the three forms of plan §2.2
/// palier 3: a typed parameter, a typed `let`, or a `let x = T::assoc(...)`
/// constructor call. With a type read off `Type::assoc(..)`, the name of `assoc`:
/// the resolver checks what `assoc` returns (issue #370).
///
/// The type is kept as written, path included (`b::Set`): the resolver needs the
/// path to tell `a::Set` from `b::Set` (issue #368) and the macro pass to tell a
/// std type from a namesake (issue #339). Only the macro pass looks through `?`,
/// `.unwrap()` and `.expect(..)` (`through_results`).
pub(super) fn declared_at(
    file: &RustFile,
    call_node: Node,
    name: &str,
    through_results: bool,
) -> Option<Declared> {
    let site = binding_of(file, call_node, name)?;
    if site.declaration.kind() == "let_declaration" && !site.reaches(call_node) {
        return None;
    }
    if simple_identifier_name(file, site.pattern)? != name {
        return None;
    }
    binding_declared(file, site.declaration, through_results)
}

/// The name bound by a pattern that is a plain identifier, optionally
/// wrapped in `mut` (`mut_pattern`) — the only two pattern shapes plan §2.2
/// palier 3 considers "a simple identifier". Any other pattern kind
/// (destructuring, tuple, struct, reference, ...) returns `None`: those
/// names are still counted by the caller's `collect_identifiers` pass (so
/// they correctly invalidate a same-named simple binding elsewhere), just
/// never carry a type from THIS binding site.
fn simple_identifier_name(source: &str, pattern: Node) -> Option<String> {
    match pattern.kind() {
        "identifier" => Some(node_text(source, pattern)),
        "mut_pattern" => {
            let mut cursor = pattern.walk();
            let found = pattern
                .named_children(&mut cursor)
                .find(|c| c.kind() == "identifier");
            found.map(|n| node_text(source, n))
        }
        _ => None,
    }
}

/// A binding's declared type and, when the type was read off `Type::assoc(..)`,
/// the name of `assoc` (issue #370): the written path says which type `assoc`
/// belongs to, not what it returns.
pub(super) struct Declared {
    pub(super) ty: String,
    pub(super) assoc: Option<String>,
}

/// The simplified type ONE `parameter`/`let_declaration` binding declares or
/// constructs, per plan §2.2 palier 3's three concrete forms:
///   1. `x: [&][mut] T` (parameter's required `type` field, or a `let`'s
///      optional one) — `type_name` strips the reference and any
///      generic-parameter list.
///   2. `let x = T::assoc(...)` — no `type` field; the initializer's callee
///      must be a `scoped_identifier` (`T::assoc`, or `mod::T::assoc`), and
///      the type is that path as written (`mod::T`, issue #368).
///
/// A bare `let x = make();` (callee has no `::`) or any other initializer
/// shape (`let x = 5;`, `let x = other_call();` with a non-scoped callee)
/// returns `None` — "un initialiseur non typable", plan §2.2.
fn binding_declared(source: &str, binding_node: Node, through_results: bool) -> Option<Declared> {
    if let Some(ty) = binding_node.child_by_field_name(TYPE_FIELD) {
        let ty = type_name(source, ty)?;
        if is_generic_parameter(source, binding_node, &ty) {
            return None;
        }
        return Some(Declared { ty, assoc: None });
    }
    if binding_node.kind() != "let_declaration" {
        return None;
    }
    let value = binding_node.child_by_field_name(VALUE_FIELD)?;
    let (call, unwrapped) = constructor_call(source, value, through_results)?;
    let func = call.child_by_field_name(FUNCTION_FIELD)?;
    if func.kind() != "scoped_identifier" {
        return None;
    }
    if unwrapped && !is_known_constructor(source, func) {
        return None;
    }
    let path = func.child_by_field_name(PATH_FIELD)?;
    let assoc = func
        .child_by_field_name(NAME_FIELD)
        .map(|n| node_text(source, n));
    let ty = expr_path_name(source, path)?;
    Some(Declared { ty, assoc })
}

/// True when `name` is a generic parameter declared by an item enclosing `at`
/// (`fn f<T>`, `impl<T>`, `trait Tr<T>`): the name then stands for whatever the
/// caller passes, not for a struct of the file that happens to share it (#418).
fn is_generic_parameter(source: &str, at: Node, name: &str) -> bool {
    let mut current = at.parent();
    while let Some(node) = current {
        if let Some(params) = node.child_by_field_name("type_parameters") {
            let mut cursor = params.walk();
            let declared = params.named_children(&mut cursor).any(|p| {
                ["name", "left"]
                    .iter()
                    .filter_map(|f| p.child_by_field_name(f))
                    .any(|n| node_text(source, n) == name)
            });
            if declared {
                return true;
            }
        }
        current = node.parent();
    }
    false
}

// source: std constructors that return `Self`, or `Result<Self, _>` through
// `io::Result`: `File::create`, `File::open`, `BufWriter::new`,
// `Vec::with_capacity`, `TcpStream::connect` (https://doc.rust-lang.org/std/).
const KNOWN_CONSTRUCTORS: [&str; 6] = [
    "new",
    "create",
    "create_new",
    "open",
    "with_capacity",
    "connect",
];
// source: `Result::unwrap` and `Result::expect` return the `Ok` value, the
// same type `?` yields.
const RESULT_UNWRAPPERS: [&str; 2] = ["unwrap", "expect"];

/// The call a `let` initialiser is. With `through_results` (the macro
/// destination lookup, issue #339) it looks through `?`, `.unwrap()` and
/// `.expect(..)` and reports that it did; any other wrapper, `x.map(..)` for
/// one, ends the search.
pub(super) fn constructor_call<'t>(
    source: &str,
    value: Node<'t>,
    through_results: bool,
) -> Option<(Node<'t>, bool)> {
    let mut node = value;
    let mut unwrapped = false;
    loop {
        let inner = match node.kind() {
            "call_expression" if through_results => unwrapped_receiver(source, node),
            "try_expression" if through_results => Some(node.named_child(0)?),
            "call_expression" => return Some((node, unwrapped)),
            _ => return None,
        };
        match inner {
            Some(next) => {
                node = next;
                unwrapped = true;
            }
            None => return Some((node, unwrapped)),
        }
    }
}

/// `x` of `x.unwrap()` or `x.expect(..)`.
fn unwrapped_receiver<'t>(source: &str, call: Node<'t>) -> Option<Node<'t>> {
    let function = call.child_by_field_name(FUNCTION_FIELD)?;
    if function.kind() != "field_expression" {
        return None;
    }
    let field = node_text(source, function.child_by_field_name("field")?);
    if !RESULT_UNWRAPPERS.contains(&field.as_str()) {
        return None;
    }
    function.child_by_field_name(VALUE_FIELD)
}

/// True when the associated function of `T::assoc` is a known constructor.
fn is_known_constructor(source: &str, scoped: Node) -> bool {
    scoped
        .child_by_field_name(NAME_FIELD)
        .is_some_and(|n| KNOWN_CONSTRUCTORS.contains(&node_text(source, n).as_str()))
}

/// A TYPE expression as written, generics stripped: unwraps `reference_type`
/// (`&T`, `&mut T`) and `generic_type` (`Wrapper<T>` -> `Wrapper`) recursively,
/// then reads a `type_identifier` or a `scoped_type_identifier` verbatim
/// (`mod::Type`). Anything else (tuple, slice or array types, `dyn Trait`,
/// primitive types) is not a plain named type this rule covers: `None`.
fn type_name(source: &str, node: Node) -> Option<String> {
    match node.kind() {
        "reference_type" | "generic_type" => node
            .child_by_field_name(TYPE_FIELD)
            .and_then(|n| type_name(source, n)),
        "type_identifier" | "scoped_type_identifier" => Some(node_text(source, node)),
        _ => None,
    }
}

/// An EXPRESSION path as written (mirrors `type_name` for the `T::assoc(..)`
/// form, whose callee is an expression path): a bare `identifier` (`T`), a
/// `scoped_identifier` (`mod::T`), or a `generic_type` path's `type` field
/// recursively (turbofish-shaped paths). Anything else: `None`.
fn expr_path_name(source: &str, node: Node) -> Option<String> {
    match node.kind() {
        "identifier" | "scoped_identifier" => Some(node_text(source, node)),
        "generic_type" => node
            .child_by_field_name(TYPE_FIELD)
            .and_then(|n| expr_path_name(source, n)),
        _ => None,
    }
}

// parser::spec::rust_return_type — issues #348 and #349: the receiver type of a
// local that a free function initialised, read off that function's declared
// return type.
//
// source: measured on DYResearch/dy-wcet v4.1.6 (commit 8bb83ad) with the
// 0.13.0 release: 15 of the 17 sites the static run left unresolved bind their
// receiver this way (`let s = generate(..)`, `let Some(s) = build(..) else
// { .. }`, `admitted(t).expect(..)`), and the language-server pass resolves
// them all, so the type is knowable from the signature.
//
// A wrong single edge is worse than none, so every step declines on doubt:
// the callee is a plain identifier naming exactly ONE free function of the
// file, declared in a scope that encloses the call, with no `use`, tuple
// struct, `const` or `static` of the same name in the file and no local of
// that name; its return type is a plain named type that is not one of its own
// generic parameters. An `Option` or `Result` is unwrapped only through a form
// the source spells out: `let Some(s) = .. else`, `let Ok(s) = .. else`,
// `.expect(..)`, `.unwrap()` and `?`. A callee in another file is out of
// reach for this single-file pass and stays for the language server. The same
// forms open through `if let Some(s) = ..` and `while let Some(s) = ..` (issue
// #390), where the binding lives in the consequence or the loop body only; and
// the parameter of a closure that is the sole argument of `is_some_and`,
// `is_none_or`, `map`, `and_then` (`Option`) or `is_ok_and`, `map`, `and_then`
// (`Result`) called on such a function's result takes its payload type.

use tree_sitter::Node;

use super::rust_file::{RustFile, Site};
use super::rust_scope::{binding_of, bound_in_scope, constructor_call, is_ancestor};
use super::rust_type_scope::Shown;
use crate::parser::node_text;

/// source: tree-sitter-rust 0.24.2 src/node-types.json.
const FUNCTION_FIELD: &str = "function";
const TYPE_FIELD: &str = "type";
const VALUE_FIELD: &str = "value";
const RETURN_TYPE_FIELD: &str = "return_type";
const TYPE_PARAMETERS_FIELD: &str = "type_parameters";
const ALTERNATIVE_FIELD: &str = "alternative";
const TYPE_ARGUMENTS_FIELD: &str = "type_arguments";

/// The two std wrappers an explicit unwrapping form may open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wrapper {
    Option,
    Result,
}

/// A receiver type read off a return type, and the crate its name comes from
/// when only an explicit `use` shows it: that crate is not known to belong to
/// the repository, so the hint stays unverified until the indexer says so.
pub(super) struct ReturnTypeHint {
    pub(super) ty: String,
    pub(super) import_root: Option<String>,
    /// The whole path when the type is shown by a `use` of the same crate
    /// (`crate::shapes::Set`): which crate `crate` names depends on the target
    /// the file belongs to, which only the resolver knows (issue #357).
    pub(super) local_import: Option<String>,
}

/// How the binding takes its value from the initialiser.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// `let s = <init>;`
    Plain,
    /// `let Some(s) = <init> else { .. };`, `let Ok(s) = <init> else { .. };`, or
    /// `if let` / `while let` with the same patterns (issue #390).
    Unwrapping(Wrapper),
}

/// A function's declared return type.
enum Returned<'t> {
    Plain(Node<'t>),
    Wrapped(Wrapper, Node<'t>),
}

/// precondition: `call_node` is a node inside a parsed Rust function and
/// `receiver` the plain `identifier` that names the receiver of the call.
/// postcondition: `Some(T)` iff the receiver is bound exactly once, by a
/// `let` with no written type, or by `if let` / `while let`, whose initialiser
/// is a call of a free function of this file whose return type gives `T` as
/// described in the module header; `None` on every other shape. `T` is the type's last `::` segment
/// with generics stripped, like `receiver_hint`.
pub(super) fn return_type_hint(
    source: &RustFile,
    call_node: Node,
    receiver: Node,
) -> Option<ReturnTypeHint> {
    let name = node_text(source, receiver);
    let binding = binding_of(source, call_node, &name)?;
    let declaration = binding.declaration;
    let reaches = match declaration.kind() {
        "let_declaration" => {
            declaration.child_by_field_name(TYPE_FIELD).is_none() && binding.reaches(call_node)
        }
        "let_condition" => binding.reaches(call_node),
        _ => false,
    };
    if !reaches {
        return None;
    }
    let shape = binding_shape(source, &binding, &name)?;
    let value = declaration.child_by_field_name(VALUE_FIELD)?;
    let (call, unwrapped) = constructor_call(source, value, true)?;
    let function = callee_function(source, call_node, call)?;
    let ty = pick_type(source, shape, unwrapped, returned_type(source, function)?)?;
    hint_of_type(source, function, ty)
}

/// precondition: `call` is a call expression inside the function that holds
/// `call_node`, whose result is an `Option` or a `Result`.
/// postcondition: `Some(T)` iff `call` names a free function of this file, as
/// `return_type_hint` requires, declared to return `wrapper<T, ..>` for the
/// `wrapper` `method` opens as a closure argument (the module header lists the
/// methods); `T` is then the type the closure's parameter has.
pub(super) fn payload_hint(
    source: &RustFile,
    call_node: Node,
    call: Node,
    method: &str,
) -> Option<ReturnTypeHint> {
    let function = callee_function(source, call_node, call)?;
    let Returned::Wrapped(wrapper, inner) = returned_type(source, function)? else {
        return None;
    };
    if !opened_by(wrapper, method) {
        return None;
    }
    let ty = plain_type(source, inner)?;
    hint_of_type(source, function, ty)
}

/// source: std docs, `Option::{is_some_and, is_none_or, map, and_then}` and
/// `Result::{is_ok_and, map, and_then}` each take a closure whose one argument
/// is the `Ok` or `Some` payload by value (https://doc.rust-lang.org/std/).
fn opened_by(wrapper: Wrapper, method: &str) -> bool {
    match wrapper {
        Wrapper::Option => ["is_some_and", "is_none_or", "map", "and_then"].contains(&method),
        Wrapper::Result => ["is_ok_and", "map", "and_then"].contains(&method),
    }
}

/// The free function `call` names, when the callee is a plain identifier of
/// exactly one free function of this file that no local of the caller hides.
fn callee_function<'t>(source: &RustFile<'t>, call_node: Node, call: Node) -> Option<Node<'t>> {
    let callee = call.child_by_field_name(FUNCTION_FIELD)?;
    if callee.kind() != "identifier" {
        return None;
    }
    let callee_name = node_text(source, callee);
    if bound_in_scope(source, call_node, &callee_name) {
        return None;
    }
    unique_visible_function(source, call, &callee_name)
}

/// The hint for the return type `ty` of `function`, or `None`
/// when `ty` is one of the function's generics, an alias, or not shown.
fn hint_of_type(source: &RustFile, function: Node, ty: String) -> Option<ReturnTypeHint> {
    // An alias of the file (`type Set = ..`, `use x::Real as Set`) names another
    // type, which the last-segment lookup would not find.
    if is_own_generic(source, function, &ty) || source.is_alias(&ty) {
        return None;
    }
    let (import_root, local_import) =
        match super::rust_type_scope::type_source(source, function, &ty) {
            Shown::No => return None,
            Shown::Local => (None, None),
            Shown::LocalImport(path) => (None, Some(path)),
            Shown::Import(root) => (Some(root), None),
        };
    Some(ReturnTypeHint {
        ty,
        import_root,
        local_import,
    })
}

/// How `binding` takes its value, from its pattern and the `else` of its
/// declaration. `None` for every pattern this pass does not cover.
fn binding_shape(source: &str, binding: &Site, name: &str) -> Option<Shape> {
    let pattern = binding.pattern;
    let refutable = binding.declaration.kind() == "let_condition";
    if !refutable && names_only(source, pattern, name) {
        return Some(Shape::Plain);
    }
    // `let Some(s) = .. else` needs its `else`; `if let` / `while let` have none.
    let has_else = binding
        .declaration
        .child_by_field_name(ALTERNATIVE_FIELD)
        .is_some();
    if pattern.kind() != "tuple_struct_pattern" || !(refutable || has_else) {
        return None;
    }
    let head = pattern.child_by_field_name(TYPE_FIELD)?;
    let wrapper = match node_text(source, head).as_str() {
        "Some" => Wrapper::Option,
        "Ok" => Wrapper::Result,
        _ => return None,
    };
    let mut cursor = pattern.walk();
    let inner: Vec<Node> = pattern
        .named_children(&mut cursor)
        .filter(|c| c.id() != head.id())
        .collect();
    (inner.len() == 1 && names_only(source, inner[0], name)).then_some(Shape::Unwrapping(wrapper))
}

/// True when `pattern` is exactly the identifier `name`, optionally `mut`.
pub(super) fn names_only(source: &str, pattern: Node, name: &str) -> bool {
    match pattern.kind() {
        "identifier" => node_text(source, pattern) == name,
        "mut_pattern" => {
            let mut cursor = pattern.walk();
            let mut children = pattern.named_children(&mut cursor);
            children
                .next()
                .is_some_and(|c| c.kind() == "identifier" && node_text(source, c) == name)
                && children.next().is_none()
        }
        _ => false,
    }
}

/// The type the binding gets, per the shape of its pattern, whether the
/// initialiser was unwrapped in the source, and the function's return type.
fn pick_type(source: &str, shape: Shape, unwrapped: bool, returned: Returned) -> Option<String> {
    match (shape, unwrapped, returned) {
        (Shape::Plain, false, Returned::Plain(ty)) => plain_type(source, ty),
        (Shape::Plain, true, Returned::Wrapped(_, inner)) => plain_type(source, inner),
        (Shape::Unwrapping(open), false, Returned::Wrapped(wrapper, inner)) if open == wrapper => {
            plain_type(source, inner)
        }
        _ => None,
    }
}

/// The declared return type of `function`, split into an `Option` or `Result`
/// and its first type argument when it is one. `None` for a function with no
/// return type, or when the file defines a type of its own named `Option` or
/// `Result`, which would make the split a guess.
fn returned_type<'t>(source: &RustFile, function: Node<'t>) -> Option<Returned<'t>> {
    let ty = function.child_by_field_name(RETURN_TYPE_FIELD)?;
    let Some(wrapper) = wrapper_of(source, ty) else {
        return Some(Returned::Plain(ty));
    };
    if ["Option", "Result"].iter().any(|w| source.redefines(w)) {
        return None;
    }
    let args = ty.child_by_field_name(TYPE_ARGUMENTS_FIELD)?;
    let mut cursor = args.walk();
    let first = args
        .named_children(&mut cursor)
        .find(|c| c.kind() != "lifetime")?;
    Some(Returned::Wrapped(wrapper, first))
}

/// `Some(Option)` for `Option<T>` and `Some(Result)` for `Result<T, E>` or
/// `io::Result<T>`, judged by the last segment of the head of a generic type.
fn wrapper_of(source: &str, ty: Node) -> Option<Wrapper> {
    if ty.kind() != "generic_type" {
        return None;
    }
    let head = ty.child_by_field_name(TYPE_FIELD)?;
    // source: `Option` and `Result` live in `std::option`, `std::result` (re-exported
    // by `core`), plus `std::io::Result`; any other path, `my::Option` for one, is
    // another type that only shares the name (#418).
    match node_text(source, head).as_str() {
        "Option" | "std::option::Option" | "core::option::Option" => Some(Wrapper::Option),
        "Result"
        | "std::result::Result"
        | "core::result::Result"
        | "io::Result"
        | "std::io::Result" => Some(Wrapper::Result),
        _ => None,
    }
}

/// A named type with its reference and generics stripped, reduced to its last
/// `::` segment. `None` for `impl Trait`, `dyn Trait`, tuples, arrays and the
/// like: those are not a type a method can be looked up on by name.
pub(super) fn plain_type(source: &str, node: Node) -> Option<String> {
    match node.kind() {
        "reference_type" | "generic_type" => {
            plain_type(source, node.child_by_field_name(TYPE_FIELD)?)
        }
        "type_identifier" => Some(node_text(source, node)),
        // A path before the name (`other::Set`) says which type is meant; the
        // resolver keeps the last segment only, so it could pick a namesake.
        _ => None,
    }
}

/// True when `ty` is one of the generic parameters `function` declares, so its
/// return type names no concrete type. Judged on the words of the parameter
/// list, which can only over-decline.
fn is_own_generic(source: &str, function: Node, ty: &str) -> bool {
    function
        .child_by_field_name(TYPE_PARAMETERS_FIELD)
        .is_some_and(|params| mentions_word(&node_text(source, params), ty))
}

/// The one free function named `name` declared in this file, when its scope
/// encloses `call` and nothing else in the file could be what `name` denotes.
fn unique_visible_function<'t>(file: &RustFile<'t>, call: Node, name: &str) -> Option<Node<'t>> {
    let function = file.only_function(name)?;
    let visible = !file.use_mentions(file.root, name) && is_ancestor(function.parent()?, call);
    visible.then_some(function)
}

/// True when `text` holds `word` as a whole identifier.
fn mentions_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w == word)
}

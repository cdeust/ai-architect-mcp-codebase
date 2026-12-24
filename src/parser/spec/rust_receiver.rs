// parser::spec::rust_receiver — the parser-side half of issue #283 palier 3
// (lot 6): attaches a `receiver_hint` to a Rust CallSite when its receiver is
// a simple local identifier bound exactly once in the enclosing function.
//
// source: tasks/plan-issues-282-283-284.md §2.2 palier 3 / §2.3 (lot 6) and
// ADR-<pending> (content in the PR body pending publication — coordinator
// note 2026-09-09).
//
// THE SPLIT: `rust_scope::declared_at` owns "what names are bound
// in this scope, and with what simplified type" (a scope/binding concern
// shared with issue #87's `bound_in_scope`, same traversal, richer
// read). This module owns only the call-site-shaped question: "does THIS
// call's receiver spell a plain local identifier at all", and if so, looks
// its name up in that map. The two together are `receiver_hint`.
//
// TWO CALL SHAPES, ONE ENTRY POINT: a real `call_expression` (`s.m()`) has
// the receiver buried inside a `field_expression`'s `value` field; a
// macro-argument-reconstructed call (`rust_macro_calls`, `assert_eq!(s.m(),
// ..)`) already hands over the receiver `identifier` node directly (no
// `call_expression` exists for it — tree-sitter never expands macros).
// `receiver_identifier` accepts either node shape so `rust.rs` and
// `rust_macro_calls.rs` can both call `receiver_hint` the same way.

use tree_sitter::Node;

use super::rust_file::RustFile;
use crate::parser::node_text;

/// The `function` field name on `call_expression`. source: tree-sitter-rust
/// 0.24.2 src/node-types.json.
const FUNCTION_FIELD: &str = "function";
/// The `value` field name on `field_expression` — the receiver expression of
/// `value.field`.
const VALUE_FIELD: &str = "value";

/// precondition: `node` is either a `call_expression` (the callee's own
/// call node) or an `identifier` (a macro-reconstructed call's receiver,
/// already isolated by `rust_macro_calls::scan_token_tree`) that sits
/// somewhere inside a parsed Rust function/closure body.
/// postcondition: `Some(T)` iff `node`'s receiver is a plain local
/// identifier bound EXACTLY ONCE in the enclosing scope by a parameter or
/// `let` whose type is determinable (plan §2.2 palier 3): `T.ty` is that
/// type as written, path included and generics stripped (`b::Set`, issue
/// #368; the resolver reads the path), and `T.assoc` the
/// associated function of a `Type::assoc(..)` initialiser (issue #370). `None` for every other
/// shape: a chained/indexed/field-access receiver (`self.tasks.get`,
/// `sets[0].response_of`, `x.trim().len`), a `self`/`Self` receiver
/// (paliers 1-2 own those, gated to `Method` callers only — this palier
/// applies to ANY caller, so it deliberately does not special-case `self`;
/// `self`'s node kind is `self`, never `identifier`, so it structurally
/// never reaches the lookup of `declared_at`), or a receiver not bound
/// exactly once with a typed simple pattern.
pub(super) fn receiver_hint(source: &RustFile, node: Node) -> Option<super::rust_scope::Declared> {
    let receiver = receiver_identifier(node)?;
    let name = node_text(source, receiver);
    if name.is_empty() {
        return None;
    }
    // `node` and `receiver` share the same enclosing function/closure (the
    // latter is a descendant of the former when `node` is a
    // `call_expression`, or the same node when `node` is already the
    // receiver identifier) — either walks `enclosing_scope` to the same
    // ancestor, so looking the name up via `node` is exact, not a guess.
    super::rust_scope::declared_at(source, node, &name, false)
}

/// A receiver hint and how it was derived.
pub(super) struct DerivedHint {
    pub(super) ty: String,
    /// True when the type was read off a declared return type instead of off
    /// the binding: a free function's (issues #348 and #349) or, with
    /// `constructed`, an associated function's (issue #355).
    pub(super) via_return_type: bool,
    /// The crate an explicit `use` names the return type through, when that is
    /// the only thing showing where the type comes from.
    pub(super) import_root: Option<String>,
    /// The whole path of a `use` of the same crate that shows the return type
    /// (issue #357).
    pub(super) local_import: Option<String>,
    /// True when the receiver spells its own type: a tuple constructor, a
    /// struct literal or `Type::assoc(..)` (issue #355). The resolver then keeps
    /// only candidates of the caller's file.
    pub(super) constructed: bool,
    /// The associated function of a `let x = Type::assoc(..)` binding: the
    /// resolver keeps the hint only when `assoc` returns the type (issue #370).
    pub(super) assoc: Option<String>,
}

/// `receiver_hint`, and when the binding writes no type, the type read off the
/// declared return type of the free function that initialised it, and when
/// neither, the type the receiver's own constructor expression spells. Each
/// source is tried only when the ones before it have nothing, so no site an
/// earlier source already types changes.
pub(super) fn receiver_hint_with_origin(source: &RustFile, node: Node) -> Option<DerivedHint> {
    if let Some(declared) = receiver_hint(source, node) {
        return Some(DerivedHint {
            ty: declared.ty,
            via_return_type: false,
            import_root: None,
            local_import: None,
            constructed: false,
            assoc: declared.assoc,
        });
    }
    if let Some(receiver) = receiver_identifier(node) {
        let found =
            super::rust_return_type::return_type_hint(source, node, receiver).or_else(|| {
                super::rust_closure_receiver::closure_parameter_hint(source, node, receiver)
            });
        if let Some(found) = found {
            return Some(DerivedHint {
                ty: found.ty,
                via_return_type: true,
                import_root: found.import_root,
                local_import: found.local_import,
                constructed: false,
                assoc: None,
            });
        }
    }
    constructed_or_derived_hint(source, node)
}

/// The sources that read the receiver's own expression or a copy of a binding,
/// tried after every declared or return-type source (issues #355, #390).
fn constructed_or_derived_hint(source: &RustFile, node: Node) -> Option<DerivedHint> {
    if let Some(found) = super::rust_constructed_receiver::constructed_hint(source, node) {
        return Some(DerivedHint {
            ty: found.ty,
            via_return_type: found.via_return_type,
            import_root: None,
            local_import: None,
            constructed: true,
            assoc: None,
        });
    }
    if node.kind() == "call_expression" {
        if let Some(found) = super::rust_closure_receiver::closure_result_hint(source, node) {
            return Some(found);
        }
    }
    super::rust_clone_receiver::cloned_hint(source, node)
}

/// `receiver_hint` with the type as written, path included (`fmt::Formatter`).
/// Only the macro-destination lookup uses it (issue #339): the qualifier is
/// what tells a std type from a namesake.
pub(super) fn receiver_type_path(source: &RustFile, node: Node) -> Option<String> {
    let receiver = receiver_identifier(node)?;
    let name = node_text(source, receiver);
    if name.is_empty() {
        return None;
    }
    super::rust_scope::declared_at(source, node, &name, true).map(|declared| declared.ty)
}

/// The receiver's `identifier` node, when `node`'s shape names one plainly:
///   - `node` itself, when it already IS an `identifier` (the
///     macro-reconstructed-call shape).
///   - `node.function.value`, when `node` is a `call_expression` whose
///     callee is `field_expression` (`x.m(...)`) AND that field_expression's
///     `value` is itself a plain `identifier` — a chain (`x.trim().len()`),
///     an index (`sets[0].response_of()`), or another field access
///     (`self.tasks.get()`) all fail this last check and return `None`.
pub(super) fn receiver_identifier(node: Node) -> Option<Node> {
    if node.kind() == "identifier" {
        return Some(node);
    }
    if node.kind() != "call_expression" {
        return None;
    }
    let function = node.child_by_field_name(FUNCTION_FIELD)?;
    if function.kind() != "field_expression" {
        return None;
    }
    let value = function.child_by_field_name(VALUE_FIELD)?;
    if value.kind() == "identifier" {
        Some(value)
    } else {
        None
    }
}

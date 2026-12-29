// parser::spec::walkers::typescript — the TypeScript/TSX definition walker
// (ADR-0055 phase 9). Reproduces the pre-migration hand-written TS walker
// (`parser::typescript::extract`) at EXACT parity, driven by the `TsFamilySpec`
// sub-table instead of hardcoded `TS_*` constants.
//
// TypeScript is class-model-shaped but carries six structural divergences the
// generic class-model arms cannot express (enumerated on `TsFamilySpec`), so
// `walk_defs` delegates the whole file here. This module holds the dispatch,
// the export wrapper and functions. Its submodules hold the rest, split along the
// §4.1 concern boundary: `classes` (heritage, methods, fields), `members`
// (interfaces, enums, type aliases, value declarations) and `calls` (the
// call-site walk). Imports route through the generic `imports::walk_imports`
// via `TsConventions::imports_of` (edge kind `Defines`).
//
// Distinctive behaviors preserved here:
//   - An `export_statement` marks its inner declaration `pub` (threaded, not a
//     token check); a re-export (`export { x }`, `export * from`) emits nothing.
//   - A getter and setter of the same name are TWO `Method`s on ONE QN (no
//     dedup — `def_qn` is `{scope}::{name}`).
//   - A class member is a `Field` + `HasField`; an interface `property_signature`
//     is likewise a `Field`. A field/const/property's `type_annotation` is the
//     BARE type text (`number`), the grammar's leading `: ` stripped (issue #140),
//     matching the clike/constants/types walkers' bare `type_field` convention.
//   - An abstract method signature (`abstract_method_signature`) inside a class
//     body emits a `Method` + `HasMethod` like a concrete method (bodiless, so no
//     calls are scanned), aligned with Swift's bodiless
//     `protocol_function_declaration` and Java's `abstract` `method_declaration`
//     (issue #141).
//   - A call site emits TWO refs: `Defines`(caller → call-site node) AND
//     `Calls`(caller → callee tail).

mod calls;
mod classes;
mod members;

use tree_sitter::Node;

use super::super::lang_spec::{LangSpec, TsFamilySpec};
use super::{end_line_of, imports, kind_in, line_of, type_uses, WalkCtx};
use crate::parser::{node_field_text, ExtractedNode, ExtractedRef, LABEL_FUNCTION};
use calls::ts_walk_calls;

/// Top-level TypeScript definition walker: dispatches each child of `parent` to
/// the concern its node kind names. At file scope declarations are not exported
/// unless wrapped in an `export_statement`; `dispatch_decl` threads the export
/// flag into the same emitters.
pub(super) fn walk_ts_defs(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    parent: Node,
    scope: &str,
) {
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        dispatch_decl(spec, tf, ctx, child, scope, false);
    }
}

/// Dispatches one top-level or exported declaration. `is_exported` is `true`
/// when reached through an `export_statement`. An `import_statement` routes to
/// the generic import walker; an `export_statement` recurses its children with
/// the flag set; every other kind is a def/class/interface/enum/type-alias/
/// value declaration or (a re-export clause, a decorator, punctuation) ignored.
fn dispatch_decl(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    child: Node,
    scope: &str,
    is_exported: bool,
) {
    let k = child.kind();
    if kind_in(spec.import_node_kinds, k) {
        imports::walk_imports(spec, ctx, child, scope);
    } else if kind_in(tf.export_kinds, k) {
        let mut cursor = child.walk();
        for inner in child.children(&mut cursor) {
            dispatch_decl(spec, tf, ctx, inner, scope, true);
        }
    } else if kind_in(spec.function_node_kinds, k) {
        emit_function(spec, ctx, child, scope, is_exported);
    } else if kind_in(spec.class_node_kinds, k) {
        classes::emit_class(spec, tf, ctx, child, scope, is_exported);
    } else if kind_in(spec.interface_node_kinds, k) {
        members::emit_interface(spec, tf, ctx, child, scope, is_exported);
    } else if kind_in(spec.enum_node_kinds, k) {
        members::emit_enum(spec, tf, ctx, child, scope, is_exported);
    } else if kind_in(tf.type_alias_kinds, k) {
        members::emit_type_alias(spec, tf, ctx, child, scope, is_exported);
    } else if kind_in(spec.value_decl_node_kinds, k) {
        members::emit_value_decl(spec, tf, ctx, child, scope, is_exported);
    }
}

/// `"pub"` for an exported declaration, empty otherwise. TS visibility of a
/// top-level definition is exactly its export status.
pub(super) fn export_vis(is_exported: bool) -> String {
    if is_exported {
        "pub".to_string()
    } else {
        String::new()
    }
}

/// Whether a node's source text begins with the `async ` keyword. Reproduces
/// the hand-written `has_async_keyword`. A generator (`function*`) begins with
/// `function`, so it is correctly non-async.
pub(super) fn has_async(source: &str, node: Node) -> bool {
    source[node.byte_range()].starts_with("async ")
}

/// The BARE type text of a member's `type` field (a `type_annotation` node whose
/// grammar text is `": T"`): the leading `:` and surrounding whitespace stripped,
/// so a class field / interface property / const `age: number` yields `number`
/// rather than `: number` (issue #140). Empty when the member has no annotation
/// (the field is absent → `node_field_text` returns empty → no `:` to strip).
/// Aligns TS with the house convention: the clike/constants/types walkers all
/// store the bare `type_field` text.
///
/// pre: `node` is a class field / interface property / const declarator whose
///      `type_field` (when present) names a `type_annotation` node.
/// post: result has no leading `:` and no surrounding whitespace; empty iff the
///       annotation is absent.
pub(super) fn ts_type_annotation(source: &str, node: Node, type_field: &str) -> String {
    let raw = node_field_text(source, node, type_field);
    match raw.trim_start().strip_prefix(':') {
        Some(rest) => rest.trim().to_string(),
        None => raw,
    }
}

/// Emits a free function (`Function` + `Defines`), `is_async` property, `pub`
/// when exported, and scans its body for calls. Both `function_declaration` and
/// `generator_function_declaration` route here.
fn emit_function(spec: &LangSpec, ctx: &mut WalkCtx, node: Node, scope: &str, is_exported: bool) {
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let qn = spec.conventions.def_qn(scope, &name, 0);
    let body = spec.body_field.and_then(|f| node.child_by_field_name(f));
    let mut properties = vec![(
        "is_async".to_string(),
        has_async(ctx.source, node).to_string(),
    )];
    // Return type + constructed types (issue #92).
    type_uses::append_type_use_props(spec, ctx, node, body, &mut properties);
    ctx.nodes.push(ExtractedNode {
        label: LABEL_FUNCTION.to_string(),
        name: name.clone(),
        qualified_name: qn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: export_vis(is_exported),
        properties,
    });
    ctx.refs.push(ExtractedRef {
        kind: "Defines".to_string(),
        from_qualified_name: scope.to_string(),
        to_qualified_name: qn.clone(),
    });
    if let Some(body) = body {
        ts_walk_calls(spec, ctx, body, &qn);
    }
}

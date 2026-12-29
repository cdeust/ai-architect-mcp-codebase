// parser::spec::walkers::typescript::members — the interface / enum /
// type-alias / value-declaration emitters for the TypeScript walker
// (ADR-0055 phase 9). Split from `walkers/typescript/mod.rs` along the §4.1
// concern boundary; the `ExtractedNode`/`ExtractedRef` contract is unchanged.

use tree_sitter::Node;

use super::super::super::lang_spec::{LangSpec, TsFamilySpec};
use super::super::{end_line_of, kind_in, line_of, WalkCtx};
use super::calls::ts_walk_calls;
use super::{export_vis, has_async, ts_type_annotation};
use crate::parser::{
    node_field_text, node_text, qual, ExtractedNode, ExtractedRef, LABEL_CONSTANT, LABEL_ENUM,
    LABEL_FIELD, LABEL_FUNCTION, LABEL_METHOD, LABEL_TRAIT, LABEL_TYPE_ALIAS, LABEL_VARIANT,
};

/// Emits an interface (`Trait` + `Defines`), a `bases` CSV property + one
/// `Extends` ref per base in its `extends_type_clause` (bare names only — no
/// `generic_type` unwrapping, as in the hand-written walker), then recurses
/// its body for method/property signatures.
///
/// The `bases` property is what `resolver::extends::resolve_extends` reads
/// (`s.bases`, queried per `Struct`/`Enum`/`Trait` label) — without it a
/// `Trait`'s `extends` clause parses to a ref-only fact the indexer drops
/// (`indexer::persist::edges::resolve_edge_table` defers/drops raw `Extends`
/// refs pending the CSV property), so the edge would never resolve. Mirrors
/// the `Struct`/`implements` fix for the parallel `interface extends Base`
/// case (issue #212 root cause 2).
pub(super) fn emit_interface(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    node: Node,
    scope: &str,
    is_exported: bool,
) {
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let qn = qual(scope, &name);
    let bases = collect_interface_extends(tf, ctx.source, node);
    let properties = if bases.is_empty() {
        Vec::new()
    } else {
        vec![("bases".to_string(), bases.join(","))]
    };
    ctx.nodes.push(ExtractedNode {
        label: LABEL_TRAIT.to_string(),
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
    for name in &bases {
        ctx.refs.push(ExtractedRef {
            kind: "Extends".to_string(),
            from_qualified_name: qn.clone(),
            to_qualified_name: name.clone(),
        });
    }
    if let Some(body) = spec.body_field.and_then(|f| node.child_by_field_name(f)) {
        emit_interface_body(spec, tf, ctx, body, &qn);
    }
}

/// Collects one base name per interface base named in an
/// `extends_type_clause`.
fn collect_interface_extends(tf: &TsFamilySpec, source: &str, node: Node) -> Vec<String> {
    let mut bases = Vec::new();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if !kind_in(tf.interface_extends_kinds, child.kind()) {
            continue;
        }
        let mut hcursor = child.walk();
        for hchild in child.children(&mut hcursor) {
            if kind_in(tf.heritage_name_kinds, hchild.kind()) {
                let name = node_text(source, hchild);
                if !name.is_empty() {
                    bases.push(name);
                }
            }
        }
    }
    bases
}

/// Recurses an interface body, emitting a `Method` (`is_async=false`) per
/// `method_signature` and a `Field` per `property_signature`. `interface_body`
/// and `object_type` both route here.
fn emit_interface_body(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    body: Node,
    iface_qn: &str,
) {
    if !kind_in(tf.interface_body_kinds, body.kind()) {
        return;
    }
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        let k = child.kind();
        if kind_in(tf.method_sig_kinds, k) {
            let name = node_field_text(ctx.source, child, spec.name_field);
            if name.is_empty() {
                continue;
            }
            let mqn = qual(iface_qn, &name);
            ctx.nodes.push(ExtractedNode {
                label: LABEL_METHOD.to_string(),
                name: name.clone(),
                qualified_name: mqn.clone(),
                start_line: line_of(child),
                end_line: end_line_of(child),
                visibility: String::new(),
                properties: vec![
                    ("is_async".to_string(), "false".to_string()),
                    ("receiver_type".to_string(), iface_qn.to_string()),
                ],
            });
            ctx.refs.push(ExtractedRef {
                kind: "HasMethod".to_string(),
                from_qualified_name: iface_qn.to_string(),
                to_qualified_name: mqn,
            });
        } else if kind_in(tf.property_sig_kinds, k) {
            let name = node_field_text(ctx.source, child, spec.name_field);
            if name.is_empty() {
                continue;
            }
            let type_ann = ts_type_annotation(ctx.source, child, spec.type_field);
            let fqn = qual(iface_qn, &name);
            ctx.nodes.push(ExtractedNode {
                label: LABEL_FIELD.to_string(),
                name,
                qualified_name: fqn.clone(),
                start_line: line_of(child),
                end_line: end_line_of(child),
                visibility: String::new(),
                properties: vec![("type_annotation".to_string(), type_ann)],
            });
            ctx.refs.push(ExtractedRef {
                kind: "HasField".to_string(),
                from_qualified_name: iface_qn.to_string(),
                to_qualified_name: fqn,
            });
        }
    }
}

/// Emits an enum (`Enum` + `Defines`), then one `Variant` + `HasVariant` per
/// member: an `enum_assignment` (named by `name`) or a bare `property_identifier`
/// (named by its own text).
pub(super) fn emit_enum(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    node: Node,
    scope: &str,
    is_exported: bool,
) {
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let qn = qual(scope, &name);
    ctx.nodes.push(ExtractedNode {
        label: LABEL_ENUM.to_string(),
        name: name.clone(),
        qualified_name: qn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: export_vis(is_exported),
        properties: Vec::new(),
    });
    ctx.refs.push(ExtractedRef {
        kind: "Defines".to_string(),
        from_qualified_name: scope.to_string(),
        to_qualified_name: qn.clone(),
    });
    if let Some(body) = spec.body_field.and_then(|f| node.child_by_field_name(f)) {
        emit_enum_members(spec, tf, ctx, body, &qn);
    }
}

fn emit_enum_members(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    body: Node,
    enum_qn: &str,
) {
    if !kind_in(tf.enum_body_kinds, body.kind()) {
        return;
    }
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        let k = child.kind();
        let name = if kind_in(tf.enum_assignment_kinds, k) {
            node_field_text(ctx.source, child, spec.name_field)
        } else if kind_in(tf.enum_member_ident_kinds, k) {
            node_text(ctx.source, child)
        } else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let vqn = qual(enum_qn, &name);
        ctx.nodes.push(ExtractedNode {
            label: LABEL_VARIANT.to_string(),
            name,
            qualified_name: vqn.clone(),
            start_line: line_of(child),
            end_line: end_line_of(child),
            visibility: String::new(),
            properties: Vec::new(),
        });
        ctx.refs.push(ExtractedRef {
            kind: "HasVariant".to_string(),
            from_qualified_name: enum_qn.to_string(),
            to_qualified_name: vqn,
        });
    }
}

/// Emits a `TypeAlias` + `Defines` with a `target_type` property (the `value`
/// field's text).
pub(super) fn emit_type_alias(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    node: Node,
    scope: &str,
    is_exported: bool,
) {
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let qn = qual(scope, &name);
    let target = node
        .child_by_field_name(tf.value_field)
        .map(|n| node_text(ctx.source, n))
        .unwrap_or_default();
    ctx.nodes.push(ExtractedNode {
        label: LABEL_TYPE_ALIAS.to_string(),
        name,
        qualified_name: qn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: export_vis(is_exported),
        properties: vec![("target_type".to_string(), target)],
    });
    ctx.refs.push(ExtractedRef {
        kind: "Defines".to_string(),
        from_qualified_name: scope.to_string(),
        to_qualified_name: qn,
    });
}

/// Walks a `lexical_declaration`/`variable_declaration`, dispatching each
/// `variable_declarator`. `const`-ness is read from the declaration's leading
/// keyword (only `const` yields a `Constant`; a `let`/`var` non-arrow yields
/// nothing).
pub(super) fn emit_value_decl(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    node: Node,
    scope: &str,
    is_exported: bool,
) {
    let declaration = ValueDecl {
        spec,
        tf,
        scope,
        is_exported,
        is_const: ctx.source[node.byte_range()].starts_with("const "),
    };
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if kind_in(tf.declarator_kinds, child.kind()) {
            emit_declarator(&declaration, ctx, child);
        }
    }
}

struct ValueDecl<'a> {
    spec: &'a LangSpec,
    tf: &'a TsFamilySpec,
    scope: &'a str,
    is_const: bool,
    is_exported: bool,
}

/// Emits one `variable_declarator`: an `arrow_function` value → a call-scanning
/// `Function`; a `const` non-arrow → a `Constant` (with its bare
/// `type_annotation`, issue #140); a `let`/`var` non-arrow → nothing. When the
/// `const`'s value is an object literal, its method and arrow-property bodies are
/// scanned for calls keyed under the const's QN (issue #142).
fn emit_declarator(decl: &ValueDecl<'_>, ctx: &mut WalkCtx, node: Node) {
    let spec = decl.spec;
    let scope = decl.scope;
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let value = node.child_by_field_name(decl.tf.value_field);
    let arrow = value.filter(|v| kind_in(decl.tf.arrow_kinds, v.kind()));

    let (label, qn, property) = if let Some(arrow) = arrow {
        (
            LABEL_FUNCTION,
            spec.conventions.def_qn(scope, &name, 0),
            ("is_async", has_async(ctx.source, arrow).to_string()),
        )
    } else if decl.is_const {
        (
            LABEL_CONSTANT,
            qual(scope, &name),
            (
                "type_annotation",
                ts_type_annotation(ctx.source, node, spec.type_field),
            ),
        )
    } else {
        return;
    };
    ctx.nodes.push(ExtractedNode {
        label: label.to_string(),
        name,
        qualified_name: qn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: export_vis(decl.is_exported),
        properties: vec![(property.0.into(), property.1)],
    });
    ctx.refs.push(ExtractedRef {
        kind: "Defines".into(),
        from_qualified_name: scope.into(),
        to_qualified_name: qn.clone(),
    });
    if let Some(value) = value {
        scan_initializer(decl, ctx, value, &qn);
    }
}

/// Scans the body of an arrow, an initializer call (including nested calls)
/// or an object literal's member bodies. Each belongs to the declarator.
fn scan_initializer(decl: &ValueDecl<'_>, ctx: &mut WalkCtx, value: Node, qn: &str) {
    let spec = decl.spec;
    let tf = decl.tf;
    if kind_in(tf.arrow_kinds, value.kind()) {
        if let Some(body) = spec.body_field.and_then(|f| value.child_by_field_name(f)) {
            ts_walk_calls(spec, ctx, body, qn);
        }
        return;
    }
    if kind_in(spec.call_node_kinds, value.kind()) {
        ts_walk_calls(spec, ctx, value, qn);
        return;
    }
    // Only methods and arrow-property bodies within object literals (#142).
    if !kind_in(tf.object_literal_kinds, value.kind()) {
        return;
    }
    let mut cursor = value.walk();
    for child in value.children(&mut cursor) {
        let k = child.kind();
        if kind_in(tf.method_def_kinds, k) {
            if let Some(body) = spec.body_field.and_then(|f| child.child_by_field_name(f)) {
                ts_walk_calls(spec, ctx, body, qn);
            }
        } else if kind_in(tf.pair_kinds, k) {
            let arrow = child
                .child_by_field_name(tf.value_field)
                .filter(|v| kind_in(tf.arrow_kinds, v.kind()));
            if let Some(arrow) = arrow {
                if let Some(body) = spec.body_field.and_then(|f| arrow.child_by_field_name(f)) {
                    ts_walk_calls(spec, ctx, body, qn);
                }
            }
        }
    }
}

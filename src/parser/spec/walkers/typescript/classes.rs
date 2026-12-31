// parser::spec::walkers::typescript::classes — the class emitters of the TypeScript walker: the class with its
// heritage, then its methods and fields.

use tree_sitter::Node;

use super::super::super::lang_spec::{LangSpec, TsFamilySpec};
use super::super::{end_line_of, kind_in, line_of, type_uses, WalkCtx};
use super::calls::ts_walk_calls;
use super::{export_vis, has_async, ts_type_annotation};
use crate::parser::{
    node_field_text, node_text, qual, ExtractedNode, ExtractedRef, Language, LABEL_FIELD,
    LABEL_METHOD, LABEL_STRUCT,
};

/// A class's collected heritage: base-class names (`extends`) and
/// interface names (`implements`), gathered once and reused for both the
/// `bases`/`implements` node properties (what `resolver::extends`/
/// `resolver::implements` actually read — `s.bases`/`s.implements` CSV
/// columns, per `resolve_extends`/`resolve_one_implements`) and the
/// `Extends`/`Implements` refs (kept for parity with the ref-level
/// ground truth; the indexer defers/drops raw ref kinds and relies on the
/// CSV properties for resolution — see `indexer::persist::edges::
/// resolve_edge_table`).
struct ClassHeritage {
    extends: Vec<String>,
    implements: Vec<String>,
}

impl ClassHeritage {
    fn is_empty(&self) -> bool {
        self.extends.is_empty() && self.implements.is_empty()
    }
}

/// Emits a class (`Struct` + `Defines`), its heritage (`bases`/`implements`
/// properties + `Extends`/`Implements` refs), then recurses its body for
/// methods and fields. Both `class_declaration` and
/// `abstract_class_declaration` route here.
pub(super) fn emit_class(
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
    let heritage = collect_class_heritage(tf, ctx.source, node);
    ctx.nodes.push(ExtractedNode {
        label: LABEL_STRUCT.to_string(),
        name: name.clone(),
        qualified_name: qn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: export_vis(is_exported),
        properties: class_heritage_properties(&heritage),
    });
    ctx.refs.push(ExtractedRef {
        kind: "Defines".to_string(),
        from_qualified_name: scope.to_string(),
        to_qualified_name: qn.clone(),
    });
    emit_class_heritage_refs(ctx, &heritage, &qn);
    if let Some(body) = spec.body_field.and_then(|f| node.child_by_field_name(f)) {
        emit_class_body(spec, tf, ctx, body, &qn);
    }
}

/// The `bases`/`implements` CSV properties for a `Struct` node, mirroring
/// Java's `class_inheritance` convention (`JavaConventions::class_inheritance`):
/// a property is recorded only when its clause is present.
fn class_heritage_properties(heritage: &ClassHeritage) -> Vec<(String, String)> {
    let mut properties = Vec::new();
    if !heritage.extends.is_empty() {
        properties.push(("bases".to_string(), heritage.extends.join(",")));
    }
    if !heritage.implements.is_empty() {
        properties.push(("implements".to_string(), heritage.implements.join(",")));
    }
    properties
}

/// Collects the base-class (`extends_clause`) and interface (`implements_clause`)
/// names out of a class's `class_heritage`, unwrapping a `generic_type` base
/// (`extends Wrapper<T>` → `Wrapper`). Reproduces `extract_class_heritage` +
/// `extract_heritage_clause`, but returns the names instead of emitting refs
/// directly, so the same walk feeds both the CSV properties and the refs.
fn collect_class_heritage(tf: &TsFamilySpec, source: &str, class_node: Node) -> ClassHeritage {
    let mut heritage = ClassHeritage {
        extends: Vec::new(),
        implements: Vec::new(),
    };
    let mut cursor = class_node.walk();
    for child in class_node.children(&mut cursor) {
        if !kind_in(tf.heritage_kinds, child.kind()) {
            continue;
        }
        let mut hcursor = child.walk();
        for clause in child.children(&mut hcursor) {
            let target = if kind_in(tf.extends_clause_kinds, clause.kind()) {
                &mut heritage.extends
            } else if kind_in(tf.implements_clause_kinds, clause.kind()) {
                &mut heritage.implements
            } else {
                continue;
            };
            collect_heritage_names(tf, source, clause, target);
        }
    }
    heritage
}

/// Appends one name per base type named directly in a heritage `clause`: a
/// bare `identifier`/`type_identifier`, or the `name` child of a `generic_type`.
fn collect_heritage_names(tf: &TsFamilySpec, source: &str, clause: Node, out: &mut Vec<String>) {
    let mut cursor = clause.walk();
    for child in clause.children(&mut cursor) {
        let name = if kind_in(tf.heritage_name_kinds, child.kind()) {
            node_text(source, child)
        } else if kind_in(tf.generic_type_kinds, child.kind()) {
            child
                .child_by_field_name("name")
                .map(|n| node_text(source, n))
                .unwrap_or_default()
        } else {
            continue;
        };
        if !name.is_empty() {
            out.push(name);
        }
    }
}

/// Emits one `Extends` ref per collected base-class name and one `Implements`
/// ref per collected interface name — unchanged ref-level output, now sourced
/// from the already-collected `ClassHeritage` instead of a second tree walk.
fn emit_class_heritage_refs(ctx: &mut WalkCtx, heritage: &ClassHeritage, class_qn: &str) {
    if heritage.is_empty() {
        return;
    }
    for name in &heritage.extends {
        ctx.refs.push(ExtractedRef {
            kind: "Extends".to_string(),
            from_qualified_name: class_qn.to_string(),
            to_qualified_name: name.clone(),
        });
    }
    for name in &heritage.implements {
        ctx.refs.push(ExtractedRef {
            kind: "Implements".to_string(),
            from_qualified_name: class_qn.to_string(),
            to_qualified_name: name.clone(),
        });
    }
}

/// Recurses a `class_body`, emitting a `Method` per `method_definition`, a
/// `Method` per `abstract_method_signature` (bodiless requirement, issue #141),
/// and a `Field` per `public_field_definition`. Other member kinds are ignored.
fn emit_class_body(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    body: Node,
    class_qn: &str,
) {
    if !kind_in(tf.class_body_kinds, body.kind()) {
        return;
    }
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        let k = child.kind();
        if kind_in(tf.method_def_kinds, k) {
            emit_method(spec, tf, ctx, child, class_qn);
        } else if kind_in(tf.abstract_method_sig_kinds, k) {
            emit_abstract_method(spec, tf, ctx, child, class_qn);
        } else if kind_in(tf.field_def_kinds, k) {
            emit_field(spec, tf, ctx, child, class_qn);
        }
    }
}

/// Emits a `Method` + `HasMethod` (receiver = the class QN) for an
/// `abstract_method_signature` — an abstract member is a requirement, extracted
/// like a concrete method so it is visible in the graph (issue #141). It is
/// bodiless, so no calls are scanned and `is_async` is always `false` (an
/// abstract member carries no `async ` keyword). Visibility comes from any
/// `accessibility_modifier` child, else empty. This mirrors Swift's bodiless
/// `protocol_function_declaration` (#98) and Java's `abstract` `method_declaration`.
///
/// pre: `node` is an `abstract_method_signature` inside `class_qn`'s body.
/// post: exactly one `Method` node and one `HasMethod`(class → method) ref are
///       pushed; no `CallSite`/`Calls` (bodiless). Emits nothing if unnamed.
fn emit_abstract_method(
    spec: &LangSpec,
    tf: &TsFamilySpec,
    ctx: &mut WalkCtx,
    node: Node,
    class_qn: &str,
) {
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let qn = spec.conventions.def_qn(class_qn, &name, 0);
    ctx.nodes.push(ExtractedNode {
        label: LABEL_METHOD.to_string(),
        name: name.clone(),
        qualified_name: qn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: member_visibility(tf, ctx.source, node),
        properties: vec![
            ("is_async".to_string(), "false".to_string()),
            ("receiver_type".to_string(), class_qn.to_string()),
        ],
    });
    ctx.refs.push(ExtractedRef {
        kind: "HasMethod".to_string(),
        from_qualified_name: class_qn.to_string(),
        to_qualified_name: qn,
    });
}

/// Emits a `Method` + `HasMethod` (receiver = the class QN), `is_async`
/// property, member visibility, and scans its body for calls. A getter and
/// setter of the same name produce TWO methods on the SAME QN (no dedup).
fn emit_method(spec: &LangSpec, tf: &TsFamilySpec, ctx: &mut WalkCtx, node: Node, class_qn: &str) {
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let qn = spec.conventions.def_qn(class_qn, &name, 0);
    let body = spec.body_field.and_then(|f| node.child_by_field_name(f));
    let mut properties = vec![
        (
            "is_async".to_string(),
            has_async(ctx.source, node).to_string(),
        ),
        ("receiver_type".to_string(), class_qn.to_string()),
    ];
    // Return type + constructed types (issue #92).
    type_uses::append_type_use_props(spec, ctx, node, body, &mut properties);
    if class_qn.rsplit_once("::").is_some_and(|(file, class)| {
        Language::has_extension(file, "ts")
            && ctx
                .ts_receivers
                .proves_imported_target(ctx.source, node, class, &name)
    }) {
        properties.push(("ts_import_target".to_owned(), "direct".to_owned()));
    }
    ctx.nodes.push(ExtractedNode {
        label: LABEL_METHOD.to_string(),
        name: name.clone(),
        qualified_name: qn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: member_visibility(tf, ctx.source, node),
        properties,
    });
    ctx.refs.push(ExtractedRef {
        kind: "HasMethod".to_string(),
        from_qualified_name: class_qn.to_string(),
        to_qualified_name: qn.clone(),
    });
    if let Some(body) = body {
        ts_walk_calls(spec, ctx, body, &qn);
    }
}

/// Emits a `Field` + `HasField` for a `public_field_definition`, with its
/// `type_annotation` (the bare type text, leading `: ` stripped — issue #140)
/// and member visibility.
fn emit_field(spec: &LangSpec, tf: &TsFamilySpec, ctx: &mut WalkCtx, node: Node, class_qn: &str) {
    let name = node_field_text(ctx.source, node, spec.name_field);
    if name.is_empty() {
        return;
    }
    let type_ann = ts_type_annotation(ctx.source, node, spec.type_field);
    let fqn = qual(class_qn, &name);
    ctx.nodes.push(ExtractedNode {
        label: LABEL_FIELD.to_string(),
        name,
        qualified_name: fqn.clone(),
        start_line: line_of(node),
        end_line: end_line_of(node),
        visibility: member_visibility(tf, ctx.source, node),
        properties: vec![("type_annotation".to_string(), type_ann)],
    });
    ctx.refs.push(ExtractedRef {
        kind: "HasField".to_string(),
        from_qualified_name: class_qn.to_string(),
        to_qualified_name: fqn,
    });
}

/// The visibility text of a class member: the first `accessibility_kinds`
/// (`accessibility_modifier`) child's text (`public`/`private`/`protected`),
/// or empty when none is present. Reproduces `extract_ts_member_visibility`.
fn member_visibility(tf: &TsFamilySpec, source: &str, node: Node) -> String {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .find(|c| kind_in(tf.accessibility_kinds, c.kind()))
        .map(|c| node_text(source, c))
        .unwrap_or_default();
    found
}

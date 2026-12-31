// indexer::persist::node_columns — the row of a parsed node: its fields and the parser's extra properties, mapped to
// the columns that `node_table_ddl` of src/graph_store/ddl.rs gives its label.

use crate::graph_store::cypher_str;
use crate::parser;

/// Builds the full property list for a node, mapping ExtractedNode fields
/// to the schema columns that `node_table_ddl` of src/graph_store/ddl.rs defines.
///
/// source: Spike B' BUG #5 fix — `language` is appended for every
/// symbol-bearing label (anything that isn't File / Directory) so consumers
/// can filter by language without re-parsing.
pub(super) fn build_node_properties(
    node: &parser::ExtractedNode,
    language: &str,
) -> Vec<(String, String)> {
    let mut props = vec![("id".to_string(), cypher_str(&node.qualified_name))];
    if has_name_col(&node.label) {
        props.push(("name".to_string(), cypher_str(&node.name)));
    }
    if has_qualified_name_col(&node.label) {
        props.push((
            "qualified_name".to_string(),
            cypher_str(&node.qualified_name),
        ));
    }
    if has_line_cols(&node.label) {
        props.push(("start_line".to_string(), node.start_line.to_string()));
        props.push(("end_line".to_string(), node.end_line.to_string()));
    }
    if has_visibility_col(&node.label) {
        props.push(("visibility".to_string(), cypher_str(&node.visibility)));
    }
    append_label_properties(&mut props, node);
    // Issue #353: the gate of a twin item; issue #419: also of a gated Function or
    // Method; '' for every other item.
    if crate::graph_store::CFG_GATE_LABELS.contains(&node.label.as_str()) {
        props.push((
            "cfg_gate".to_string(),
            cypher_str(&find_property(node, "cfg_gate")),
        ));
        props.push(("cfg_active".to_string(), cypher_str("")));
    }
    // Issue #354: 'test' / 'bench' / 'proof', '' for production code. Issue #400:
    // what the callable stands for (`body` unless the parser said otherwise) and
    // its linkage (`internal` for a C `static`, '' otherwise).
    if matches!(node.label.as_str(), "Function" | "Method") {
        for (column, absent) in [("code_context", ""), ("body_kind", "body"), ("linkage", "")] {
            let value = Some(find_property(node, column)).filter(|v| !v.is_empty());
            props.push((
                column.to_string(),
                cypher_str(value.as_deref().unwrap_or(absent)),
            ));
        }
    }
    if has_language_col(&node.label) {
        props.push(("language".to_string(), cypher_str(language)));
    }
    props
}

/// True for every symbol-bearing node label (everything carrying source-code
/// semantics). File and Directory are excluded — they cross language boundaries.
fn has_language_col(label: &str) -> bool {
    matches!(
        label,
        "Function"
            | "Method"
            | "Struct"
            | "Enum"
            | "Variant"
            | "Trait"
            | "Field"
            | "Constant"
            | "TypeAlias"
            | "Import"
            | "CallSite"
    )
}

/// Reads one extra property the parser attached to `node`, or "" when absent.
/// A free function (not a closure) so each per-label helper below can share
/// it without capturing `node` by reference through a closure boundary.
fn find_property(node: &parser::ExtractedNode, key: &str) -> String {
    node.properties
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

/// Maps parser extra properties to schema columns by label.
///
/// One small per-label helper each (Fowler "Extract Function", §4.2): this
/// dispatch table used to inline every label's body directly, which grew the
/// function past the §4.2 cap one property at a time — a size cap that is
/// itself the failure mode this split closes off structurally rather than
/// re-opening at the next property added.
fn append_label_properties(props: &mut Vec<(String, String)>, node: &parser::ExtractedNode) {
    match node.label.as_str() {
        "Function" => {
            append_function_properties(props, node);
            props.push((
                "entry_kind".to_string(),
                cypher_str(&find_property(node, "entry_kind")),
            ));
        }
        "Method" => append_method_properties(props, node),
        // Field and Constant carry the identical single property.
        "Field" | "Constant" => props.push((
            "type_annotation".to_string(),
            cypher_str(&find_property(node, "type_annotation")),
        )),
        "TypeAlias" => props.push((
            "target_type".to_string(),
            cypher_str(&find_property(node, "target_type")),
        )),
        "Struct" | "Enum" | "Trait" => append_bases_and_implements(props, node),
        "Import" => append_import_properties(props, node),
        "CallSite" => append_callsite_properties(props, node),
        _ => {}
    }
}

fn append_function_properties(props: &mut Vec<(String, String)>, node: &parser::ExtractedNode) {
    props.push(("is_async".to_string(), find_property(node, "is_async")));
    let is_unsafe = find_property(node, "is_unsafe") == "true";
    props.push(("is_unsafe".to_string(), is_unsafe.to_string()));
    // source: issue #92 — Uses-edge inputs; "" when the parser set none.
    props.push((
        "return_type".to_string(),
        cypher_str(&find_property(node, "return_type")),
    ));
    props.push((
        "constructed_types".to_string(),
        cypher_str(&find_property(node, "constructed_types")),
    ));
}

fn append_method_properties(props: &mut Vec<(String, String)>, node: &parser::ExtractedNode) {
    append_function_properties(props, node);
    props.push((
        "receiver_type".to_string(),
        cypher_str(&find_property(node, "receiver_type")),
    ));
    props.push((
        "signature".to_owned(),
        cypher_str(&find_property(node, "signature")),
    ));
    props.push((
        "python_import_target".to_owned(),
        cypher_str(&find_property(node, "python_import_target")),
    ));
    props.push((
        "ts_import_target".to_owned(),
        cypher_str(&find_property(node, "ts_import_target")),
    ));
    props.push((
        "http_contract_key".to_owned(),
        cypher_str(&find_property(node, "http_contract_key")),
    ));
    // source: implements fix — trait_name set by the parser on methods
    // inside `impl Trait for Type` blocks; resolve_implements reads it.
    props.push((
        "trait_name".to_string(),
        cypher_str(&find_property(node, "trait_name")),
    ));
}

/// source: Spike B' BUG #9 — bases CSV emitted by parser/python.rs for
/// class/struct/trait/enum nodes; consumed by resolver.resolve_extends.
/// implements fix — `implements` CSV (derived/declared trait names) is the
/// parallel column consumed by resolver.resolve_implements.
fn append_bases_and_implements(props: &mut Vec<(String, String)>, node: &parser::ExtractedNode) {
    props.push((
        "java_owner".to_owned(),
        cypher_str(&find_property(node, "java_owner")),
    ));
    props.push((
        "signature".to_owned(),
        cypher_str(&find_property(node, "signature")),
    ));
    props.push((
        "bases".to_string(),
        cypher_str(&find_property(node, "bases")),
    ));
    props.push((
        "implements".to_string(),
        cypher_str(&find_property(node, "implements")),
    ));
}

fn append_import_properties(props: &mut Vec<(String, String)>, node: &parser::ExtractedNode) {
    props.push(("path".to_string(), cypher_str(&find_property(node, "path"))));
    props.push((
        "alias".to_string(),
        cypher_str(&find_property(node, "alias")),
    ));
    props.push(("is_glob".to_string(), find_property(node, "is_glob")));
    // §10.1 span for the import statement; §10.4 is_resolved starts false
    // and is flipped by the resolver's resolve pass.
    props.push(("start_line".to_string(), node.start_line.to_string()));
    props.push(("end_line".to_string(), node.end_line.to_string()));
    props.push(("is_resolved".to_string(), "false".to_string()));
}

fn append_callsite_properties(props: &mut Vec<(String, String)>, node: &parser::ExtractedNode) {
    props.push((
        "callee_name".to_string(),
        cypher_str(&find_property(node, "callee_name")),
    ));
    props.push(("line".to_string(), node.start_line.to_string()));
    // source: LSP 3.17 Base Protocol §Text Documents — positions are
    // 0-based. Every parser spec now emits the call node's raw tree-sitter
    // 0-based column as the `lsp_col` property (the qualified_name's own
    // embedded column is 1-based in most specs, used only for id
    // uniqueness — see call_site()/call_entry() in src/parser/spec/*.rs).
    // Falls back to 0 only if a parser spec omitted the property, which is
    // a parser bug to fix at the source, not a legitimate "column 0" call
    // site.
    let lsp_col = find_property(node, "lsp_col").parse::<u64>().unwrap_or(0);
    props.push(("col".to_string(), lsp_col.to_string()));
    // §10.4 is_resolved starts false; the resolver flips it to true when it
    // emits the resolved Calls edge for this site.
    props.push(("is_resolved".to_string(), "false".to_string()));
    // Issue #284 (lot 5): freshly indexed sites carry no attribution yet —
    // '' is the column's own DEFAULT (ensure_node_column backfills existing
    // rows with it too). The resolution passes write the reason of every site
    // they leave open (issue #393, `graph_store::callsite_reasons`).
    props.push(("unresolved_reason".to_string(), cypher_str("")));
    // Parser-set strings, '' when the spec never sets them:
    // - receiver_hint (issue #283, lot 6, palier 3): the single-typed local
    //   receiver the Rust spec found; the palier-3 gate treats "" as no hint;
    // - macro_arg_shape (issue #339): the `vec!` argument shape;
    // - receiver_hint_via (issues #348 and #349): how the hint was derived;
    // - callee_shape (issue #401): `direct`/`member`/`indirect`, C and C++.
    for key in [
        "receiver_hint",
        "macro_arg_shape",
        "receiver_hint_via",
        "callee_shape",
        "http_contract_key",
    ] {
        props.push((key.to_string(), cypher_str(&find_property(node, key))));
    }
}

// Schema awareness — source: `node_table_ddl` of src/graph_store/ddl.rs.
// Each function returns true iff the label's CREATE NODE TABLE includes that column.

fn has_name_col(label: &str) -> bool {
    // All node tables have `name` EXCEPT Import (path/alias only).
    // CallSite stores callee_name via properties, not via 'name' column.
    !matches!(label, "Import" | "CallSite")
}

fn has_qualified_name_col(label: &str) -> bool {
    matches!(
        label,
        "Module"
            | "Function"
            | "Method"
            | "Struct"
            | "Enum"
            | "Variant"
            | "Trait"
            | "Constant"
            | "TypeAlias"
    )
}

fn has_line_cols(label: &str) -> bool {
    // source: stages/stage-3.md §10.1 — every symbol carries its span. Variant,
    // Field, Constant and TypeAlias now have span columns too (Import keeps its
    // span via append_label_properties, alongside path/alias). CallSite records
    // position via its own line/col columns, not start_line/end_line.
    matches!(
        label,
        "Function"
            | "Method"
            | "Struct"
            | "Enum"
            | "Trait"
            | "Variant"
            | "Field"
            | "Constant"
            | "TypeAlias"
    )
}

fn has_visibility_col(label: &str) -> bool {
    matches!(
        label,
        "Function" | "Method" | "Struct" | "Enum" | "Trait" | "Field"
    )
}

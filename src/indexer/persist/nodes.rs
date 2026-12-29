// indexer::persist::nodes — node insertion from parsed results: every node of a file goes to the batch once, with the
// labels that its qualified name has. `public_api` says which nodes of a dependency are kept, and `node_columns` gives
// the row of each.

use super::node_columns::build_node_properties;
use super::public_api::keep_under_public_api;
use super::SymbolBatch;
use crate::parser;

pub(super) fn accumulate_parsed_nodes(
    batch: &mut SymbolBatch,
    nodes: &[parser::ExtractedNode],
    label_by_qn: &mut std::collections::HashMap<String, std::collections::HashSet<String>>,
    seen_node_ids: &mut std::collections::HashSet<(String, String)>,
    language: &str,
    restrict_to_public_api: bool,
) {
    // Accumulate into the cross-file batch (flushed in large bulk calls).
    // source: Fermi audit — per-row CREATE was ~100x slower than batched;
    // the April 2026 scalability audit further found per-FILE batching still
    // dominated indexing time, so accumulation now spans files.
    //
    // Defensive dedup: parsers should produce unique ids per node OF THE SAME
    // LABEL, but a bug there would abort the whole bulk flush (LadybugDB
    // rejects duplicate primary keys atomically), taking down every file in
    // the batch, not one. The id set is global to the run, so cross-file
    // collisions are caught too.
    //
    // Keyed on (label, qualified_name), not qualified_name alone: distinct
    // labels are separate tables in the graph schema (NODE_FIELD vs
    // NODE_METHOD, etc.), so a Field and a Method sharing the same
    // qualified_name string (e.g. a `len` field and a `len()` method on the
    // same struct) are two real, non-colliding nodes, not a parser bug — a
    // label-blind key silently dropped the second one. source: measured
    // 2026-09-03 on the dy-wcet corpus (get_symbol on `TaskSet::len`
    // returned symbol_not_found; only the Field node existed in the graph,
    // the Method was entirely absent).
    //
    // label_by_qn (below) records EVERY label ever seen for a qualified_name,
    // not just the last one written: Rust's namespace rules let a `mod foo {}`
    // and a `fn foo() {}` legally share one qualified_name (modules live in
    // the type namespace, functions/consts/statics in the value namespace —
    // Rust Reference §Namespaces), and `resolve_defines_table`'s to-candidate
    // list accepts both "Module" and "Function". A single-label map silently
    // kept whichever label was written last, mis-routing the OTHER structural
    // edge into the wrong (but schema-valid) rel table. source: verified
    // 2026-09-03 by parsing `mod foo { pub fn inner() {} }\nfn foo() {}`
    // through parser::parse_file(RUST_SPEC) — it emits one Module node and
    // one Function node both at qualified_name "src/lib.rs::foo", plus two
    // structurally-identical `Defines` refs (same from_qn, same to_qn) from
    // "src/lib.rs" to "src/lib.rs::foo". See indexer::persist::edges::
    // lookup_label_among for how the multi-label read side handles this.
    //
    // Enum qualified-names dropped by the PublicApi filter within THIS file's
    // node list. A Variant's own `visibility` is always "" — parsers never
    // declare it independently (source: `emit_variants` in src/parser/spec/walkers/rust_types.rs) —
    // so a Variant is kept iff its parent Enum was kept. Scoped per-file
    // because `nodes` is one file's ExtractedNode list and parsers always
    // emit an Enum before its Variants within it.
    let mut dropped_enums: std::collections::HashSet<&str> = std::collections::HashSet::new();

    for node in nodes {
        if restrict_to_public_api && !keep_under_public_api(node, language, &mut dropped_enums) {
            continue;
        }
        if !seen_node_ids.insert((node.label.clone(), node.qualified_name.clone())) {
            eprintln!(
                "indexer: dropped duplicate-id {} node '{}'",
                node.label, node.qualified_name
            );
            continue;
        }
        label_by_qn
            .entry(node.qualified_name.clone())
            .or_default()
            .insert(node.label.clone());
        let props = build_node_properties(node, language);
        batch.push_node(&node.label, props);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a minimal ExtractedNode for dedup testing — only `label` and
    /// `qualified_name` matter to `accumulate_parsed_nodes`'s dedup key.
    fn node(label: &str, qualified_name: &str) -> parser::ExtractedNode {
        parser::ExtractedNode {
            label: label.to_string(),
            name: qualified_name.rsplit("::").next().unwrap_or("").to_string(),
            qualified_name: qualified_name.to_string(),
            start_line: 1,
            end_line: 1,
            visibility: "pub".to_string(),
            properties: Vec::new(),
        }
    }

    /// Regression test for the label-blind dedup bug: a struct field and a
    /// method sharing the identical qualified_name string (e.g. Rust's
    /// `len: usize` field alongside a `pub const fn len(&self)` method) are
    /// two real, distinct nodes stored in separate schema tables (NODE_FIELD
    /// vs NODE_METHOD) — not a parser-produced id collision. Fails on the
    /// pre-fix `HashSet<String>` keyed on qualified_name alone, which drops
    /// the second node regardless of label.
    #[test]
    fn a_field_and_a_method_sharing_a_qualified_name_are_both_kept() {
        let mut batch = SymbolBatch::default();
        let mut label_by_qn = std::collections::HashMap::new();
        let mut seen_node_ids = std::collections::HashSet::new();
        let nodes = vec![
            node("Field", "src/lib.rs::TaskSet::len"),
            node("Method", "src/lib.rs::TaskSet::len"),
        ];

        accumulate_parsed_nodes(
            &mut batch,
            &nodes,
            &mut label_by_qn,
            &mut seen_node_ids,
            "rust",
            false,
        );

        assert_eq!(
            batch.node_row_count, 2,
            "both the Field and the Method node must be kept — they are \
             distinct nodes in separate schema tables, not a duplicate id"
        );
    }

    /// Two nodes of the SAME label colliding on qualified_name is exactly the
    /// parser-bug signal this dedup set is meant to catch — must still drop
    /// the second one, not regress into keeping both.
    #[test]
    fn two_nodes_of_the_same_label_and_qualified_name_drop_the_duplicate() {
        let mut batch = SymbolBatch::default();
        let mut label_by_qn = std::collections::HashMap::new();
        let mut seen_node_ids = std::collections::HashSet::new();
        let nodes = vec![
            node("Method", "src/lib.rs::TaskSet::len"),
            node("Method", "src/lib.rs::TaskSet::len"),
        ];

        accumulate_parsed_nodes(
            &mut batch,
            &nodes,
            &mut label_by_qn,
            &mut seen_node_ids,
            "rust",
            false,
        );

        assert_eq!(
            batch.node_row_count, 1,
            "a genuine same-label id collision must still drop the duplicate"
        );
    }
}

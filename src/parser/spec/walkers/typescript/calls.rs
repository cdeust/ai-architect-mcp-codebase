// parser::spec::walkers::typescript::calls — the call-site walk of the TypeScript walker, over the body of a function,
// of a method or of a value.

use tree_sitter::Node;

use super::super::super::lang_spec::LangSpec;
use super::super::{kind_in, WalkCtx};
use crate::parser::{ExtractedNode, ExtractedRef, Language, LABEL_CALL_SITE};

/// Scans `root` for `call_expression` nodes (stack DFS), emitting per accepted
/// call a `CallSite` node plus TWO refs: `Defines`(caller → call-site QN) and
/// the callee edge from `call_entry` (`Calls`(caller → callee tail)). The
/// callee decision and shaping come from `TsConventions`.
pub(super) fn ts_walk_calls(spec: &LangSpec, ctx: &mut WalkCtx, root: Node, caller_qn: &str) {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if kind_in(spec.call_node_kinds, n.kind()) {
            if let Some(callee) = spec.conventions.call_callee(ctx.source, n) {
                let mut entry = spec
                    .conventions
                    .call_entry(ctx.source, n, caller_qn, &callee, 0);
                // `const w = new Worker(); w.run()`: the receiver's type when
                // the enclosing function proves it (issue #444).
                let hint = ctx
                    .ts_receivers
                    .constructed_receiver_properties(ctx.source, n);
                let imported = hint.iter().any(|(key, value)| {
                    key == "receiver_hint_via"
                        && value == crate::graph_store::RECEIVER_HINT_VIA_TS_DIRECT_IMPORT
                });
                if !imported
                    || caller_qn
                        .split("::")
                        .next()
                        .is_some_and(|file| Language::has_extension(file, "ts"))
                {
                    entry.properties.extend(hint);
                }
                if Language::has_extension(ctx.file_path, "ts") {
                    if let Some(key) =
                        ctx.http_contracts
                            .angular(ctx.source, n, &mut ctx.ts_receivers)
                    {
                        entry.properties.push(("http_contract_key".to_owned(), key));
                    }
                }
                ctx.nodes.push(ExtractedNode {
                    label: LABEL_CALL_SITE.to_string(),
                    name: entry.name,
                    qualified_name: entry.qualified_name.clone(),
                    start_line: entry.start_line,
                    end_line: entry.end_line,
                    visibility: entry.visibility,
                    properties: entry
                        .properties
                        .into_iter()
                        .chain(ctx.ts_receivers.field_chain_properties(ctx.source, n))
                        .collect(),
                });
                ctx.refs.push(ExtractedRef {
                    kind: "Defines".to_string(),
                    from_qualified_name: caller_qn.to_string(),
                    to_qualified_name: entry.qualified_name,
                });
                ctx.refs.push(ExtractedRef {
                    kind: entry.ref_kind.to_string(),
                    from_qualified_name: caller_qn.to_string(),
                    to_qualified_name: entry.ref_to,
                });
            }
        }
        let mut cursor = n.walk();
        for c in n.children(&mut cursor) {
            stack.push(c);
        }
    }
}

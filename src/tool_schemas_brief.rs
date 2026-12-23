//! `build_codebase_brief` tool schema: bounded, deterministic codebase brief
//! (`ai-architect.codebase-brief/1`) for downstream specification and planning
//! stages (`capture-intent`, `plan:spec`).

use serde_json::{json, Value};

pub(super) fn build_codebase_brief_schema() -> Value {
    json!({
        "name": "build_codebase_brief",
        "description": "Build a bounded, deterministic codebase brief (schema ai-architect.codebase-brief/1) from a resolved and clustered graph for downstream intent/spec planning. Pure read-only synthesis: returns inventory counts, top communities, processes, god nodes (with Tukey's far-out fence), optional intent-grounded symbols (separating verified verbatim/exact matches from lexical candidates, plus impacted communities, impacted processes, and FILE_CHANGES_WITH temporal coupling partners), and mandatory epistemic_gaps (parse-incomplete files, unresolved call-site counts and samples, pruned directories, unextracted extensions, warnings). The only bound of its lists is the byte budget of the caller (max_bytes, default 32768): when the whole brief is longer, each list gets a max-min fair share, every *_total and *_count stays exact, and truncated is true. For the rest of a list that is shorter than its total: a larger max_bytes, export_wiki_skeleton (communities, processes and god nodes, each page whole: here a page shows 8 of its symbols, files and neighbour communities), query_graph with graph=\"missed\" (parse-incomplete files, pruned directories, unextracted extensions) or with SKIP and LIMIT (call sites, FILE_CHANGES_WITH), and prepare_prd_input (matched and candidate symbols). Returns brief_bytes and brief_sha256 over the canonical compact JSON so callers can cryptographically seal the brief alongside commit_sha. Requires index_coverage.json beside the graph (missing coverage is an error, never silently empty). No disk writes, no network call, no model client, no subprocess.",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory (created by index_codebase or analyze_codebase, resolved by resolve_graph, clustered by cluster_graph). Must have index_coverage.json in its parent directory."
                },
                "intent": {
                    "type": "string",
                    "description": "Optional free-text feature or change description. When provided, runs verbatim/exact-name and lexical symbol matching to populate the brief's focus section (matched_symbols, candidate_symbols, impacted_communities, impacted_processes, cochange_partners)."
                },
                "commit_sha": {
                    "type": "string",
                    "description": "Optional ASCII hex git commit SHA to record in brief.provenance.commit_sha. When omitted, falls back to meta.json beside the graph if present and valid hex."
                },
                "max_bytes": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Maximum UTF-8 byte size for the canonical serialized brief JSON (default 32768). Any budget that holds the counts is honoured; a smaller one is refused with the least that holds them."
                }
            }
        }
    })
}

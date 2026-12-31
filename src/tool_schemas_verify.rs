//! `verify_codebase_changes` tool schema: unified two-snapshot verification
//! and deterministic simplification gate (`ai-architect.codebase-verify/1`).

use serde_json::{json, Value};

pub(super) fn verify_codebase_changes_schema() -> Value {
    json!({
        "name": "verify_codebase_changes",
        "description": "Run a unified, deterministic, zero-LLM verification and simplification pass over two graph snapshots (before_graph_path..after_graph_path) and the corresponding codebase_path (schema ai-architect.codebase-verify/1). Consolidates: (1) semantic_diff (dangling references, new multi-node cycles, unresolved delta, regression score), (2) security_gates S1..S5 on changed symbols, (3) tree-sitter AST cyclomatic/cognitive complexity, nesting depth, and function line counts across the 11 languages that have a grammar (not COBOL), (4) normalized structural AST clone detection across touched files, (5) newly added unreferenced private symbol detection guarded by language visibility, entrypoints, trait impls, and open unresolved CallSites, (6) god-node delta, and (7) optional anchored doc_claims checks. Provide either 'diff' or ('base_ref', 'head_ref') for complete change scope; omitting both inspects added and graph-modified symbols and fails closed to 'block' (change_scope_complete: false) rather than returning 'pass'. Emits one canonical verdict: 'block', 'simplify_recommended', or 'pass', along with verify_sha256 over the canonical compact JSON. Pure read-only: opens both graphs via cached read handles and writes no files.",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["before_graph_path", "after_graph_path", "codebase_path"],
            "additionalProperties": false,
            "properties": {
                "before_graph_path": {
                    "type": "string",
                    "description": "Path to the base snapshot graph directory (pre-change)."
                },
                "after_graph_path": {
                    "type": "string",
                    "description": "Path to the head snapshot graph directory (post-change)."
                },
                "codebase_path": {
                    "type": "string",
                    "description": "Path to the repository checkout matching after_graph_path (read-only)."
                },
                "diff": {
                    "type": "string",
                    "description": "Optional raw unified diff text identifying touched files and modified symbols."
                },
                "base_ref": {
                    "type": "string",
                    "description": "Optional git base ref (paired with head_ref) to map changed lines onto base/head graph snapshots."
                },
                "head_ref": {
                    "type": "string",
                    "description": "Optional git head ref (paired with base_ref) to map changed lines onto base/head graph snapshots."
                },
                "thresholds": {
                    "type": "object",
                    "additionalProperties": false,
                    "description": "Optional simplification policy thresholds overriding defaults.",
                    "properties": {
                        "max_cyclomatic": { "type": "integer", "minimum": 1 },
                        "max_cognitive": { "type": "integer", "minimum": 1 },
                        "max_nesting_depth": { "type": "integer", "minimum": 1 },
                        "max_function_lines": { "type": "integer", "minimum": 5 },
                        "min_clone_nodes": { "type": "integer", "minimum": 10 },
                        "max_god_nodes_added": { "type": "integer", "minimum": 0 },
                        "max_dead_symbols_added": { "type": "integer", "minimum": 0 }
                    }
                },
                "doc_claims": {
                    "type": "array",
                    "description": "Optional anchored documentation claims checked against after_graph_path and codebase_path.",
                    "items": {
                        "type": "object",
                        "required": ["text", "file", "line", "kind", "subject"],
                        "additionalProperties": false,
                        "properties": {
                            "id": { "type": "string" },
                            "text": { "type": "string" },
                            "file": { "type": "string" },
                            "line": { "type": "integer", "minimum": 1 },
                            "kind": { "type": "string" },
                            "subject": { "type": "string" },
                            "expected": { "type": "string" }
                        }
                    }
                }
            }
        }
    })
}

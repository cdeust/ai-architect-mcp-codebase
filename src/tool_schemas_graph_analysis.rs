//! Graph analysis tool schemas (stages 3b-v2 and 3d-3e): `get_impact`,
//! `search_codebase`, `get_context`, `lsp_resolve`, `detect_changes`.
//!
//! Split out of `tool_schemas.rs` (issue #289) to bring that file under
//! §4.1's 500-line cap. Pure code move, following the pattern established by
//! `tool_schemas_index_codebase.rs` / `tool_schemas_analyze_codebase.rs`.

use super::shared_params::{detail_param, format_param};
use serde_json::{json, Value};

pub(super) fn get_impact_schema() -> Value {
    json!({
        "name": "get_impact",
        "description": "Stage 3c — Reverse-dependency blast radius for a symbol. USE THIS INSTEAD OF grepping a name across the repo to find who depends on it: it returns callers (reverse Calls), importers (reverse Imports), users (reverse Uses; on a Struct they include the functions that construct it, issue #356), and implementors (reverse Implements), each a re-queryable {id, qualified_name, label, confidence} handle you traverse further via get_symbol/get_context/query_graph — plus the communities and processes affected. Cursor: 'offset' walks EVERY list as one sequence, in the order of 'paged_lists' (callers first), so a page holds the next entries of whichever lists it reaches; re-call with offset=next_offset until it is absent to read them all. Each '<list>_total', 'dependents_total' and 'total_count' count the full lists. TOKEN SURFACE (issue #56): detail='ids' → bare qualified names across all four sections; format='tabular' → rows-as-arrays under one 'columns' header. TEMPORAL (issue #58): 'cochange_partners' lists the files that historically change WITH this symbol's file (FILE_CHANGES_WITH, strongest coupling first) — impact candidates the static call graph cannot see (the architect agent's churning-pairs signal). EPISTEMIC HONESTY: 'epistemic'='lower-bound' when the target is reached via dynamic dispatch or heuristically-resolved edges, or a file reads its name as a value (a callback, a table, reflection) — real impact may exceed what is shown; 'epistemic_reasons' names the carriers. It is 'no-known-gap' otherwise: the server saw nothing that hides a caller, which is no promise that there is none. 'completeness_probability' (ADR-0072) says how often an answer with this label was right when a compiler judged it: 'value', 'at_least_95' (the lower bound at 95 %), 'right' of 'judged' answers, over how many 'projects'. 'value' is null, with a 'reason', where no compiler judged such answers: every language but Java, and a target that is no method. 'exact' is a measured rate, not a proof: docs/limits.md of this server gives the rate for methods of Java, counted against a compiler (ADR-0067). 'unresolved_callsites_naming_target' (issue #283) is the structured count of unresolved CallSite nodes that name this target by its bare identifier but were never linked to a Calls edge — it is what tells an empty 'callers' list apart from a symbol with real callers the resolver failed to bind (e.g. Rust receiver calls without rust-analyzer); 'next_steps' carries a matching lsp_resolve/query_graph hint whenever this is >0 and 'callers' is empty. 'unresolved_callsites' (issue #445) names those sites — {id, file, line, callee_name, reason}, or 'file:line' under detail='ids', or [id, file, line, callee_name, reason] rows under format='tabular' (header in 'unresolved_callsites_columns'), by file then line ('unresolved_callsites_truncated'=true when this page lists fewer than are counted; on a graph without recorded reasons each carries 'not_recorded') — so you can read the callers the resolver could not bind; 'callers_completeness' is 'no_known_gap', 'none_found' (lower-bound, no caller resolved here or in sibling graphs) or 'found_more_may_exist' (lower-bound, some callers found), read from the final 'epistemic', which alone does not distinguish the last two. 'unresolved_callsites_by_reason' (issue #393) splits that count by the reason each site carries (see index_status). 'unresolved_callsites_excluded_other_owner' (issue #392) counts the open call sites with the target's bare name that are NOT in that count because their path or receiver hint names another type (`Vec::new`, `io::BufWriter::new` for `TaskSet::new`); it applies to a Rust method of a struct or enum of the repository, and a site whose receiver is unknown stays counted. 'unresolved_callsites_outside_targets' (issue #284) is the subset of that count attributed to files the LSP pass proved sit outside every compiled Cargo target (a Kani proof harness is the common case) — unresolvable by the language server no matter how many times lsp_resolve runs; when >0, whatever 'callers' holds, the epistemic_reasons prose names the file(s) and next_steps carries an entry that names them and hands out the read-only query_graph statement listing those sites (issue #318), so a caller does not waste a retry on them. STALENESS (fleet-watch#112): the response's 'graph_freshness' object ('state': fresh|stale|unknown, plus dirty_files/checked_files/commits_behind/commits_ahead) tells you whether the working tree has moved since this graph was indexed — in EITHER direction: 'commits_ahead' > 0 means HEAD sits BEHIND the indexed commit (a checkout to an older revision), which makes the graph just as stale as a forward move. It rides on every response this tool returns, its not-found and error envelopes included — there it is what separates 'this does not exist' from 'this graph predates it'. Distinct key from index_codebase's string-valued 'graph_state'; do not type the two as one field — a 'stale' state means treat this blast radius as a lower-confidence snapshot. Prereqs: a resolved graph (cluster_graph adds the community/process fields). TWINS (issue #353): a Rust item that exists twice under mutually exclusive #[cfg] gates is two nodes (`<qualified_name>#cfg(<gate>)`). The bare name resolves to the one twin the default build compiles ('cfg_active'='active'), and lists the twins when it does not decide exactly one; the answer for a twin carries 'cfg_gate', 'cfg_active', 'cfg_twins' (every twin with its gate and state) and 'unresolved_callsites_cfg_twins' (call sites naming the item that were left open because no twin is shown compiled), and is never 'no-known-gap'. CONTEXT (issue #354): each caller carries 'context' (production / test / bench / example / proof / unknown, from its own attributes and #[cfg(test)] and from the Cargo target that reaches its file); 'callers_by_context' counts them, 'callers_production_total' is the callers not proven non-production (unknown counts as production), 'dependents_production_total' likewise for all dependents, and 'code_context_basis' says where that comes from (cargo+source, source_only, absent: a graph from before this needs a full reindex). 'callers_total' and 'dependents_total' still count everyone.",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path", "qualified_name"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory."
                },
                "qualified_name": {
                    "type": "string",
                    "description": "The qualified name of the symbol to analyze (e.g., 'src/main.rs::handle_tool_call')."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Number of ENTRIES to skip before filling the byte budget (cursor pagination), counted over all the lists in the order of 'paged_lists', each in a stable total order; page through every entry via next_offset."
                },
                "detail": detail_param(),
                "format": format_param(),
                "sibling_graphs": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional cross-repo bridge: paths to sibling repo graph directories. Adds a foreign_callers section — callers of this symbol that live in OTHER repos, repo-tagged and kept separate from the local callers (and from dependents_total) so blast radius distinguishes local from cross-repo impact. Foreign callers are name-matched without a shared linker (confidence 0.50) and make the blast radius a lower bound. So does a graph that cannot be read, named in sibling_graphs_skipped. Omit for single-repo impact."
                }
            }
        }
    })
}

pub(super) fn search_codebase_schema() -> Value {
    json!({
        "name": "search_codebase",
        "description": "Stage 3d — Ranked keyword search over the code graph. USE THIS INSTEAD OF grep/ripgrep when you know a name or concept but not the exact qualified name: it ranks symbols by hybrid lexical+structural relevance and returns structural context grep cannot — kind, file path, community, process participation, score. Response: 'results' (ranked, cursor-paged), 'total_count', 'by_process' (results grouped by execution flow), and 'next_offset' when more remain — page by re-calling with offset=next_offset until it is absent (stable order: score desc, then qualified_name). TOKEN SURFACE (issue #56): detail='ids' returns only qualified names for a cheap wide sweep before drilling in; format='tabular' streams rows as arrays under a one-line 'columns' header. Narrow with label_filter (Function/Method/Struct/…). COVERAGE CAVEAT (issue #57): a symbol absent from results may simply be UNINDEXED — the graph can be parse-incomplete; if a negative result matters, check index_status / query_graph(graph=\"missed\") and grep the flagged files. ZERO RESULTS (issue #447): when total_count is 0 the response adds 'no_extraction' {status, count, by_extension, extensions_omitted, note}: the files no symbol was extracted from (no language parser handles the extension and the IaC pass drew no node from them, e.g. PHP, C#, Lua), so the note 'no extraction for N files in this repository' means the name may live in one of them — grep them; status 'not_recorded' (no coverage record, an older one, or a language-filtered index) means the count is unknown, NOT zero. DOC CONTENT (fleet-watch#112): also searches the full text of markdown/plain-text/similar doc files (label 'File' in results, kind of hit rather than a symbol) — so a query whose only evidence lives in README/skill/doc prose still returns something, not just code symbols. Built by analyze_codebase's search-index phase; a graph built without it (bare index_codebase/resolve_graph/cluster_graph) falls back to substring search over symbols only. DOC RECALL IS LEXICAL ONLY: doc bodies are indexed by BM25 but NOT by the semantic vector half, so a doc is found by words it actually contains — a query that matches it in meaning but shares no term with it will not surface it, even though a symbol can be found that way STALENESS (fleet-watch#112): the response's 'graph_freshness' object ('state': fresh|stale|unknown, plus dirty_files/checked_files/commits_behind/commits_ahead) tells you whether the working tree has moved since this graph was indexed — in EITHER direction: 'commits_ahead' > 0 means HEAD sits BEHIND the indexed commit (a checkout to an older revision), which makes the graph just as stale as a forward move. It rides on every response this tool returns, its not-found and error envelopes included — there it is what separates 'this does not exist' from 'this graph predates it'. Distinct key from index_codebase's string-valued 'graph_state'; do not type the two as one field. Prereqs: index_codebase + resolve_graph + cluster_graph (or analyze_codebase for all-in-one).",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path", "query"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory."
                },
                "query": {
                    "type": "string",
                    "description": "Search query — one or more keywords (e.g., 'handle_tool', 'GraphStore', 'search result')."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 20,
                    "description": "Maximum number of ranked candidate results to consider. Bounds the universe the cursor pages within."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Number of ranked results to skip before filling the byte budget (cursor pagination). Results are in a stable total order: descending score, then ascending qualified_name. Page through them via next_offset until it is absent."
                },
                "label_filter": {
                    "type": "string",
                    "enum": ["Function", "Method", "Struct", "Enum", "Trait", "Module", "Constant", "TypeAlias", "File"],
                    "description": "Optional: only return symbols of this kind. 'File' (fleet-watch#112) restricts to doc/prose content hits — markdown, plain text, and similar files the parser does not turn into symbols — rather than code. 'File' REQUIRES the search index built by analyze_codebase: doc text lives only in that index, never in the graph, so on a graph built without it this value is refused with an explanatory error rather than returning an empty result you could mistake for 'no doc matched'."
                },
                "detail": detail_param(),
                "format": format_param(),
                "sibling_graphs": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional cross-repo bridge: paths to sibling repo graph directories. Federates the query across them and returns a repo-tagged foreign_results section, kept separate from the primary cursored results so local pagination stays exact. One that cannot be read is named in sibling_graphs_skipped. Omit for single-repo search."
                }
            }
        }
    })
}

pub(super) fn get_context_schema() -> Value {
    json!({
        "name": "get_context",
        "description": "Stage 3d — 360° symbol view: the symbol plus ALL its relationships grouped and labeled by kind — imports / imported-by, calls / called-by, implements / implemented-by, community membership, process participation. USE THIS INSTEAD OF reading a file and manually tracing what a symbol touches; it is the richest single-symbol tool (get_symbol returns raw edges, this groups them). Ideal for PRD generation, review prep, and understanding a symbol before changing it. Input: a qualified name ('file_path::symbol_name'); run search_codebase first if you only have a keyword, or get_impact for the reverse-dependency blast radius. COVERAGE CAVEAT (issue #57): grouped relationships are only as complete as the graph — a caller in a parse-incomplete file will be absent; verify negatives with index_status or query_graph(graph=\"missed\").",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path", "qualified_name"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory."
                },
                "qualified_name": {
                    "type": "string",
                    "description": "The qualified name of the symbol (e.g., 'src/main.rs::handle_tool_call')."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Number of ENTRIES to skip before filling the byte budget (cursor pagination), counted over all the lists in the order of 'paged_lists'; page through every entry via next_offset."
                }
            }
        }
    })
}

pub(super) fn lsp_resolve_schema() -> Value {
    json!({
        "name": "lsp_resolve",
        "description": "Stage 3b-v2 — LSP-enhanced resolution. Queries a Language Server Protocol server (rust-analyzer, pyright, typescript-language-server) to resolve method calls on inferred types that the static resolver cannot handle. Runs AFTER resolve_graph. Requires the LSP server to be installed; gracefully fails if not found. Issue #282: if the target sits under a parent workspace that does not list it as a member (or another condition the server reports as `health: \"error\"`), the phase fails loudly as an `lsp_workspace_load_failed` error instead of silently answering every request `[]`. On success, the response's `state` distinguishes `completed` (at least one site resolved, or nothing needed resolving) from `completed_unresolved` (the pass ran but resolved nothing); `server_health` carries the language server's own last-reported health. `outside_targets_count` (issue #284) is sites the pass proved sit outside every compiled Cargo target (see `query_graph(graph=\"missed\").coverage.outside_build_targets`) and therefore never got a `textDocument/definition` request — counted separately from `failed_count` (a real negative answer) and `skipped_count` (no answer came; `skipped_by_reason` splits it into no_answer, file_not_opened and not_asked, the last one for the sites left when the server let two requests in a row expire); beside at least one resolved site it does not flip `state`, but when no site resolved and every one is outside targets `state` is `completed_unresolved` (issue #315). `macro_sites_count` (issue #339) is the macro-invocation sites (`write!`, `vec!`, `panic!`, ...) still unresolved after the static phase: they are never sent to the server, whose answer is the macro's own definition, and they sit outside the partition above. A macro that calls nothing (`matches!`, `include_str!`, issue #345) is not in it: it is not a call, and `resolve_graph` reports those sites as `no_call_macro_sites`. `unlinked_file_check` (issue #292) reports rust-analyzer's own `unlinked-file` verdict for each file the pass opened, beside the cargo attribution (`cargo_attribution`, and `linked_despite_outside_build_targets` for the opposite disagreement); `pull_supported: false` means the server offered no pull diagnostics and nothing was checked. The lists are samples with their counts. Unlinked files are merged into the graph's coverage sidecar as `unlinked_file`, and a contradicted file there says so in its reason, so query_graph(graph=\"missed\") lists them all (`coverage_merge`: merged | nothing_to_merge | unavailable when no sidecar exists). DURABILITY (issue #352): before answering, the call closes its own graph handle, reopens the graph and counts the lsp-definition rows again; persisted.lsp_rows is that durable count, and the call fails with lsp_rows_not_durable when it differs from what the pass wrote, so a completed answer always means the rows are there for the next reader. REASONS (issue #393): 'failed_by_reason' splits failed_count by what the answer lacked (no_definition, external_definition, no_node_at_definition, name_mismatch, no_rel_table, compiled_out_twin, write_failed, error); 'open_by_reason' counts every call site still open after the pass by the reason recorded on it (see index_status); a site answered with a definition outside the analyzed root is recorded external_callee (detail lsp_definition) when its static reason named a resolver gap.",
        "annotations": { "destructiveHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path", "codebase_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory (created by index_codebase)."
                },
                "codebase_path": {
                    "type": "string",
                    "description": "Absolute path to the codebase root."
                },
                "language": {
                    "type": "string",
                    "enum": ["auto", "rust", "python", "typescript", "java", "kotlin", "swift", "objc", "c", "cpp", "go", "ruby"],
                    "default": "auto",
                    "description": "Language for LSP server selection. 'auto' detects from file extensions."
                },
                "lsp_command": {
                    "type": "string",
                    "description": "Override the LSP server command. Default: auto-detect (rust-analyzer, pyright, typescript-language-server)."
                },
                "timeout_ms": {
                    "type": "integer",
                    "default": 30000,
                    "description": "How long the server may take for one answer, and stay silent while it loads the workspace. It finds a server that hangs: every unresolved site is asked about, whatever their number."
                }
            }
        }
    })
}

pub(super) fn detect_changes_schema() -> Value {
    json!({
        "name": "detect_changes",
        "description": "Stage 3e — Git-diff impact analysis: maps changed lines to the affected symbols, communities, and processes, so you see a diff's blast radius without reading it line by line. USE THIS INSTEAD OF eyeballing a diff to guess what a change touches. Input: either raw unified-diff text, or base_ref/head_ref to run git diff internally. Returns affected symbols with change type (added/modified/deleted), community and process membership, and one heuristic risk score (0.0–1.0) for the diff. `epistemic` is `lower-bound`, with `epistemic_reasons`, when a changed line of a modified or added file (or a pure removal), other than a blank-only one, lies in no indexed symbol, a changed path has no indexed File, the query loading the changed files' symbols failed, part of a file's diff could not be read (malformed, truncated, out-of-place headers, several commits), a section is binary, a file is renamed with no content hunk, `diff -r` lists a file as `Only in` or `Files … differ`, the diff text holds no readable section, an added or deleted file holds no indexed symbol, or a changed symbol's impact is itself a lower bound (dynamic dispatch, heuristic edges, unresolved call sites); otherwise `no-known-gap`. Cursor: 'offset' walks the lists (symbols, the base snapshot's symbols, communities, processes, epistemic_reasons) as one sequence, in the order of 'paged_lists'; re-call with offset=next_offset until it is absent to read them all. `*_count` is the full total of a list and `*_truncated` says this page does not hold all of it. TWO SNAPSHOTS (issue #319): with base_graph_path (a graph indexed at base_ref) beside graph_path (indexed at head_ref), the response adds 'base_snapshot' {graph_path, symbols_affected, symbols_affected_count, symbols_affected_truncated, epistemic}: the base snapshot's symbols that the change deletes (a deleted file) or whose lines it removes or rewrites, read from the reversed diff against the base graph; a deleted file is then no head-side gap. In this mode a changed symbol that the other graph does not hold (same label and qualified name) is 'added' on the head side and 'deleted' on the base side, not 'modified'; qualified names carry the file path, so every edited symbol of a file renamed with edits is reported that way. A pure removal on one side is the other side's added lines and no gap of its own. Its reasons join 'epistemic_reasons' prefixed 'base snapshot: ', and a lower-bound base side makes the answer one. 'risk_score' and 'mean_dependency_confidence' stay the head graph's. Follow up with get_impact on a high-risk symbol to expand its reverse-dependency blast radius. COVERAGE CAVEAT (issue #57): symbols in parse-incomplete files may be missing from the mapping — verify with index_status when a change lands in a flagged file.",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory (created by index_codebase or analyze_codebase)."
                },
                "diff_text": {
                    "type": "string",
                    "description": "Raw unified diff text. Mutually exclusive with base_ref/head_ref."
                },
                "codebase_path": {
                    "type": "string",
                    "description": "Absolute path to the git repository. Required when using base_ref/head_ref."
                },
                "base_ref": {
                    "type": "string",
                    "default": "HEAD~1",
                    "description": "Git ref for the base (e.g., 'HEAD~1', 'main', a commit hash)."
                },
                "head_ref": {
                    "type": "string",
                    "default": "HEAD",
                    "description": "Git ref for the head (e.g., 'HEAD', a branch name)."
                },
                "base_graph_path": {
                    "type": "string",
                    "description": "Optional graph directory indexed at base_ref (issue #319), with graph_path indexed at head_ref: compares the two snapshots line by line. Needs codebase_path; refused with diff_text. The head side (symbols_affected, risk_score) covers the files the change adds or modifies; the files it deletes, and the lines it removes or rewrites in the files both refs hold, are read against this graph into base_snapshot.symbols_affected (change_type deleted or modified). Each graph is indexed by the caller, for example from a worktree at each ref."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Number of ENTRIES to skip before filling the byte budget (cursor pagination), counted over all the lists in the order of 'paged_lists'; page through every entry via next_offset."
                }
            }
        }
    })
}

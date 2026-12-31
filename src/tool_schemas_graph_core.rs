//! Graph build/query core tool schemas (stages 3a-3c): `ingest_traces`,
//! `index_status`, `query_graph`, `get_symbol`, `resolve_graph`,
//! `cluster_graph`, `get_processes`, `index_history`.
//!
//! Split out of `tool_schemas.rs` (issue #289) to bring that file under
//! §4.1's 500-line cap. Pure code move, following the pattern established by
//! `tool_schemas_index_codebase.rs` / `tool_schemas_analyze_codebase.rs`.

use super::shared_params::{detail_param, format_param};
use serde_json::{json, Value};

pub(super) fn ingest_traces_schema() -> Value {
    json!({
        "name": "ingest_traces",
        "description": "Stage 3 — Fold RUNTIME caller→callee observations (from OTel spans, a profiler, or coverage traces) into the graph (issue #58): static analysis + runtime truth. For each trace it either ANNOTATES the matching static Calls edge with observed_count (the call happened, and static resolution already knew it — now weighted by real traffic), or CREATES an OBSERVED_CALLS edge where static resolution found NO edge (the divergence signal — a call that really happens but the static analyzer missed, e.g. via dynamic dispatch/reflection). Endpoints that are not Function/Method nodes are reported as unresolved. Enterprise uses: dead-code claims backed by production ABSENCE (a symbol with zero observed calls), and hot paths weighted by real traffic. Response: {matched, unmatched_created, unresolved_names} + a sample of the created divergences and unresolved names. Query the results via query_graph: `MATCH ()-[r:OBSERVED_CALLS_Function_Function]->() RETURN r` for divergences, or Calls_* edges' observed_count for weighted hot paths.",
        "annotations": { "destructiveHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path", "traces"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Absolute path to the graph directory (must be indexed + resolved so Calls edges exist to match against)."
                },
                "traces": {
                    "type": "array",
                    "description": "Runtime caller→callee observations. Each item is {caller, callee, count?} where caller/callee are qualified names ('file::symbol', e.g. 'src/main.rs::handle') and count is the observed call frequency (default 1). Repeated pairs are summed.",
                    "items": {
                        "type": "object",
                        "required": ["caller", "callee"],
                        "additionalProperties": false,
                        "properties": {
                            "caller": { "type": "string", "description": "Qualified name of the calling Function/Method." },
                            "callee": { "type": "string", "description": "Qualified name of the called Function/Method." },
                            "count": { "type": "integer", "minimum": 1, "default": 1, "description": "Observed call count (real traffic weight)." }
                        }
                    }
                }
            }
        }
    })
}

pub(super) fn index_status_schema() -> Value {
    json!({
        "name": "index_status",
        "description": "Stage 3a — Report an indexed graph's status and its indexing-COVERAGE (issue #57): node_count, edge_count (relationship rows that state a fact of their own; the per-site call rows are not in it), call_site_target_count (the per-site rows, one per resolved call site and target; issue #338), files indexed, and which files the indexer could NOT fully cover — 'parse_incomplete' (WERE indexed, but tree-sitter left ERROR/MISSING line ranges, so constructs there MAY be missing from the graph — grep those ranges), 'skipped' (not indexed at all: oversized/read-failure/parse-timeout), 'quarantined' (the parser panicked; isolated so it could not kill the index), 'outside_build_targets' (issue #284, Rust only: WAS indexed — declarations are in the graph — but the file sits outside every compiled Cargo target per `cargo metadata --no-deps`, e.g. a Kani proof harness, so calls out of it cannot be resolved by the language server), 'unlinked_file' (issue #292, Rust only, recorded by an LSP pass: rust-analyzer itself reported the file is in no crate of its crate graph), and 'feature_gated' (issue #291, Rust only: WAS indexed, inside a compiled target, but every `mod` declaration reaching it is behind a `#[cfg]` false under the package's default features, so the default build and the language server compile it out; the reason names the gate). 'cargo_attribution' (issue #316) says whether those two Cargo-derived buckets carry information: 'known', 'unknown' (a Cargo.toml exists but `cargo metadata` failed or cargo is not on PATH — empty buckets then mean NOT DETERMINED, and 'detail' names the cause; get_impact never reports exact under it), 'not_applicable' (no root Cargo.toml or no .rs file), or 'not_recorded' (a record older than the field). 'no_extraction' (issue #447) counts, per extension, the files no symbol was extracted from (no language parser handles the extension and the IaC pass drew no node from them: PHP, Scala, Lua, but also .md or .json); a search that finds nothing there is not evidence of absence, so grep them. It is a declared limit, not a gap, and 'not_recorded' means a record older than the field or an index run with a `language` filter. Counts are exact; the lists are samples, and query_graph(graph=\"missed\") lists every entry, page by page. IMPORTANT: absence of a flag is NOT a completeness guarantee — the signal only marks what the indexer can detect. Use before trusting graph completeness on a file; for a structural view of the misses use query_graph(graph=\"missed\"). TWINS (issue #353): 'cfg_twins' counts the Rust items that exist twice under mutually exclusive #[cfg] gates (each twin is a node named `<qualified_name>#cfg(<gate>)`): 'sets', 'members', how many the DEFAULT build profile (default features from cargo metadata) compiles ('active'), compiles out ('inactive') or does not decide ('unknown': kani, test, unix and target options are never decided), and 'unresolved_sites', the call sites left open because no twin is shown compiled. 'coverage.feature_gated.items' counts the twins the default build compiles out and shows a sample, next to 'files' for gated modules; the query `MATCH (n:Function) WHERE n.cfg_active = 'inactive' RETURN n.id ORDER BY n.id` reads them all, label by label. UNRESOLVED CALL SITES (issue #393): 'unresolved_call_sites' counts every open call site by the one reason it carries ('by_reason'): outside_compiled_targets, macro_site, not_a_call (a macro that calls nothing), cfg_twins, external_callee (proven to live in std or a foreign crate), indirect_call (issue #401: a C or C++ call through a function pointer, `(*fp)()` or `table[i]()`, and in C a member call `s->cb()`; the detail is the callee shape), declined_by_scope (a scope rule refused; CallSite.unresolved_detail names it), ambiguous_candidates (the detail is the count), no_receiver_type, not_found (the repository holds the name, not for this call) and unknown_callee; 'by_construction' sums the first six, 'improvable' the last five, and 'reasons_recorded' is false on a graph resolved before the reasons existed, whose open sites read not_recorded.",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Absolute path to the graph directory (the path returned by index_codebase)."
                }
            }
        }
    })
}

pub(super) fn query_graph_schema() -> Value {
    json!({
        "name": "query_graph",
        "description": "Stage 3a — Run a read-only Cypher query against the code graph: the ESCAPE HATCH for structural questions the typed tools do not cover (arbitrary MATCH patterns, aggregations, multi-hop traversals). USE THIS INSTEAD OF scripting grep across files for structural facts like 'which functions call X and live in module Y'. Read-only: mutation keywords are rejected. Response: 'columns' + 'rows' (rows as compact arrays; a value that is not set is null, and an empty text is a text), a human-readable 'result' table, 'total_count', 'truncated', 'order_stable', and 'next_offset' — page a large result by re-calling with offset=next_offset, however far it goes, but paging is cursor-safe ONLY when your query declares ORDER BY or is a UNION (order_stable reports whether it is). ROW BOUND (issue #334): a query with no LIMIT of its own is bounded to 'row_limit' rows per page (500; 'limit_injected': true). 'truncated' is true whenever more rows exist after this page, whether that row bound or the response byte budget stopped it; follow next_offset to read them. When the row bound cut the result, 'total_count' counts only the rows up to next_offset, so it is a lower bound, not the result size. A LIMIT you declare is your own bound: rows past it are never reported as truncated. TOKEN SURFACE (issue #56): format='tabular' drops the redundant human 'result' string (rows+columns already carry the data); detail='ids' collapses to the first column's values for a cheap sweep. COVERAGE HONESTY (issue #57): pass graph=\"missed\" to enumerate what the index does NOT cover (parse-incomplete + skipped + quarantined + outside_build_targets files, issue #284 — Rust files outside every compiled Cargo target — + unlinked_file, issue #292 — files rust-analyzer reports as in no crate — + feature_gated files, issue #291 — Rust modules compiled out by a default-disabled feature; cargo_attribution, issue #316, says whether the two Cargo-derived buckets were determined at all) so you know where to prefer grep. IMPORTANT: absence from graph results — or from the 'missed' list — is NOT a completeness guarantee; the signal only marks what the indexer can detect. COLUMNS OF TWINS (issue #353): Function, Method, Struct, Enum, Variant, Trait, Field, Constant, TypeAlias and Module nodes carry 'cfg_gate' (the compact #[cfg] gate of a twin item, and of a gated Function or Method that has no twin, issue #419; '' for every other item) and 'cfg_active' ('active', 'inactive' or 'unknown' under the default build profile, '' when not decided or on a graph written before the column; the verdict is read against the item's own file, so under a module whose gate the default build does not decide, e.g. `#[cfg(unix)] mod m;`, an item keeps the verdict of its own gate and the module's own 'unknown' is the `cfg_active` of its File node); a call resolved among twins has resolution_method 'cfg-selected' and confidence 0.85, and an open call site carries unresolved_reason 'cfg_twins'.",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Absolute path to the graph directory (the path returned by index_codebase)."
                },
                "graph": {
                    "type": "string",
                    "enum": ["default", "missed", "compiler-http"],
                    "default": "default",
                    "description": "Which view to query. compiler-http correlates supplied compiler facts with a sealed index; no runtime attestation; its correlation.matches come by pages ('offset', 'total_count', 'next_offset'). 'default': run the Cypher 'query' against the code graph. 'missed' (issue #57): ignore 'query' and return the coverage report — a summary in 'coverage', and every entry in 'missed', by pages ('offset', 'total_count', 'next_offset') — the files the index could NOT fully cover (parse_incomplete with flagged line ranges, skipped, quarantined, outside_build_targets — issue #284, Rust files outside every compiled Cargo target, unlinked_file — issue #292, files rust-analyzer reports as in no crate, feature_gated — issue #291, Rust modules compiled out by a default-disabled feature; cargo_attribution — issue #316, unknown when cargo metadata failed so those two buckets were never determined; no_extraction — issue #447, per-extension counts of files no symbol was extracted from, e.g. PHP, Scala or Lua), so an agent can pivot to grep. Absence from the missed list is NOT a completeness guarantee."
                },
                "query": {
                    "type": "string",
                    "description": "Cypher query to execute against the graph. Required in the default view only."
                },
                "compiler_http": {"type": "object", "description": "Required in compiler-http mode. Facts are data, not paths. All hashes are lowercase SHA-256 except snapshot (Git commit).", "additionalProperties": false, "required": ["snapshot", "manifest_sha256", "profile_sha256", "angular_facts_sha256", "spring_facts_sha256", "http_declaration_sha256", "spring_web_sha256", "frontend", "backend", "angular_facts_json", "spring_facts_jsonl"], "properties": {"snapshot": {"type": "string"}, "manifest_sha256": {"type": "string"}, "profile_sha256": {"type": "string"}, "angular_facts_sha256": {"type": "string"}, "spring_facts_sha256": {"type": "string"}, "http_declaration_sha256": {"type": "string"}, "spring_web_sha256": {"type": "string"}, "frontend": {"type": "string", "description": "Project-relative frontend directory"}, "backend": {"type": "string", "description": "Project-relative Java source root"}, "angular_facts_json": {"type": "string", "description": "Exact UTF-8 Angular compiler fact JSON"}, "spring_facts_jsonl": {"type": "string", "description": "Exact UTF-8 Spring compiler fact JSONL"}}},
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Number of result rows to skip before filling the byte budget (cursor pagination). Page through a large result by re-calling with offset = the previous response's next_offset until next_offset is absent. IMPORTANT: paging is only cursor-safe when your query declares an ORDER BY, or is a UNION, whose rows come in an order that is the same on every call — the response reports order_stable; without ORDER BY the row order is unspecified and pages may skip or duplicate rows."
                },
                "detail": detail_param(),
                "format": {
                    "type": "string",
                    "enum": ["json", "tabular"],
                    "default": "json",
                    "description": "Token surface (issue #56). query_graph already returns 'rows' as compact arrays with 'columns' declared once. 'json' (default) additionally includes a human-readable 'result' text table. 'tabular' OMITS that 'result' string (the rows+columns already carry the data), cutting tokens. detail='ids' collapses to the first column's values."
                }
            }
        }
    })
}

pub(super) fn get_symbol_schema() -> Value {
    json!({
        "name": "get_symbol",
        "description": "Stage 3a — Exact symbol lookup by qualified name. USE THIS INSTEAD OF opening a file and reading around a definition: given a qualified name ('file_path::symbol_name', e.g. 'src/main.rs::handle_tool_call'), it returns the node's properties (kind, visibility, line span, language) plus EVERY incoming and outgoing edge (defines, calls, imports, implements, …) — the symbol's immediate neighborhood in one call. If you have a keyword but not the qualified name, run search_codebase first; for a grouped 360° view use get_context; for reverse-dependency blast radius use get_impact. Response: the node object + its edge lists. COVERAGE CAVEAT (issue #57): if the symbol is not found it may be UNINDEXED (its file parse-incomplete or skipped) rather than nonexistent — check index_status before concluding it does not exist. STALENESS (fleet-watch#112): the response's 'graph_freshness' object ('state': fresh|stale|unknown, plus dirty_files/checked_files/commits_behind/commits_ahead) tells you whether the working tree has moved since this graph was indexed — in EITHER direction: 'commits_ahead' > 0 means HEAD sits BEHIND the indexed commit (a checkout to an older revision), which makes the graph just as stale as a forward move. It rides on every response this tool returns, its not-found and error envelopes included — there it is what separates 'this does not exist' from 'this graph predates it'. Distinct key from index_codebase's string-valued 'graph_state'; do not type the two as one field. TWINS (issue #353): a bare name that stands for twins of one item under mutually exclusive #[cfg] gates resolves to the one twin the default build compiles (cfg_active='active') and otherwise lists the twins in did_you_mean; the answer for a twin adds 'cfg_twins' (every twin with its gate and state).",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path", "qualified_name"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Absolute path to the graph directory."
                },
                "qualified_name": {
                    "type": "string",
                    "description": "The qualified name of the symbol to look up (e.g., 'src/main.rs::handle_tool_call')."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Number of edges to skip, counted over edges_out then edges_in ('paged_lists'). A symbol with thousands of callers takes several pages: re-call with offset=next_offset until it is absent; total_count counts them all."
                },
                "sibling_graphs": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional cross-repo bridge: paths to sibling repo graph directories. When the symbol is not defined in this graph, the bridge looks for its definition in these siblings and returns repo-tagged foreign_definitions (re-query the owning repo via the returned `repo`). One that cannot be read is named in sibling_graphs_skipped. Omit for single-repo lookups."
                }
            }
        }
    })
}

pub(super) fn resolve_graph_schema() -> Value {
    json!({
        "name": "resolve_graph",
        "description": "Stage 3b — Resolve cross-file edges in the code graph. Runs AFTER index_codebase. Adds Imports, Calls, Implements, Extends, and Uses edges by matching string references to concrete target nodes. Returns resolution statistics including edge counts and resolution rate. `total_refs` counts the references the resolver attempted; `no_call_macro_sites` (issue #345) is the sites of macros that call nothing (`matches!`, `include_str!`, `concat!`, `line!`, ...), which are not references and are in neither `total_edges` nor `total_refs`, so they do not lower `resolution_rate`. A macro whose callee depends on its arguments (`panic!`, `assert!`) is an unresolved reference with the reason \"callee depends on the arguments of the macro\" (issue #344).",
        "annotations": { "destructiveHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory (created by index_codebase)."
                },
                "sibling_graphs": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional cross-repo bridge: paths to sibling repo graph directories. Reports cross_repo_resolvable — how many of this graph's unresolved references a sibling repo can define (a cross-service edge rather than a true third-party dependency) — and lists each in cross_repo_definitions, by pages. One that cannot be read is named in sibling_graphs_skipped. Omit for single-repo resolution."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "With sibling_graphs: the definition to start from, `next_offset` of the previous page. Resolving again changes nothing in the graph."
                }
            }
        }
    })
}

pub(super) fn cluster_graph_schema() -> Value {
    json!({
        "name": "cluster_graph",
        "description": "Stage 3c — Run community detection and process tracing on an indexed+resolved graph. Groups symbols into functional communities via Louvain+C2 repair, detects entry points (main, test, proof, handler, lib_entry; proof denotes a source harness, not a verified result), and traces BFS call chains, whatever their length, to create Process nodes. `clusters` maps every symbol to its community, by pages (total_count, truncated, next_offset). Requires resolve_graph to have been called first.",
        "annotations": { "destructiveHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory (created by index_codebase, resolved by resolve_graph)."
                },
                "resolution_param": {
                    "type": "number",
                    "default": 1.0,
                    "description": "Resolution parameter gamma for community detection. Higher = more, smaller communities. Default 1.0."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "The membership to start from: `next_offset` of the previous page. A page after the first one reads what offset 0 clustered, without clustering again. With `resolution_param`, it is refused when the clusters are of another one; without, it is of the clusters that the graph has."
                }
            }
        }
    })
}

pub(super) fn get_processes_schema() -> Value {
    json!({
        "name": "get_processes",
        "description": "Stage 3c — List all detected processes (execution flows from entry points). Each process has an entry point, entry kind (main/test/proof/handler/lib_entry; proof denotes a source harness, not a verified result), BFS depth, and symbol count. Requires cluster_graph to have been called first.",
        "annotations": { "readOnlyHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "Number of processes to skip before filling the byte budget (cursor pagination). Processes are returned in a stable total order (name, then entry_point). Page through them all by re-calling with offset = the previous response's next_offset until next_offset is absent."
                },
                "detail": detail_param(),
                "format": format_param(),
                "sibling_graphs": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Accepted for cross-repo API symmetry but NOT acted on: a Process is an intra-graph execution flow (BFS over one graph's call edges), and the bridge topology forbids the super-graph merge that a cross-repo process would require. To trace a flow across repos, follow get_impact's foreign_callers / get_symbol's foreign_definitions into the sibling graph and call get_processes there."
                }
            }
        }
    })
}

pub(super) fn index_history_schema() -> Value {
    json!({
        "name": "index_history",
        "description": "History layer — ingests git commit history into an already-indexed graph as a traversable version spine (not a flat diff report). Creates Commit nodes with author/timestamp/message, PreviousVersion commit ancestry, and a Version node per (entity, commit) for every File and symbol a commit changed — linked by ChangedIn (version→commit) and VersionOf (version→entity), and chained by PreviousVersion (version→prior version). Lets a consumer walk: entity ← VersionOf ← Version → ChangedIn → Commit → PreviousVersion → Commit, and the reverse. File attribution is exact; symbol attribution maps changed lines onto the current graph's symbol ranges (best-effort on older commits). Call after index_codebase + resolve_graph on the same graph_path.",
        "annotations": { "destructiveHint": true },
        "inputSchema": {
            "type": "object",
            "required": ["graph_path", "codebase_path"],
            "additionalProperties": false,
            "properties": {
                "graph_path": {
                    "type": "string",
                    "description": "Path to the graph directory (must already be indexed)."
                },
                "codebase_path": {
                    "type": "string",
                    "description": "Path to the git working tree that was indexed. Must be inside a git repository."
                },
                "max_commits": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Commits to add in this call, newest first. Without it the call adds the whole history. Commits already in the graph are skipped, so calling again while remaining_commits is above 0 continues."
                }
            }
        }
    })
}

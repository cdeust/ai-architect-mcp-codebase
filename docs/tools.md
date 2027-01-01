# Tools

Which tools the server registers, how a session goes from the first call to an
answer, what each tool does, and what the verdicts of the checking tools mean.
[install.md](install.md) says how to register the server.

## Contents

- [Tool profiles](#tool-profiles)
- [A first session](#a-first-session)
- [30 MCP Tools](#30-mcp-tools)
- [The affected-symbols sidecar](#the-affected-symbols-sidecar)
- [What the verdicts mean](#what-the-verdicts-mean)

## Tool profiles

The server registers one of two tool sets, chosen at startup with `--profile`
or the `AP_PROFILE` environment variable (the flag wins).

| Profile | Tools | Use |
|---|---|---|
| `core` | 8: `health_check`, `analyze_codebase`, `search_codebase`, `get_context`, `get_symbol`, `get_impact`, `query_graph`, `detect_changes` | Recommended for agents. Analyze once, then search, inspect and measure impact. |
| `full` | all 30 | Adds the manual graph passes, history, runtime traces, the verification tools, the artifact builder and the finding-record tools. |

```bash
ai-architect-mcp-codebase --profile core   # the 8 core tools
AP_PROFILE=core ai-architect-mcp-codebase  # same, through the environment
ai-architect-mcp-codebase                  # default: full (all 30)
```

The default stays `full` until the next major version, because shrinking the
default tool surface is a breaking change. New agent setups should use the
`core` profile (8 read-only tools): `analyze_codebase` already runs index,
resolve and cluster in one call, and leaving out the 22 hidden tools keeps the
tool prompt smaller.

## A first session

```
health_check()
  → server name and version, protocol version, registered tool count

analyze_codebase(path: "/path/to/repo", output_dir: "/tmp/repo-graph")
  → index, resolve, cluster and build the search index in one call
  → node and edge counts, communities, processes, and the coverage report

search_codebase(graph_path: "/tmp/repo-graph/graph", query: "tool request dispatch")
  → ranked symbols (BM25 and sparse TF-IDF fused with RRF), paged with next_offset

get_context(graph_path, qualified_name: "src/main.rs::handle_tool_call")
  → the symbol with its callers, callees, imports, implementations,
    community and processes; suggestions when the name does not match exactly

get_impact(graph_path, qualified_name: "src/main.rs::handle_tool_call")
  → callers, importers, users and implementors, the communities and processes
    affected, an epistemic label (no-known-gap or lower-bound) with its reasons,
    and how often such an answer was right against a compiler

detect_changes(graph_path, codebase_path: "/path/to/repo", base_ref: "main", head_ref: "HEAD")
  → symbols the diff adds, modifies or deletes, one heuristic risk score for the
    diff, and an epistemic label (no-known-gap or lower-bound) with its
    reasons;
    with base_graph_path (a graph indexed at base_ref), base_snapshot lists the
    base symbols the change deletes or whose lines it removes or rewrites

query_graph(graph_path, graph: "missed")
  → the files the index could not fully cover, to check with grep
```

Re-run `analyze_codebase` after edits. On the same `output_dir` it refreshes
the previous graph: only the changed, added and renamed files are re-parsed and
the deleted ones purged, then resolve, cluster and the search index run over
the whole graph, and the resolver retracts the rows it no longer decides, so
the result matches a fresh analysis of the same tree (#443). A change of
`language`, `dependency_scope`, `exclude_dirs` or `full_ast`, another codebase
root, a new server version, `lsp: true` (now or on the run that built the
graph), a symlinked or artifact-imported graph, a missing or unreadable
coverage sidecar, a file that was unreadable when the graph was built, more
than 40% of the tree's files changed, added, deleted or renamed (a rebuild
measured faster from 50% of 456 files, and from lower shares of smaller trees,
`benchmarks/incremental_speed/MANIFEST.md`), or
`full: true` rebuilds from scratch. A `Cargo.toml` edit (even under
`language: "rust"`, whose walk skips that file) is refreshed too: the Cargo map
is computed again over the whole tree on every pass. So are the references
between infrastructure-as-code files, drawn again when one may have moved. The
response's `index.mode` says which path ran. When the refresh touched no file,
the previous analysis of that graph finished with the same `resolution_param`
and Cargo facts, and no tool opened the graph for writing since, resolve,
cluster and the search index are not run again: their results are reused, and
each of the three blocks carries `reused: true`.

## 30 MCP Tools

Each tool takes JSON arguments checked against its JSON Schema and returns
structured JSON, with a named reason code on error. No tool calls a language
model. Agent installs rarely need all 30; the `core` profile registers just
the 8 code-intelligence tools.

```
Server:                  health_check
Index and resolve:       analyze_codebase · index_codebase · resolve_graph · lsp_resolve · cluster_graph · ingest_traces
Coverage:                index_status
Search and context:      search_codebase · get_symbol · get_context · query_graph
Impact and processes:    get_impact · get_processes · detect_changes
History:                 index_history
Verification:            check_security_gates · verify_semantic_diff · validate_prd_against_graph · check_doc_claims · verify_codebase_changes
Artifact export:         prepare_prd_input · export_wiki_skeleton · build_codebase_brief
Finding records:         extract_finding · refine_finding · start_verification · append_clarification · finalize_verification · abort_verification
```

| Tool | Core | What it does |
|---|:---:|---|
| `health_check` | yes | Returns server name and version, MCP protocol version and the registered tool count, which shows the active profile. |
| `analyze_codebase` | yes | Runs index, resolve and cluster in one call and builds the search index; `lsp: true` adds the language-server pass. Returns statistics and the coverage report. |
| `index_codebase` | | Walks and parses the repository into `<output_dir>/graph/`. Incremental by default; can export or import the [team-shared graph artifact](configuration.md#team-shared-graph-artifact). |
| `resolve_graph` | | Adds cross-file `Imports`, `Calls`, `Implements`, `Extends` and `Uses` edges with confidence scores. |
| `lsp_resolve` | | Resolves remaining calls through rust-analyzer, pyright or typescript-language-server. |
| `cluster_graph` | | Detects communities (Louvain with C2 repair) and traces processes from entry points. |
| `ingest_traces` | | Folds runtime caller-to-callee observations (OTel spans, profiler or coverage traces) into the graph, and adds `OBSERVED_CALLS` edges where static resolution found none. |
| `index_status` | | Node and edge counts plus the coverage report. |
| `search_codebase` | yes | Hybrid ranked search over symbols, and BM25 search over documentation files. |
| `get_symbol` | yes | Exact lookup by qualified name with every incoming and outgoing edge; `sibling_graphs` looks for a definition in other repositories' graphs. |
| `get_context` | yes | One symbol with its relationships grouped by kind, its community and its processes. |
| `query_graph` | yes | Read-only Cypher, paged; `graph: "missed"` lists what the index did not cover. |
| `get_impact` | yes | Reverse dependencies of a symbol or file, with affected communities and processes, and a label that tells whether the server saw a gap ([what it measures](limits.md#epistemic-boundary-on-impact)). |
| `get_processes` | | Lists execution flows with entry point, entry kind (`main`, `test`, `proof`, `handler`, `lib_entry`), depth and size. |
| `detect_changes` | yes | Maps a unified diff, or `base_ref`..`head_ref`, onto the symbols, communities and processes it touches; with `base_graph_path`, also onto the base snapshot's symbols. |
| `index_history` | | Adds git history as `Commit` and `Version` nodes linked to the files and symbols each commit changed. |
| `check_security_gates` | | Checks a list of changed symbols for auth-community touch, public-API change, unresolved imports and test-coverage gaps. |
| `verify_semantic_diff` | | Compares a before graph and an after graph: added and removed nodes and edges, dangling references, new unresolved imports, new cycles (Tarjan SCC), and a heuristic regression score. |
| `verify_codebase_changes` | | Unified deterministic verification and simplification gate (`ai-architect.codebase-verify/1`) over two snapshots (`before..after`): consolidates semantic diff, security gates S1..S5, tree-sitter complexity/nesting/length metrics, structural AST clone detection, epistemically-guarded new dead symbols, god-node delta, and optional doc-claim checks into one `pass | simplify_recommended | block` verdict. Pure read-only. |
| `validate_prd_against_graph` | | Checks a product requirements document against the graph: symbols it names that do not exist, changes that span several communities, and "does not affect X" claims contradicted by process membership. |
| `check_doc_claims` | | Checks what a document claims about the code, one claim at a time, each anchored to the exact text at a `file:line`: symbols, files and modules that exist, items declared `pub`, test and proof counts, enum variant counts. Every row is supported, contradicted, not found, not verifiable (with the reason) or rejected for a bad anchor, with a replayable query as evidence. An absence, or a count the graph holds only as a lower bound, is never called contradicted. |
| `prepare_prd_input` | | Writes a JSON bundle of graph facts (matched symbols, affected communities and processes, graph statistics) for a finding or a free-text feature description. |
| `export_wiki_skeleton` | | Writes the deterministic wiki skeleton of a clustered graph to `wiki_skeleton.json` beside it: one page per community, process and god node, each member and edge at `file:line`, each edge tagged `extracted` or `inferred`, and a coverage block listing the page's unparsed files and unresolved calls (present when empty). The same graph gives the same bytes; what no page could hold is returned beside it. |
| `build_codebase_brief` | | Synthesizes a strictly UTF-8 byte-bounded, canonical JSON brief (`ai-architect.codebase-brief/1`) with SHA-256 digest over inventory, top communities, processes, god nodes, optional intent-grounded symbols and temporal coupling partners, and mandatory epistemic gaps. Pure read-only. |
| `extract_finding`, `refine_finding` | | Normalize an incoming finding to a canonical JSON record and store an agent's refinement of it. |
| `start_verification`, `append_clarification`, `finalize_verification`, `abort_verification` | | Record a question-and-answer clarification of a finding, finalized with a SHA-256 digest of the transcript. |

`validate_prd_against_graph`, `prepare_prd_input` and the finding-record tools
produce or check JSON artifacts on disk under the `output_dir` a call names. A specification tool such as
[ai-architect-mcp-spec](architect-os.md#on-their-own), or any other consumer, can read
them; the server itself has no dependency on the consumer.

## The affected-symbols sidecar

`validate_prd_against_graph` judges a PRD by what it is told the PRD changes.
That list is a JSON file, by convention `stage-5.affected_symbols.json`,
written next to the PRD by the tool that generated it (ai-architect-mcp-spec
does) and passed as `affected_symbols_path`, an absolute path. The server
looks nowhere else for it.

<!-- sidecar-example: read by tests/prd_sidecar_contract_450.rs -->
```json
{
  "affected_symbols": [
    { "qualified_name": "src/server.rs::handle_request", "change_kind": "modify", "rationale": "adds a timeout" },
    { "qualified_name": "src/server.rs::RequestBudget", "change_kind": "add", "rationale": "new type" }
  ],
  "scope_claims": [
    { "kind": "community_scope", "assertion": "confined to the request layer" },
    { "kind": "process_exclusion", "processes": ["nightly_export"] }
  ]
}
```

- `affected_symbols[].qualified_name` is required (`<file path>::<name>`, as
  `search_codebase` returns it); an entry without it is ignored.
  `change_kind` is `add`, `modify`, `remove` or `rename`, and reads as
  `unknown` when missing. `rationale` is free text.
- With the file, the response says `extraction_mode: "structured"` and
  `contract_missing: false`. A symbol with `change_kind` `modify`, `remove` or
  `rename` that is not in the graph is a `critical` finding, counted in
  `summary.hallucinated_symbols`, and `validation_status` is `fail`. The
  exception is a symbol whose file the index does not cover (an extension no
  parser handles, or no File node for that path): it is an `info` finding
  counted in `summary.unverifiable_symbols`. A missing symbol with `add` or
  `unknown` is not scored.
- `scope_claims` of kind `process_exclusion` name processes the PRD says it
  does not affect; a resolved symbol that participates in one is `critical`.
  A `community_scope` claim is recorded on the community finding
  (`has_scope_assertion`) and does not change its severity: resolved symbols
  spanning two communities are a `warning`, three or more `critical`, with or
  without it.
- A file with two empty arrays means "the PRD claims no code change" and is
  still the structured mode. It is not the same as no file.
- Without the file (no `affected_symbols_path`, a path that does not exist, or
  content that is not JSON) the response says `extraction_mode:
  "regex_fallback"` and `contract_missing: true`: claims are the backticked
  identifiers and file paths found in the PRD text, their `change_kind` is
  unknown, and nothing can be `critical` on the symbol axis. A backticked
  identifier that matches no symbol by qualified name or by name is a
  `warning` counted in `summary.absent_symbols`; any other unresolved token is
  `info`. `scope_claims` exist only in the file, so the process and scope
  checks need it.

## What the verdicts mean

The verification verdicts have narrow meanings. `check_security_gates` returns
`gates_passed: true` when no check raised a critical flag, and
`report.assessment_complete` separately; the latter is false for an empty
symbol list, a skipped check, or changed symbols that could not be resolved.
The unsafe-symbol check decides Rust (`unsafe fn` declarations and
functions/methods containing an `unsafe { ... }` block, emitting a `critical`
flag) and skips every other language explicitly: each skip flag names the
symbol's language, and `report.language_coverage.unsafe_symbol` lists the
languages the check decides (`checked_languages`: `["rust"]`) and those of
the changed symbols it did not. A changed symbol that does not resolve in the graph gets none of the
checks and is a `warning` (`input_unresolved`), with the reason when its file
is in a language no parser handles. Neither field certifies security. A `clean` verdict from
`verify_semantic_diff` needs a regression score below the threshold and no new
unresolved import, and says nothing about behavioural equivalence or
compilation; tests, the compiler or proofs establish those. A finalized
clarification digest binds the recorded transcript bytes and does not
establish that the finding is true.

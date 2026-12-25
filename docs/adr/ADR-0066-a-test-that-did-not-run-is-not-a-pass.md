# ADR-0066: a test that did not run is not a test that passed

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `rust-toolchain.toml`; `scripts/ci_unit.sh`; `scripts/ci_e2e.sh`; `scripts/unit_shards.py`;
`src/test_support/needs.rs`; `tests/every_test_has_a_result.rs`; `benches/README.md`; `CONTRIBUTING.md`, "Testing
policy"; ADR-0061 (the suite divided between runners); ADR-0064 (`test_shards`, the table that says whether the logs
account for the suite).

## Context

- The owner, 23 December 2026: no known error is admitted. A test that is ignored everywhere is an unknown result, not a
  success.
- Fifteen Rust tests were `#[ignore]`d and no workflow or script ran them. Twelve needed rust-analyzer: they are the
  only ones that drive the language-server pass against a real server. Two were measures, one a witness whose files
  nobody had.
- Fifty-three more ended before their first assertion when `cargo`, `python3` or a directory of one developer's machine
  was missing, when they ran as root, or in a shallow clone. Rust counts such a test among those that passed. The CI's
  checkout is shallow and has no such directory, so four of them never ran there.
- One of the twelve failed as soon as it ran, on an expectation that a later improvement had overtaken (below).
- The programs of rustup choose their toolchain by the directory they start in. `scripts/unit_shards.py` starts the test
  programs without `cargo test`, which names the toolchain for them. So a `cargo` that a test started in its temporary
  directory was the machine's default one, another compiler than the pinned one, and `rust-analyzer` was not found.

## Decision

1. **The tools of the tests come from the pinned toolchain.** `rust-toolchain.toml` lists `rust-analyzer`, so rustup
   installs it with the compiler, in the compiler's version, on a contributor's machine as on a runner. rust-lang
   publishes it for each host that has `cargo` (the manifest of 1.95.0 lists 32). `rust-src` is not needed: the twelve
   pass without it.
2. **`unit_shards.py` names the toolchain** (`RUSTUP_TOOLCHAIN`, the channel of `rust-toolchain.toml`), as rustup's
   `cargo` does for the programs it starts.
3. **A test states what it needs, and fails without it.** `needs("rust-analyzer")` starts the program where the fixtures
   are; if it does not start, the test fails with what the program said and the command that installs it.
   `without_roots_access` runs a test of directory modes once more through `setpriv` when root would read the directory
   anyway.
4. **An ignored test has no result.** `unit_shards.py check` counts what passed and what failed. The proved table
   answers `short` when a log has fewer results than its shard has tests, and the report names the ignored ones.
5. **A guard keeps both ways shut.** `tests/every_test_has_a_result.rs` reads each Rust source of the workspace with
   tree-sitter and refuses an `#[ignore]`, and a `return` of nothing in the body of a test.
6. **A pinned corpus is there before the tests.** The jobs of the CI that read one check out the whole history, and
   another checkout fetches it by its commit alone (`scripts/lib/pinned-corpora.sh`). The harness
   no longer passes over a corpus that a shallow clone lacks (issue #428): it fails and gives the `git fetch`.
7. **A measure is a benchmark.** It stands under `benchmarks/` or behind a script that a stage runs, and has no place
   among the tests, where nothing reads its number.
8. **The accuracy gate runs in the CI.** `bench_end_result --all` scores the server's answers against hand labels: 0.85
   for the whole, 0.75 for each language. `stages/stage-3b-v2.md`, `CLAUDE.md` and `benches/README.md` called it a gate,
   and no workflow ran it: that is how the score once fell from 0.906 to 0.752 in some thirty merges, seen by nobody
   (issue #397). The `e2e` stage runs it now, on the release binary that it has just built. A corpus that could not be
   measured whole refuses the verdict: the mean left it out, so the ones that ran passed for all of them.

## The fifteen ignored tests

The times are those of each test alone, with a load of 14 on 4 CPUs.

| Test | Outcome |
|---|---|
| `struct_call_sites_lsp_356::lsp_resolve_over_a_graph_without_the_struct_table_writes_the_constructor_row` | runs, 11.0 s |
| `lsp_resolve_receiver_calls::lsp_resolve_binds_receiver_method_calls_via_rust_analyzer` | runs, 7.4 s |
| `impact_outside_targets_stdio_318::get_impact_points_at_outside_target_sites_even_with_resolved_callers` | runs, 9.1 s |
| `lsp_resolve_multiline_chain::lsp_resolve_binds_a_method_on_a_later_line_of_a_chain` | **failed**, corrected, 7.0 s |
| `cfg_twins_lsp_366::no_site_holds_a_row_to_a_compiled_out_twin_after_the_lsp_pass` | runs, 9.8 s |
| `lsp_edges_persist_352::a_query_before_lsp_resolve_does_not_cost_the_lsp_rows` | runs, 19.3 s |
| `lsp_edges_persist_352::queries_on_both_sides_of_lsp_resolve_keep_the_lsp_rows` | runs, 29.6 s |
| `lsp_resolve_outside_targets::lsp_resolve_attributes_the_kani_harness_site_outside_the_compiled_targets` | runs, 8.2 s |
| `analyze_lsp_status::successful_requested_lsp_retains_counts_and_reports_completion` | runs, 9.7 s |
| `analyze_lsp_status::rust_analyzer_unlinked_file_verdict_reaches_the_coverage_report` | runs, 9.7 s |
| `analyze_lsp_status::workspace_root_whose_every_site_is_outside_targets_reports_completed_unresolved` | runs |
| `analyze_lsp_status::nested_under_a_parent_workspace_fails_the_lsp_phase_loudly` | runs, 3.0 s |
| `resolver::tests::bench_glob_import_scaling` | replaced by `a_glob_import_reads_the_members_of_its_module_alone` |
| `indexer::tests::measure_full_ast_cost_on_own_src` | removed |
| `compiler_http::jhipster_replay::public_jhipster_graph` | removed |

- **The one that failed.** Its fixture was a chain on `Task::new(..)`, with the premise that the static resolver leaves
  it to rust-analyzer. Since issue #370 the static resolver reads what `Task::new` returns and binds the call,
  correctly. The code is right and the premise was out of date. The fixture has both chains now: the one on `Task::new`
  must be bound before the pass, which guards that gain, and one on an indexed element is left to rust-analyzer.
- **The glob import.** On 4 July 2026 each glob import read every symbol of the graph. The measure printed a time that
  nothing read. The new test has no clock: the members are only in the map of their module, so a version that reads the
  maps of the whole graph finds none and fails.
- **The cost of the full syntax tree.** The published figures come from django (`docs/evaluation.md`), and the `e2e`
  stage checks the cost of an index with `scripts/check_index_cost.py`. A second measure on this repository's own
  source, read by nobody, says nothing more.
- **The JHipster witness.** It needed a graph and compiler outputs that one person had made.
  `scripts/smoke_jhipster_http.py` makes the graph from the pinned public checkout, compares the same six fields of the
  same two pairs, and refuses stale facts; the `environment` stage runs it on Windows.

## The tests that returned early

- **A missing `cargo` or `python3`** (44 tests in 14 files): `needs`.
- **As root** (`permission_denied_directory_is_skipped_and_reported_not_fatal`,
  `locked_directory_no_longer_aborts_the_index_issue_249`): `without_roots_access`.
- **Files of another repository, on one Mac** (`corpus_full`, `zera_hello`, behind `CORTEX_FULL_CORPUS=1`): they read
  this repository's Python scripts now. `python_ast_parity` makes its expected counts during the test with Python's own
  `ast`: 101 files, 445 functions, 158 classes, 815 methods, 957 imports and 417 constants, all equal. `zera_hello`
  compares two runs of the indexer, as its text claimed and its code did not.
- **A pinned revision that a shallow clone lacks** (`every_label_of_every_corpus_references_existing_paths`,
  `the_rust_self_corpus_is_read_from_its_pinned_revision`): fetched, or an error.
- **No `/etc/hosts`, or `/etc` that is no symlink** (two tests of `graph_freshness`): compiled for Unix alone, and the
  symlink is made by the test.

## Result

- The suite has no ignored test and none that returns early.
- The twelve take 107 s of processor time together, and 84 s when they alone share this loaded machine. The plan spreads
  them over the five shards, two or three in each.
- rustup installed the component in 1.9 s here (43 MB on disk).
- The accuracy gate, on the release binary of this change: 0.927 for the whole, 0.972 for Rust (99 labels) and 0.881 for
  TypeScript (25). It said 0.905, 0.960 and 0.849 before three errors of the bench itself were corrected, on the same
  answers of the server: it scored the first page of an answer as the whole of it, it counted a field among the callers
  of its type, and one label left out a call that the source holds. A page or a step that fails ends it too. It took 25 s, and 23 s the second time, with a load of 10 on 4 CPUs; its program took 33 s to compile
  without a cache. The `e2e` job took 200 s and 303 s in the last two green runs (51243996852, 51179396327), `unit`
  1,640 s and 1,522 s. The jobs run side by side (ADR-0061), so the merge waits no longer than before.

## Consequences

- A contributor whose rustup is older than the component list gets it at the first `cargo` in the repository.
- A new language server in the tests has to come with the toolchain or be installed by `ci_unit.sh`: there is no way to
  leave its tests out.
- Three corpora have no label (Python, Go, Kotlin), so no floor speaks of those languages. The run names them each time.
- The guard reads Rust alone. The Python tests of the scripts skip by platform only (`posix`, `nt`, `/dev/full`).

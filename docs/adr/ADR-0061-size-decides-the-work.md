# ADR-0061: the size of a repository or of a request decides the work, never a constant

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `src/response_budget.rs`; `src/prd_input/`; `src/history/`; `src/indexer/`; `src/parser/spec/rust_file.rs`;
`scripts/ci_unit.sh`; `scripts/tested_binary.py`; `scripts/ci_job_retry.py`; ADR-0057 (every check runs in a stage);
ADR-0060 (every cited reference is answered).

## Context

- The owner, 23 December 2026: an arbitrary cap is a patch and a cause of non-scalability. Code that works for one user
  and not for a thousand is bad code. This covers the code already written. The same day: scalability is also a CI that
  does not take days, a release that does not take hours, and a system that lasts.
- This server held about sixty bounds. Some protect a resource. Many were numbers somebody chose, and past them the
  server answered `ok` with a part of the truth, or refused: a repository of more than 100,000 files was not indexed, the
  257th reference of a text was not looked up, the 4,097th node of a brief stopped the search of its partners, and the
  history of a project stopped at 2,000 commits.
- Two defects had the same cause, a bound that hides what it dropped: an imported graph could name files that it does not
  hold, and a language server that reports progress about anything kept `lsp_resolve` waiting without an end.
- A pull request took 60 minutes at worst and a release 25, because the stages ran one after the other, one job ran
  every test in sequence, and the server was compiled once for each test program.

## Decision

1. **Each bound is one of four things.** A: a format or a meaning. B: the limit of a platform; the work past it goes on, by
   pages or batches. C: the guard of a resource against hostile or broken input; its source is written, and the answer
   names what is past it. D: a number somebody chose. No D is left. The table below lists every bound.
2. **Every list is complete, by pages.** An answer holds as many entries as fit in a response, with `total_count`,
   `truncated`, `paged_lists` and `next_offset`. A page starts where the one before it ended; the lists are sorted, since a
   scan of the graph has no order. The last page has no `next_offset`.
3. **The cost follows the size.** Where a cap hid a quadratic cost, the cost is corrected: names are looked up in one query
   for all, the text of a Rust file is read once for all its call sites, edges are read by table and not by symbol.
4. **A gap is as large as its cause.** A file past what the parser reads is a gap of that file. It used to turn off the
   resolution of the imports of the whole repository, for Python and for TypeScript.
5. **A run of the CI divides its work.** See "Time".

## Inventory

`src/`, `crates/`, `scripts/` and the workflows, read use by use. "Pages" means point 2 of the decision.

### Class D: gone

| Bound | What was dropped or refused past it | Now |
| --- | --- | --- |
| `prd_input` `MAX_REFERENCES` 256 | every reference: `too_many_references` | all resolved, one query for all the names |
| `prd_input` `MAX_TOKENS` 32, `MAX_MATCHES` 32 | the declarations after the 32nd: `over_limit` | all in the answer, by pages; the reason is gone |
| `prd_input` lexical words 32, 3 candidates each | the other words, in silence | all words; `candidate_terms` gives, for each word, how many candidates are listed out of how many |
| `prd_input` finding summary and graph lists | a cut text, a cut list | whole in the artifact, `finding_summary_total_bytes` in the answer, pages |
| `query_graph` 10,000 rows, offset 10,000 | an error | any offset; one page is 500 rows |
| `query_graph` `missed` list | the rest of the list | pages |
| `compiler_http` `MAX_ROWS`, `MAX_BYTES` | an error, `facts_size_exceeded` | pages of `correlation.matches` |
| `get_impact` 200 dependents, 50 per secondary list | the rest, with a flag | pages over all the lists |
| `get_context`, `get_symbol` related symbols | the rest, in silence | `relationship_totals`, pages |
| `detect_changes` symbols, communities, processes; `IMPACT_BUDGET` | the impact of the symbols past the budget | all, in one pass over the tables; pages |
| `validate_prd_against_graph`, `check_security_gates`, `verify_semantic_diff` lists of 50 to 500 | the rest of the findings | pages |
| `prd_validator` `FALLBACK_MAX_TOKENS` | the names after the bound were not checked | all are checked |
| `did_you_mean` | silent | five are a sample, with `did_you_mean_total` |
| `build_codebase_brief` 12 fixed list sizes, `max_bytes` clamp | the rest of each list | the byte budget the caller gives is shared between the lists; every list has its total |
| `cluster_graph` 10,000 memberships | the rest | pages |
| `resolve_graph` `cross_repo_sample` | the rest | `cross_repo_definitions`, pages |
| `lsp_resolve` 5,000 call sites, whole-pass deadline | the sites after them | every site is asked; `timeout_ms` is the time for one answer; `skipped_by_reason` |
| `export_wiki_skeleton` lists | the rest | the whole report is a file, `report_path` |
| `ingest_traces` divergences | the rest | `observed_divergences_truncated` and the total |
| indexer `MAX_FILES`, `MAX_TOTAL_BYTES` | the repository was refused | gone: a file is read, parsed and released one at a time |
| indexer IaC `MAX_REFS`, `MAX_PORTS`, `MAX_IMAGES`, `MAX_STAGES` | the rest of the document | gone: a document is bounded by its own size |
| coverage record 1 GiB, manifest and graph counts bounds | the record read as absent | gone: the server wrote them |
| process depth and nodes; process name of 40 letters | the end of a call chain; the name | a breadth-first walk of a finite set of nodes; any length |
| `cochange` 5,000 commits | the older commits of the year | the year; `window_commits`, `sweeps_skipped` |
| `index_history` 2,000 commits by default | the older commits | the whole history; `max_commits` stays as the caller's choice, with `remaining_commits` |
| artifact import 512 MiB, 64 entries | a graph of a large repository | see `AP_ARTIFACT_MAX_BYTES`, class C |
| security gates and semantic diff scans | `LIMIT` in the queries | whole tables |

### Class C: guards that stay, named in the answer

| Bound | Source | What is past it |
| --- | --- | --- |
| Parser: 1 MiB for a file, 5 s, depth 512 | issue #148: a generated file held the parser for minutes, and a deep tree the stack | the file is in the graph and in the coverage record, as `oversized` or skipped; since this change it hides nothing else |
| Walk depth 64 | a link loop has no end | the directory is named in the coverage record |
| Request and input document 32 MiB | a client that never ends a line | the request is refused, with the size |
| Artifact import: 4 GiB unpacked (`AP_ARTIFACT_MAX_BYTES`), 4,096 entries, manifest a 1/64 of it | a small archive can unpack to any size | refused, with the variable to raise. The import is refused too when the manifest names a file that the graph does not hold (commit 2a69742) |
| Fixed-format records of the server: metadata 1 MiB, seal 64 KiB | the size of the format | read as absent, and rebuilt |
| `git_diff` `ATTRIBUTION_BUDGET` 64 M comparisons | a diff of one line of megabytes | `coverage_gap` names the file |
| `READ_QUERY_TIMEOUT_MS` 30 s | a free Cypher query can be a product of tables | the error names the time |
| Language server: `timeout_ms` for an answer, 2 s to start, a time to stop | a server that hangs | `deadline_expired`. Progress on another subject than the loading no longer extends the wait, and a second loading that says the same thing ends it (commit 2763cf3) |
| `atomic_file` 8 attempts | a name already taken by a file of a random name | an error |
| `graph_cache` 8 graphs open | memory | the ninth opens in place of the one opened the longest ago that no request uses; when all are in use, it opens too |
| `graph_cache` stamp of a graph: 8 levels, 1,024 files | a wrong `graph_path` can name the root of a disk; a graph is one file and its log | an error that says so |
| Workflows: 60 s and 300 s for one call to GitHub, 45 min for fuzz | a call that hangs; the longest night measured without the C++ is 29 min | the job fails and says where |

### Class B: limits of a platform, where the work goes on

| Bound | Platform | Past it |
| --- | --- | --- |
| `MAX_RESPONSE_CHARS` 100,000 | what an MCP host keeps of an answer | pages |
| `query_graph` 500 rows | the same | `next_offset` |
| `SAFE_ID_MAX_LEN` 128 | a file name | the end of the name is a digest |
| Batches of the graph store, blocks of files and of ids | one prepared statement | the next batch |
| Address space of the database, 8 TiB | LadybugDB's own maximum | — |
| LSP queue of 64 frames | the pipe | the writer waits |
| Checks of `query_graph` `missed`, 50 ranges for an entry | the size of one entry | the total of the ranges is given |
| GitHub: 100 items for a page, 1,000 for a search, 256 jobs for a matrix, 30 days and 50 attempts for a run | GitHub's documentation | the next page; the next hour's pass; larger parts; a new run |

### Class A: formats, meanings, and samples with their total

- Meaning of a measure: the scores of the ranking (RRF, boosts, semantic diff), 40 % of files changed before a full
  rebuild, 20 files for a commit that couples them, one year of co-changes, minimum counts of a coupling.
- Format: titles of 80 characters and slugs of `prepare_prd_input` (a digest follows when the text says more), 80
  characters of an indirect callee, line lengths of the diff format.
- Samples with their total and a way to the rest: 5 suggestions, 8 names of a brief's page, 25 pruned directories and
  examples of `cfg` twins, 50 unlinked files and extensions, 3 candidates for a word. `search_codebase` gives `limit`
  answers and says `limit_reached`: the caller raises `limit`.
- Weights of the ranking: a community of fewer than 20 members and up to 3 processes raise the score of a result; none is
  removed by them. 700 tests for a runner is how the CI divides its work, not how much it takes.
- `LIMIT 1` where one row answers the question.

## Time

### What was measured

| What | Before | Cause |
| --- | --- | --- |
| Pipeline of a pull request | 15 to 60 min | the jobs ran one after the other; `unit` 25 min in one job |
| `unit` (run 51179396327) | 25.4 min | 130 test programs that each linked the server; 1,398 tests ran twice, in the library and in the binary; one self-parsing test of 290 s ran in each |
| Release v0.16.0 | 25 min | the two Linux builds, 22 and 19 min; 3 min for v0.14.0 |
| Fuzz, each night | 36 to 49 min | 20 min of LadybugDB's C++; the cache was never found, its key changed with the compiler each night |

**The Linux builds.** Pull request 473 set `LBUG_BUILD_FROM_SOURCE=1`: the library that LadybugDB 0.21.2 publishes crashed
on Ubuntu 26.04 (GCC 15). The dependency is 0.24.0 since. In an Ubuntu 26.04 root on x86-64, the commit of that pull
request with the published library crashes three times out of three, and this commit with the published library 0.24.0
runs the 1,415 tests of the library without one crash (one failed: it indexes this repository, which was being edited).
So the cause is gone, and every build takes the published library again, whose version `.cargo/config.toml` pins to that of `Cargo.lock`.

### What changed

1. **The server is compiled once, in the library.** `main.rs` calls it. The binary held a second copy of every module and
   of every test.
2. **The integration tests are one program.** `tests/suite.rs` declares each file and refuses one that is not declared.
3. **`unit` is divided by the size of the suite.** One job compiles; `scripts/unit_shards.py` counts the tests and gives
   one runner for each 700, so ten times the tests take ten times the runners and the same time. A last job reads the
   parts as one run, refuses a missing or doubled test, and holds the coverage to its floor.
4. **The jobs that do not depend on each other start together.** `regression`, `e2e`, `environment` and `install` wait for
   `contract` only. `merge` waits for all of them, as before.
5. **A cache is written by `main` and read by the pull requests.** GitHub lets a pull request read the caches of `main` and
   of itself only; before, each wrote its own and no other could read it.
6. **A release takes the binary that `main` tested.** `scripts/tested_binary.py` takes the artifact of the Pipeline run of
   the tagged commit, when that run is of this repository, on `main`, and its `environment` job for this system
   succeeded. It compares the archive with the digest GitHub gives. The run is named in the summary of the release. When
   there is none, the release builds. Installed launchers check that `release.yml` attested the binary from the tag; that
   does not change. Linux on ARM is always built: the Pipeline has no such machine.
7. **Fuzz builds without the C++** and its limit goes from 60 to 45 minutes.
8. **A job that GitHub gave no machine is started again** (`job-retry.yml`). From 16 to 23 December, 16 runs were red for
   this cause alone. GitHub cancels the job after 15 to 31 minutes in the queue and concludes `failure`. The program
   reads the annotation of the job, and starts it and the jobs that depend on it, at once: on `main`, on a tag, on the
   head of an open pull request. It ends by GitHub's own limits, 30 days and 50 attempts. It is woken by the end of each
   workflow that asks for such a machine, and by the hour for an event that got lost. What it reads does not grow: a run
   is looked into once.
9. **No required check reads the output of a called workflow**, which GitHub drops when the called run ends cancelled. The
   one reusable workflow, called by `pipeline-after-merge.yml`, has no job after it.

No check is dropped or weakened, and no limit was raised.

### What stays outside this repository's reach

The workflows `pipeline.yml` and `pipeline-post-merge.yml` come from a template of zetetic-team-subagents. They now differ
from it, and a new rendering would undo points 3 to 6 until the template holds them.

## What was not chosen

- **Larger caps.** A thousand in place of 256 moves the failure to the next repository.
- **A cursor that the server keeps.** An offset over a sorted list needs no state, and survives a restart of the server.
- **Splitting the crate** so that less is compiled for a change. The tests of the library are most of the suite, and they
  compile with the crate that holds them.
- **Giving `e2e` the binary of `environment`.** Its lints and its documentation tests need the compiled library, which the
  binary alone does not give; the two jobs run side by side, so it would save machine time and no waiting.

## Results

Release builds of the commit before this change and of this one, on the graph of architect-os at `bce0db44` (68,809 nodes)
and on generated Rust files. Linux container, four processors shared with other work, so only the ratios count.

`prepare_prd_input`, a text that cites so many references:

| References | Before | Now |
| --- | --- | --- |
| 1 absent name | 0.4 s | 0.4 s |
| 256 absent names | 2.5 s | 0.7 s |
| 1,000 absent names | refused | 1.1 s |
| 4,000 absent names | refused | 1.9 s |
| 32 present names | 7.6 s | 0.6 s |
| 256 present names | 9.8 s, 32 of them resolved | 1.1 s, 256 resolved |
| 1,000 present names | refused | 2.4 s, 1,000 resolved |
| 4,000 present names | refused | 7.8 s, 4,000 resolved |
| 4,000 absent paths | refused | 0.4 s |

Other tools:

| Work | Before | Now |
| --- | --- | --- |
| `detect_changes`, 1 file, 22 symbols | 1.9 s | 0.04 s |
| `detect_changes`, 10 files, 182 symbols | 20.5 s | 0.1 s |
| `detect_changes`, 100 files, 2,452 symbols | 27.5 s, part of the impact | 0.4 s, all of it |
| `detect_changes`, 793 files, 9,132 symbols | 41.7 s, 75 processes found | 3.0 s, 1,322 processes found |
| `check_security_gates`, 1,000 symbols | 29.8 s, an answer of 1.9 MB | 18.3 s, pages |
| Index of a function with 200 statements of the same kind | 4.3 s | 1.1 s |
| Index of a function with 1,000 of them (110 KB) | more than 100 s | 1.5 s |
| Index of a function with 2,000 of them | not measured | 2.2 s |
| Index of a file of 2,000 pairs of functions (828 KB) | 13.3 s | 5.3 s |

`check_security_gates` still asks its questions one symbol at a time: linear, and slow. Its rules move to Rattle at the same
time as this change, and that change reads the facts of all the symbols at once.

Each correction has a test with an input past the old bound, which failed before. The ones that measure time compare the
same work at two sizes: four times the input takes less than eight times the time.

## What only a hosted run can prove

- The published library of LadybugDB on `ubuntu-24.04-arm`: the experiment ran on x86-64.
- The durations below, the reading of `main`'s cache by a pull request, the promotion of a binary, and the new start of a
  job that had no machine.

| Run | Measured before | Expected now | From which measured parts |
| --- | --- | --- | --- |
| Pipeline of a pull request | 15 to 60 min | 13 min | the longest of `unit` (build 5.7, a shard 4, report 1.5) and Windows (8.6 to 11.8), after `contract` |
| Release, binaries promoted | 25 min | 5 to 6 min | Linux on ARM is built: 2.3 min for v0.14.0; bill of materials 1.5, bundle and publication 1.5 |
| Release, nothing to promote | 25 min | 8 to 9 min | the same, with Windows built: 5.8 min |
| Fuzz, each night | 36 to 49 min | 17 to 29 min | the same nights without 20 min of C++ |

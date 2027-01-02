# ADR-0061: the size of a repository or of a request decides the work, never a constant

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `src/response_budget.rs`; `src/prd_input/`; `src/history/`; `src/indexer/`; `src/parser/spec/rust_file.rs`;
`scripts/ci_unit.sh`; `scripts/ci_tested_binary.py`; `scripts/ci_job_retry.py`; ADR-0057 (every check runs in a stage);
ADR-0060 (every cited reference is answered); ADR-0064 (the decisions named here, proved for any number of rows).

## Context

- The owner, 23 December 2026: an arbitrary cap is a patch and a cause of non-scalability. Code that works for one user
  and not for a thousand is bad code. This covers the code already written. The same day: scalability is also a CI that
  does not take days, a release that does not take hours, and a system that lasts.
- This server held about sixty bounds. Some protect a resource. Many were numbers somebody chose, and past them the
  server answered `ok` with a part of the truth, or refused: a repository of more than 100,000 files was not indexed,
  the 257th reference of a text was not looked up, the impact of a change stopped at its 256th symbol, and the history
  of a project at 200 commits.
- Two defects had the same cause, a bound that hides what it dropped: an imported graph could name files that it does
  not hold, and a language server that reports progress about anything kept `lsp_resolve` waiting without an end.
- A pull request took 60 minutes at worst and a release 25, because the stages ran one after the other, one job ran
  every test in sequence, and the server was compiled once for each test program.

## Decision

1. **Each bound is one of four things.** A: a format or a meaning. B: the limit of a platform; the work past it goes on,
   by pages or batches. C: the guard of a resource against hostile or broken input; its source is written, and the
   answer names what is past it. D: a number somebody chose. No D is left. The table below lists every bound.
2. **Every list is complete, by pages.** An answer holds as many entries as fit in a response, with `total_count`,
   `truncated`, `paged_lists` and `next_offset`. A page starts where the one before it ended; the lists are sorted,
   since a scan of the graph has no order. The last page has no `next_offset`.
3. **The cost follows the size.** Where a cap hid a quadratic cost, the cost is corrected: names are looked up in one
   query for all, the text of a Rust file is read once for all its call sites, edges are read by table and not by
   symbol.
4. **A gap is as large as its cause.** A file past what the parser reads is a gap of that file. It used to turn off the
   resolution of the imports of the whole repository, for Python and for TypeScript.
5. **A run of the CI divides its work.** See "Time".
6. **A read that fails is an error, never an empty answer.** A list cut at a constant and a list whose query failed look
   the same to the reader: complete. More than fifty reads of the graph took a failed query for "nothing found". One of them
   named a column that files and fields do not have, so `get_context` had never listed a file among the importers of a
   symbol, nor a field among what uses it. A failed read now fails the call. One case is no failure: a graph that an
   earlier release wrote lacks the tables and the columns that came after it. Such a table holds no row and such a column
   no value, at one place for every read (`held_rows`). What release 0.0.1 already wrote is not tolerated
   (`src/graph_store/first_release.tsv`): every release has it, so a graph without it is damaged. Nor is a name that no
   release has. `rattle/absent_element` proves this rule (ADR-0064). A fact whose absence is an answer of its own asks
   for the column (`node_column_exists`).
   A test takes a graph back to the tables and the columns of release 0.0.1 and calls every tool that reads one.
   Before, 11 of them failed there. Each answers now, but the two that compare two graphs, which ask for that one to
   be indexed again: what a later resolver finds is no change of the code. A call site without the mark that says that
   it is resolved counts as open, since a caller that the graph does not show is what `get_impact` warns of. An import
   without it counts as nothing: `check_security_gates` says that the check did not run (`info:marks_not_recorded`),
   where a count of every import would be a false alarm.
   A graph of another repository that does not answer is named in `sibling_graphs_skipped`, and the impact is then a
   lower bound: whether it holds a caller is unknown. `tests/no_read_of_the_graph_is_thrown_away.rs` reads every source
   and refuses a read whose error is dropped.
7. **What the server keeps does not grow with what it is asked.** A graph stays open between two calls with the
   statements that it prepared. A statement that spelled the name asked for was a new one for each name: 154 more for
   each symbol, for as long as the process ran. The names are bound now, and a test asks every reading tool about four
   symbols and counts the same statements after each. The pages of a `UNION`, which has no order, are cut from an order
   of digests: a first reading counts the rows by share, a second one keeps those of the page. A result of any size
   takes the memory of one page, where all its rows were held and sorted.

## Inventory

`src/`, `crates/`, `scripts/` and the workflows, read use by use. "Pages" means point 2 of the decision.

### Class D: gone

"Before" is `f5083d2`, the commit of `main` this work started from, except for the references of `prd_input`, which the
first commits of the same branch had brought (ADR-0060).

| Bound | What was dropped or refused past it | Now |
| --- | --- | --- |
| `prd_input` `MAX_REFERENCES` 256 | the whole request: `too_many_references` | all resolved, one query for all the names |
| `prd_input` `MAX_TOKENS` 32 | names after the 32nd: `over_limit`; words, in silence | all looked up; the reason is gone |
| `prd_input` 3 candidates for a word | the other candidates, in silence | `candidate_terms` says how many are listed out of how many |
| `prd_input` lists of the answer | the answer was longer than a host accepts | pages; the artifact is whole |
| `query_graph` offset 100,000, 100,501 rows read | `query_offset_exceeded`, `query_row_limit_exceeded` | any offset |
| `query_graph` `missed` list | the rest, with a flag | pages |
| `compiler_http` 512 rows, 2,048 candidates, 2 MiB and 4 MiB of facts | an error, `facts_size_exceeded` | all rows; pages of `correlation.matches` |
| `get_impact` 50 unresolved sites, a quarter of a section for each secondary list | the rest, with a flag | one offset runs through all the lists |
| `get_context` 100 related symbols for a direction | the rest, in silence | `relationship_totals`, pages |
| `get_symbol` edges | the answer grew without a bound | pages |
| `detect_changes` `IMPACT_BUDGET` 256 symbols | the communities, processes and reasons of the symbols after the 256th | all of them, read by table; pages |
| `detect_changes` lists | the rest, with a flag | pages |
| `verify_semantic_diff` `DETAILS_TRUNCATION` 100 | the rest of each list | pages |
| `validate_prd_against_graph`, `check_security_gates` | an answer of 1.9 MB for 1,000 symbols | pages |
| `prd_validator` `FALLBACK_MAX_TOKENS` 64 | the names after the 64th were not checked | all are checked |
| `codebase_verify` 500 claims, 10 MiB of diff; intent of 64 KiB for a brief | an error | the size of one request, class C |
| `did_you_mean` | the other candidates, in silence | five are a sample, with `did_you_mean_total` |
| `build_codebase_brief` 24 communities, 24 processes, 16 god nodes, 12 files, 32 unresolved sites, 32 gaps, 24 co-change partners; `max_bytes` of 128 KiB at most | the rest of each list | the byte budget that the caller gives is shared between the lists; every list has its total |
| `cluster_graph` 10,000 memberships | the rest | pages |
| `resolve_graph` 10 definitions of other repositories | the rest | `cross_repo_definitions`, pages |
| `lsp_resolve` 30 s for the whole pass, 5 s for an answer | the call sites after the deadline: `skipped` | every site is asked; `timeout_ms` is the time for one answer; `skipped_by_reason` |
| `export_wiki_skeleton` lists | the rest | the whole report is a file, `report_path` |
| `ingest_traces` 50 unresolved spans, divergences | the rest | the whole report is in its file; the total is in the answer |
| `search_codebase` 4,000 results fetched for a kind | the results of a kind that others outrank | the search reads twice as many until it has `limit`, or all |
| Search index: text of a document of 256 KiB; vector file of 512 MiB, 5 M words, 5 M symbols, 100,000 words for a symbol | the text; the index, refused | the bound of the parser, 1 MiB; each count is compared with the bytes left in the file |
| Indexer `MAX_FILES` 100,000, `MAX_TOTAL_BYTES` 2 GiB, `MAX_DEPTH` 64 | the repository was refused | gone: a file is read, parsed and released one at a time, and links are not followed, so the walk ends |
| Indexer: a file of 10 MiB | not in the graph | in the graph, its text not read |
| IaC: 16 stages, ports and sources, 32 images, 64 and 512 references | the rest of the document | gone: a document is bounded by its own size |
| Parser: 64 error ranges for a file; 16 types to follow | the other ranges; the type | all; the walk ends when a type comes back |
| Coverage record of 1 GiB, manifest of 122 MiB | read as absent | gone: the server wrote them |
| Process: depth 20; names of 40 letters for a component | the end of a call chain; the process | a breadth-first walk of a finite set of nodes; any length |
| `cochange` 10,000 commits | the older commits of the year | the year; `window_commits`, `sweeps_skipped` |
| `index_history` 200 commits by default | the older commits | the whole history; `max_commits` stays as the caller's choice, with `remaining_commits` |

### Class C: guards that stay, named in the answer

| Bound | Source | What is past it |
| --- | --- | --- |
| Parser: 1 MiB for a file, 5 s, depth 512 | issue #148: a generated file held the parser for minutes, and a deep tree the stack | the file is in the graph and in the coverage record, as `oversized` or skipped; since this change it hides nothing else |
| Request and input document 32 MiB | a client that never ends a line | the request is refused, with the size |
| Artifact import: 4 GiB unpacked (`AP_ARTIFACT_MAX_BYTES`), 4,096 entries, a 1/64 for the manifest | a small archive can unpack to any size; an archive holds a few files | refused, with the variable to raise, which did not exist before. The import is refused too when the manifest names a file that the graph does not hold (commit 2a69742) |
| Java facts of a graph: 1 GiB unpacked (`AP_JAVA_FACTS_MAX_BYTES`) | they are in memory together, and a small graph can unpack to any size | the files past it are not read, counted in a message with the variable to raise, and no Java answer is `exact` (ADR-0067) |
| Names in an id: 512 bytes | each symbol holds the names around it, so that a name of 30 KB around 2,700 methods took 5.5 GB | the id has the beginning of the names and a digest; the name itself is whole in the node of its declaration. An enum constant, `this()` and `super()`, which do not write the name of the class that they call, have its first 128 bytes and its length |
| Fixed-format records of the server: metadata 1 MiB, seal 64 KiB | the size of the format | read as absent, and rebuilt |
| `git_diff` `ATTRIBUTION_BUDGET` 64 M comparisons | a diff of one line of megabytes | `coverage_gap` names the file |
| `READ_QUERY_TIMEOUT_MS` 30 s, for `query_graph` only | a free Cypher query can be a product of tables | the error names the time |
| Language server: 2 s for the first answer, `timeout_ms` for the loading and for each answer, 0.2 s to stop | a server that hangs | `deadline_expired`. Progress on another subject than the loading no longer extends the wait, and a second loading that says the same thing ends it (commit 2763cf3). A server that says it is not ready and stands still ends the same way (ADR-0064) |
| `atomic_file` 8 attempts | a name already taken by a file of a random name | an error |
| `graph_cache` 8 graphs open | memory | the ninth opens in place of the one opened the longest ago that no request uses; when all are in use, it opens too |
| `graph_cache` stamp of a graph: 8 levels, 1,024 files | a wrong `graph_path` can name the root of a disk; a graph is one file and its log | an error that says so |
| Workflows: 60 s and 300 s for one call to GitHub, 45 min for fuzz | a call that hangs; the longest of six nights took 49 min, 20 of them for the C++ that is gone | the job fails and says where |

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
  answers and says `limit_reached`: the caller raises `limit`, to any number. The index is asked for as many documents
  as it holds at most: the search engine reserves the memory for its answer before it reads, and refuses 0, so a number
  passed on as it was ended the server.
- Weights of the ranking: a community of fewer than 20 members and up to 3 processes raise the score of a result; none
  is removed by them. 700 tests for a runner is how the CI divides its work, not how much it takes.
- `LIMIT 1` where one row answers the question.

## Time

### What was measured

| What | Before | Cause |
| --- | --- | --- |
| Pipeline of a pull request | 15 to 60 min | the jobs ran one after the other; `unit` 25 min in one job |
| `unit` (run 51179396327) | 25.4 min | 130 test programs that each linked the server; 1,398 tests ran twice, in the library and in the binary; one self-parsing test of 290 s ran in each |
| Release v0.16.0 | 25 min | the two Linux builds, 22 and 19 min; 3 min for v0.14.0 |
| Fuzz, each night | 36 to 49 min | 20 min of LadybugDB's C++; the cache was never found, its key changed with the compiler each night |

**The Linux builds.** Pull request 473 set `LBUG_BUILD_FROM_SOURCE=1`: the library that LadybugDB 0.21.2 publishes
crashed on Ubuntu 26.04 (GCC 15). The dependency is 0.24.0 since. In an Ubuntu 26.04 root on x86-64, the commit of that
pull request with the published library crashes three times out of three, and this commit with the published library
0.24.0 runs the 1,415 tests of the library without one crash (one failed: it indexes this repository, which was being
edited). So the cause is gone, and every build takes the published library again, whose version `.cargo/config.toml`
pins to that of `Cargo.lock`.

### What changed

1. **The server is compiled once, in the library.** `main.rs` calls it. The binary held a second copy of every module
   and of every test.
2. **The integration tests are one program.** `tests/suite.rs` declares each file and refuses one that is not declared.
3. **`unit` is divided by the size of the suite.** One job compiles; `scripts/unit_shards.py` counts the tests and gives
   one runner for each 700, so ten times the tests take ten times the runners and the same time. Today: 2,929 tests,
   five runners. The count was 4,217 because the binary repeated the tests of the library. A last job reads the parts as
   one run, refuses a missing or doubled test, and holds the coverage to its floor. Cargo does not start these programs,
   so the script gives them the `[env]` of `.cargo/config.toml` itself. Without it a test graph reserved 8 TiB of
   addresses in place of 4 GiB, and two tests of the cache, side by side, used up the 128 TiB of a process.
4. **The jobs that do not depend on each other start together.** `regression`, `proof` (ADR-0062), `e2e`, `environment`
   and `install` wait for `contract` only. `merge` waits for all of them, as before.
5. **One workflow writes the build caches, on a schedule of `main`** (`build-cache.yml`), and the Pipeline only reads
   them. GitHub lets a pull request read the caches of `main` and of itself only; before, each wrote its own and no
   other could read it. The run that follows a merge by the resolver is a `workflow_run`, to which GitHub gives no write
   access to the caches (the source is in ADR-0062), and such a merge starts no push run: with the resolver at work,
   nothing wrote the cache of `main`. A schedule may write it. The run looks for the key of each job and ends when it is
   there. When it is not, it starts from nothing, compiles what the job compiles (`scripts/ci_cache.sh`, the commands of
   the stage itself), takes the output of this repository out and saves. So an entry holds the crates of one
   `Cargo.lock`. One that grew from the entry before it, as those of the push runs did, kept every version it ever held.
   A test compares the key, the paths, the system and the version of the action with those of the jobs that read. See
   "The interval of the cache". The workflow has no `workflow_dispatch`: from another branch it would write entries that
   nobody reads.
6. **A release takes the binary that `main` tested.** `scripts/ci_tested_binary.py` takes the artifact of the Pipeline
   run of the tagged commit, when that run is of this repository, on `main`, and its `environment` job for this system
   succeeded. It compares the archive with the digest GitHub gives. The run is named in the summary of the release. When
   there is none, the release builds. Installed launchers check that `release.yml` attested the binary from the tag;
   that does not change. Linux on ARM is always built: the Pipeline has no such machine.
7. **Fuzz builds without the C++** and its limit goes from 60 to 45 minutes.
8. **A job that got no machine or no answer is started again** (`job-retry.yml`). From 16 to 23 December, 16 runs were
   red for want of a machine alone. GitHub cancels the job after 15 to 31 minutes in the queue and concludes `failure`. The program
   reads the annotation of the job, and starts it and the jobs that depend on it as soon as the run ends, if somebody
   waits for the run (below). Several start together when nothing else is wrong with the run; beside a
   job that failed on its machine they start one at a time, the one that has waited longest first, because GitHub's
   request for more than one job starts every failed job, and a test that failed on its merits must stay failed. The
   next attempt copies a job without a machine that still waits for its turn: the copy is `cancelled`, with no number of
   a machine where the original has 0, and GitHub calls the attempt `cancelled` though other jobs failed in it (run
   51537229102, attempt 2). So an attempt that ended so is read as well. GitHub says the same of one that a person or a
   newer run cancelled, and that one is left as it is. A job tells them apart: it was cancelled, and GitHub does not say
   that it had no machine for it or lost it (`halted`). A first attempt that ended `cancelled` is not read: it copied no
   job, so one of its own was cancelled. GitHub ends a job that ran past its time limit the same way (run 45162457452 of
   architect-os, three jobs of six hours), so a person starts that one again. A job
   that failed only because it asks for the others does not count. It is known by the file of its workflow, its name and
   the step that asks, and by no other step having failed (`AGGREGATES`); a test derives the table from the workflows. No
   name of a workflow is read: GitHub gives the title of a run as that name, in the run and in each of its jobs, when the
   file has a `run-name` (run 51668544113, a review), so it identifies nothing. The path of the file does. The
   beginning of a step's name does not tell it: any check may have a step named `Require …` (review of pull request 518
   of ai-architect-mcp-spec). An attempt lists a job it did not run as a copy without the annotation, so that is read on
   the original. It ends by GitHub's own limits, 30 days and 50 attempts. It is woken by the end of every other
   workflow, and by the hour for a wait that ends or an event that got lost. What it reads does not grow: a run is
   looked into once for each end of it, when its wait is over, and by each sweep while it is held: until another run
   ends, or until GitHub gives it and its jobs as they ended.

   *The run whose end wakes a sweep is read by its number*, since 25 December. The run 51703929510 ended at 02:08:20;
   its own endpoint gave it as ended at 02:08:21, and the list of the runs had it at 02:08:25, not yet at 02:08:23. A
   sweep that read the list in between succeeded without it, and every later one passed it over. The event now gives the
   number, the attempt and the time of that end. Each sweep that waits has its turn (`queue: max`): GitHub cancels it
   otherwise when a newer one comes, and its run would be left to the lists.

   *Each sweep tells the next one what it left and what it dealt with*, since 25 December. It does so in the last line
   that it writes, an annotation of its own job (`READS_AGAIN`, `scripts/ci_past_sweeps.py`): when it looked, each run
   that waits, that it holds or that it could not deal with, and each end that it or one before it dealt with. The next
   one reads each run that was left by its number, a run that waits when its wait is over, whatever the lists have. In
   the lists it looks at what ended since an hour before the last one looked, but for the ends that the line names. So a
   run is found though a list lacked it for an hour after its end, and nobody is told of it twice though a list has it
   all the time. GitHub lists a run by the time at which it was created, and lets one go on for 35 days, so a sweep asks
   for those of 35 days more (`LASTS`). One that GitHub runs again no more is named to a person
   (`what_is_too_old_is_told`).

   *Without a whole line, that of the sweep before is read* (section `earlier`). Sweeps go one at a time, so one that
   wrote its line has ended, and the line is read whatever GitHub says of that end (`what_is_told_is_read`). One can have
   none: GitHub cancelled the sweep, lost its machine, or does not give what it wrote, for now or for good. The one
   before it looked earlier, so this sweep looks further back and passes nothing over. What the sweep without a line told
   a person is told again (`what_was_not_told_sends_to_the_one_before`). All that GitHub still runs again is looked at
   only when no line can be there (`what_sends_to_every_run_has_a_reason`): after fifty sweeps without one, thirty days
   back, or after five that succeeded without one, as those before this rule did. That is 30 days of runs, and the token
   of a job has a
   [limit of requests for each hour](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api).

   It is proved over any number of runs and of sweeps, whichever line each of them reads, that a run which ended is dealt
   with or left to the next sweep (`no_end_is_lost`, `what_is_left_is_dealt_with_or_left`), and that a sweep which reads
   on from the line of one that dealt with it does not look into it again
   (`what_was_dealt_with_is_not_looked_into_again`). It asks one thing of GitHub: what it lists or writes at all, it does
   within an hour. The longest that was seen is five seconds. And the first of these sweeps, the one that found no line,
   looks thirty days back: no run that ended before that is named. However long after the end a later one looks, the
   sweeps before it did not lose it.

   A person can start an old sweep again. It has the same end of the same run then, and the last line says that this one
   was dealt with. The sweep keeps its place among the runs of the file, and the next one reads the last hundred of
   them. So with fifty or more after it (`FAR`, section `duty`) it does nothing, and says again what it read. The runner
   cuts a message after 4,096 characters. The oldest of the ends that were dealt with give way first, and the next sweep
   looks into such a run again. A sweep that leaves more than a line can name says so and ends red without the line:
   more than 289 runs, or 98 when each waits until a time.

   The last sweep is a run of this file on `main`, by one of its two events, and each of these facts is read again on
   what GitHub gives. Of several it is the one that ended last. The log has the words of an error that this program found,
   such as "a run without its commit", and only the kind of any other: its words can be GitHub's, and a line of a log can
   be a command.

   *GitHub can give no answer about a run that this program can read*, for a while or for good. That stops no other run.
   The sweep names the run and ends red, and its line says since when (section `refused`). Each later one reads the run
   again and is green. After 30 days, as long as GitHub starts a run again, one more is red: a person looks at the run,
   and no sweep reads it any more (`what_is_refused_for_good_is_told`). However many sweeps read on from the line of the
   first one, one of them at most is red for it (`one_more_fails_at_most`).

   One bound stays. A run that ended more than 35 days after it was created, and whose end woke no sweep, is named to
   nobody. GitHub runs it again no more.

   *GitHub can give a run by its number as it was before its end*: it goes on, or is at an attempt before that one. Such
   an answer is none. The run is held (section `given`, `an_older_answer_is_asked_again`), until GitHub runs it again no
   more, 30 days after it was created: a person is told then (`an_end_that_never_comes_is_told`). A run that GitHub has
   no more was deleted. The log says so, and no sweep is red for it.

   *A run is judged on the jobs of the attempt that ended, each as it ended*, since 25 December. GitHub gives the end of
   a run, its jobs and what it says of a job in three answers, and each can be older than the one before. The list has no
   job, one without its end, or those of the attempt before. Or a job was cancelled, or failed, and does not say yet
   why. The program took such a list for the whole. It found no cause, the sweep succeeded, and every later one passed
   the run over. Each job now says of which attempt it is, when it ended and why (section `entry`), and one of them did
   not pass (section `listed`). Until GitHub says so, nothing is decided on the list. The run is held as one that waits
   for another run is, and the next sweep reads it again (`what_is_to_come_is_held`,
   `what_is_to_come_is_looked_at_again`). A run with a job of a later attempt was started again since, though GitHub
   still says that the one before ended. It is left to the end of the later one, and nobody is told that the jobs of the
   one before were never listed (`what_was_started_again_is_left`). The later attempt has no job at all for its first one
   to four seconds (56 runs, 25 December 2026). A sweep that asks in these, after the hour of the one before, cannot tell
   it from a list that never comes, and tells a person once for nothing. The end of the later attempt is dealt with as
   any other.

   A job that did not pass says why in an annotation of the level `failure`, on it or on the job of which it is a copy.
   On 25 December the last 60 runs that failed and 25 that were cancelled were read in each of the three repositories:
   1,005 jobs that failed or were cancelled. The 666 that a machine ran, or that waited for one, all have it. The 339
   that never came to the queue have none, and no number of a machine, not even 0. So a job that has such a number and
   does not say why is not listed as it ended. A copy, which ended before its attempt began, has neither: until GitHub
   lists its original, it is not listed as it ended either (`what_has_no_original_yet_is_unsettled`). A warning does not
   say why: a step writes one while the job goes on. One
   thing cannot be told here: a step can write a `failure` and go on, as actions/checkout does for an attempt after which
   it succeeds. While that one stands alone, the job looks as it ended.

   Some runs never have such a list. On 25 December, of the 2,028 runs of the three repositories that a sweep looks
   into, 2,014 had each job of the attempt that ended with its end. Ten had no job: the run 30157313780 is one, whose
   first two attempts have two jobs and the third none. Four had one still in the queue, as the run 43089411736. So
   GitHub has an hour to give the list, from the end of the run, or of its wait for one that waited (`LISTED`). Six
   runs that were watched as they ended had theirs within five seconds, and an hour is far more.

   After the hour the jobs that are listed as they ended are judged. One that has a cause starts, whatever became of the
   one that never ends (`what_starts_was_listed_as_it_ended`). It starts alone: the request for every failed job is made
   only when each job is listed as it ended (`all_failed_were_listed_as_they_ended`), for it could start one of which
   nothing is known. When none has a cause, the log says that a person looks at the run (`what_never_comes_is_told`),
   and no sweep holds it any more (`what_never_comes_is_let_go`). Nobody is told of a run that nobody waits for
   (`what_nobody_waits_for_is_left`), nor of one that somebody cancelled (`what_is_called_off_is_told_to_nobody`). One
   thing is not known: nobody has tried whether GitHub starts a job of a run that has another one in the queue for good.
   If it refuses, a person is told as for each other refusal.

   A copy of a job has the number of the attempt that copied it (run 51537229102), so an attempt that ran a part of the
   jobs has a list like any other. One thing cannot be told: a list that lacks some jobs, while one that it has did not
   pass, looks whole.

   Two more causes start a job again since 24 December. The failed runs of 24 November to 24 December were read, job by
   job, in the three repositories that share this program (87 here, 376 of `ai-architect-mcp-spec`, 478 of
   `architect-os`).
   - *GitHub lost the job.* Its machine went away or was shut down in the middle of a step, GitHub cancelled it for an
     "internal error" of its own, or its first step that failed is one that only asks for something (a checkout, an
     artifact, a signature, the image of an action) and wrote, at its last attempt, that no service answered. Seven jobs
     ended so in that month, and five on 25 July by an internal error. The step that fails is a fact that GitHub gives,
     and the names come from the workflow files, so there is no list to keep. What such a step writes tells a silence
     from a refusal: a version of an action that is not there, or a file to send that no step made, is a failure of the
     change, and asking again would not cure it. The words count for the step that wrote them alone. A step that went on
     after a silence wrote so too, and GitHub gives the annotations of a job together, without their step. Their level
     does not say it: actions/checkout writes an attempt after which it succeeds as a `failure`. So
     `scripts/ci_job_log.py` finds each one again in the log of the job, where its number is that of the line in the log
     of its step, and compares the time of that line with those of the steps. Only what the step wrote after it asked for
     the last time counts: a silence at first and a refusal in the end is a refusal, and when the lines of that last
     attempt are not found, nothing starts. Those lines are one text, so one that was refused in it is no silence for the
     others. Nothing starts either when nobody can say which step wrote it: the log is gone, the line is not where its
     number says, or two steps ran in that one second. GitHub has a log no more when it answers 410, for one past its
     time (the job 105359430004 of this repository, of September), and when it answers 404 (the job 149208933733 of
     `architect-os`, two weeks old). The words of a silence are looked for (`NO_SERVICE`), not those of a refusal: each
     action refuses in words of its own, while the network and a status 5xx read the same everywhere, in the seven jobs
     too. A text that ends every failure is no evidence of a silence: the reason beside it is, or nothing starts
     (*The words of a silence*, below). A text that nobody has seen leaves the job to a person, and so does an annotation
     without a text. The steps of a composite action are one step for GitHub. That of `.github/actions/rattle-leg`
     compiles too, so its failure is no loss. The commands in it that ask say themselves that nobody answered (below),
     and the jobs that use it take and leave its artifact in steps of their own. The step that pulls the image of an
     action annotates "Docker pull failed with exit code 1", and docker says why in the log alone: nothing but docker
     writes there, so its lines after the last attempt count beside the annotation. A step that judges the change and fails first makes the failure that of the change, whatever fails after it.
     The first loss starts again at once; in a run that was started again already it waits. In a run of a fork the names
     of the steps are those that its author chose, and GitHub asks for no new agreement when a run starts again: there a
     job is lost only when GitHub says so of its machine.
   - *What the job asked did not answer.* 30 reviews ended without an answer of the model, 22 of them on a limit of the
     Claude account that their log names, and two merges on an `HTTP 502` of GitHub. The job writes one fixed word:
     `scripts/ci_session_failure.py` reads it from the trace of a session, and a program writes it when GitHub was
     silent (`scripts/ci_no_answer.py`). A refusal, which a wait does not change, writes none: a status from 400 to 499 or
     an error of GraphQL, such as a wrong credential or a missing permission. Those that ask to come back count as a
     silence: a limit, which GitHub answers with 403 as well as 429, comments that come too quickly, a request that took
     too long, a merge under which `main` or the head moved, one that GitHub still works on, and one whose required
     check has not ended. An error of GraphQL that says that GitHub itself failed is a silence too. An answer is that of
     a limit when its words, `retry-after` or `x-ratelimit-remaining: 0` say so. Nothing waits for the end of a limit on
     a machine, for it can be an hour away: the job starts again later, as after any silence. A failure of git is a
     silence when git writes that no service answered it, by the same words as a step, and when the server sent nothing
     for a minute, the limit that `scripts/ci_git.py` sets. The word is written as well for a merge for which `main`,
     the Pipeline and the pull request stayed the same in none of the judgements of a run (ADR-0065, point 18). It
     counts on `main` alone. A job of a pull request is what its author wrote. A tag starts `release.yml`, which
     publishes, and somebody reads what it left before it goes on. A session that writes in its checkout can change the
     programs there, so `claude.yml` keeps the text of this one from before the session, in the runner.

   *The words of a silence.* The review of pull request 661 found that "Failed to resolve action download info" is
   written for an action that is not there, for a private one and for one that a policy refuses. Each word of
   `NO_SERVICE` was then looked for in the source of the program that writes it, or measured against a server that
   refuses, on 24 and 25 December 2026. `scripts/ci_github.py` names the files and the commits. These are the words that
   a refusal is written with too. `test_ci_evidence_of_a_silence.py` holds each one twice: the refusal, which starts
   nothing, and the silence, which starts the job again.

   | Text | What else is written so | What counts for a silence |
   |---|---|---|
   | "Failed to resolve action download info", of the runner | An action or a version that is not there, a private one, a policy that refuses it: the runner's own comment lists them, and only a 422 has a message of its own | The reason that the runner annotates just before: the text of a status 500, 502, 503, 504 or 429 alone ("Service Unavailable"), a rate limit, or one of .NET for a request that was not answered. "Not Found" and "Forbidden" are not |
   | "Failed to download archive … after N attempts", "… after N retries" | Any status but 403 and 404 is asked for three times, 401, 410 and 422 too; the store of an artifact is asked five times after any error, and the reason is written nowhere | The reason beside it, as above. "Artifact download failed after 5 retries" alone starts nothing |
   | "Can't use 'tar -xzf' extract archive file" | A disk that is full, or a page of HTML in place of an archive | What tar says in the same line: an archive that ended before its end |
   | "Docker pull failed with exit code N" | Every reason of docker: an image or a tag that is not there, one that is not public | What docker says after the last attempt: a status 5xx or 429, a limit, a time that ran out, a connection that failed, or a registry that gave the index of the image and then has not what the index names |
   | "Could not resolve host", "Unknown host", `ENOTFOUND`, "error connecting to", "Name or service not known (…)" | A name that does not exist, which a change can write | The name is that of a service that the steps ask (`SERVICES`). "Temporary failure in name resolution" and `EAI_AGAIN` count for any name: the server of names says so itself. A proxy has no such name |
   | A status 5xx | 501 and 505 refuse the method and the version of the request (RFC 9110, 15.6.2 and 15.6.6) | Every other one |
   | "gnutls_handshake() failed", "GnuTLS recv error" | An alert: the server refuses the handshake (-12) | An error of the pull or push function, and the numbers -9, -54 and -110 |
   | curl's (56) and (92), "was not closed cleanly", "http2 error" | An alert of TLS that comes with the first answer, as "certificate required"; an end of HTTP/2 that asks for HTTP/1.1 or for another cipher (RFC 9113, section 7) | Anything else, and the alert "internal error", which is the server's own |
   | "Broken pipe", `EPIPE` | A local program that ended: "write /dev/stdout: broken pipe" | The words by which ssh, curl and Go say it of a connection. Node has one text for both, so `EPIPE` alone counts for nothing |
   | "Received disconnect from … :11" | A server that ends the session because of who asks: 11 says only that it ended it (RFC 4253, section 11.1) | 7, 10 and 12: no such service, a connection that was lost, too many of them |
   | "hung up unexpectedly" | A push that is bigger than the server admits | The same words without "pack exceeds maximum allowed size" |
   | "expected 'packfile'" | The answer has another line there, and git shows it: ", received …" | The answer ended there |
   | "error creating signing certificate", "… tlog entry", "… timestamp" | A refusal, with its status: " - (400) Bad Request" | The text alone, which is that of a connection that failed, or a status 5xx or 429 |

   The others are written when no whole answer came: a connection that was refused, reset or closed, a time that ran
   out, an answer that ended early, and the statuses above. A refusal can stand beside one of them, and it decides
   (below). "error retrieving identity token" is one of them: without the permission the action writes another text.

   One case stays that no text tells apart. The jobs 138688353540 of this repository and 138678334331 of
   `ai-architect-mcp-spec` failed on 24 November because `ghcr.io` gave the index of an image and answered "not found"
   for the image that the index names. It had given it the day before, and gives it today. A registry whose owner deleted
   that image answers the same, for good. The two answers of the registry do not agree, so it counts as a silence: the
   job starts again, waits each time as long as its run has lasted, and ends by GitHub's own limits. An image or a tag
   that is not there is refused before that, in other words, and starts nothing.

   *A step that asks a service with a command of its own* says the word too. `scripts/ci_silence.py` starts the command
   and leaves it its input, its output and its exit code. When the command failed, the program reads what it wrote of its
   errors, and writes the word if no service answered. `scripts/ci_github.py` alone has the texts of the tools, and
   `scripts/ci_no_answer.py` those of a refusal and what GitHub writes beside a status. They tell a silence from a
   refusal for these commands, for the steps that only ask, and for the programs of the merge and of the pins.
   - What ended the command decides. A tool that asks more than once writes how each time ended, so the last status
     decides before the words, and a warning that comes before another attempt is not read.
   - Some words are a refusal whatever the tool says of the network beside them, and a person has to see them: a
     certificate that does not hold, a host key that is not known, a file that is not the one of its digest, a rule of
     the repository that refuses a push, what the server said before it closed the connection, an alert of TLS, and a
     crate or a package that came and does not build.
   - Only a command that asks is started so. A build, a test or a judgement can write any text, and its failure is that
     of the change. So a step that compiles takes its packages, its tools and its crates first, with commands that do
     nothing else (`cargo fetch`), and a proof the modules of Bazel (`--nobuild`). `cargo install` does both. It is
     started so for two tools that no change names, `cargo-llvm-cov` and `cargo-fuzz`, and cargo says by itself when one
     of them does not compile.
   - A step of a pull request writes the word as well, and nothing reads it there: the job waits for a person, or for the
     next commit.
   - The job `tag` has the key that writes tags, so it checks out nothing. `admission` gives it as a value this program
     and the one that publishes the tags (`scripts/ci_release_tags.py`).
     A push that GitHub received whole and could not record ("Internal Server Error", "fatal error in commit_refs") is a
     silence too. The next attempt finds the tags that this one pushed. After a push that failed the job asks which tags
     are there. What git wrote of the push is written in each case, and a refusal of it stays one when that question
     gets no answer.
   - `scripts/check_marketplace_pins.py` asks by itself, and judges what it reads. It writes the word when all that is
     wrong is that nobody answered, about the MCP registry or about a plugin of another repository, for a stale pin would
     be stale at the next attempt too (`rattle/registry_version`, ADR-0064).
   - The tests play each of these steps with a silence and a refusal of each of its calls.
     `test_ci_no_answer_of_a_step.py` also reads the workflows, the actions and the scripts for the shell, and refuses a
     command that asks a service without the program. It knows the tools that `COMMANDS` names there, with any option
     before the word that asks. A tool with another name has to be added to it. The same test names the actions that are
     not GitHub's.
   - The word counts whichever step of the job wrote it, so a step that went on after a silence would start the job again
     for what a later one judged. None does: that test refuses a command of this kind before `||`, `&&` or `&`, or as a
     condition, and `continue-on-error` on any step or job.

   Some steps ask, and a person starts them again:
   - *Every step of `release.yml`.* It runs on a tag, where the word does not count. The script that verifies the draft
     (`scripts/verify_staged_release.sh`) writes it for what it downloads, so the log says that nobody answered. A job
     of the workflow that GitHub lost starts again, as any other. What is there already is kept or replaced: the release of the
     tag is found, draft or public, an asset of the same name is replaced, and no second release is made.
     `publish_verified_release` puts the release back to a draft when it stops before its end, also when GitHub made it
     public and that answer was lost. If it cannot, it says so. Two things ask for a person. The downloads that check a
     digest or an attestation judge the release, and one text can hold both answers. The registry refuses a version
     that it has, so a second attempt fails after a publication whose answer was lost, and somebody has to read what
     the registry serves. A run that is started by hand for a tag takes the files of that tag, which can be older than
     the program.
   - *`cargo audit`*, which writes one text when its server is down and when it is refused (measured on 24 December
     2026 with 0.22.2). `cargo deny` reads the same advisories before it, and says the word.
   - *The library that the build script of `lbug` downloads*, in the middle of a compilation. `build-cache.yml` keeps it
     with what the crates were compiled to.
   - *An action of somebody else*: `github/codeql-action` and `ossf/scorecard-action`. Each scans too, so a failure
     of its step is not known to be a silence.
   - *The provenance of the binary*, which the launcher checks with `gh attestation verify`: it has one message for
     a signature that does not hold and for a service that did not answer.
   - *An answer that was cut and had not said its length.* The tool takes it for whole, and it is then a file with
     another digest or a text that cannot be read.
   - *A compiler that is public with other files* than those that this run built: a public release is never changed.

   Nothing is done twice by starting again. The jobs that write do so in the same way at each attempt, and take what is
   there already or stop at it: a merge that was made, a tag, a release. Three did not, and do now. A job that posts the
   comments of a review looks for the last ones that it posted under the same title, and posts those that are missing.
   The job that closes the issues of a merge says on each of them first which pull request resolves it, and closes it
   then. That comment is what the next attempt knows it by: it closes one that is said and still open, and says nothing
   twice. One that is closed gets no comment: somebody closed it, or this job did for another pull request. One that was
   closed or opened again since that merge stays as it is, whoever did it. The rule is proved for any number of attempts
   that are cut (`rattle/after_merge`, section `closing`). The job is alone in a group for its pull request, so two runs
   that come to one merge do not both close and write. The one that publishes the compiler
   (`scripts/publish_rattle_toolchain.sh`) removes the draft that a cut attempt left, and is done when the release is
   public with its files. It makes the draft, uploads each file and publishes with one call of the API for each.
   `gh release create` makes the same calls, and deletes the release when the answer to the last one is lost, although it
   is public then (gh 2.89, `pkg/cmd/release/create/create.go`). One job is apart: the session of
   `claude.yml` may write in the repository as it sees fit, a branch, a pull request, a comment. It starts again only
   when that session did not begin, which the steps of the job say. That it used no tool is not enough: its action
   writes to the issue before the session does, makes a branch of its own at each attempt, and does not show the
   session what was written after the request. Once it began, a person looks at what is there. A test derives this list
   from the workflows (`ACTS`): each session with a permission to write.

   A run that waits starts again once it has waited as long as it lasts already. The wait doubles, so a limit of any
   length is met without a number for it.

   Somebody waits for a run in these cases (`scripts/ci_run_awaited.py`, section `run` of `rattle/job_retry`). One of a
   pull request, a fork's too, or a review of one: while that pull request is open, on that head. It is looked for
   by the number that GitHub writes in a Pipeline, for a branch can have a closed one and an open one on the same head.
   In a run without a number, and for a review, it is looked for by its branch and its head: another branch can be put
   on the same commit, and says nothing of this one. A request to Claude: while
   its issue, or its pull request, is open. Any other run of this repository, on `main` or on a tag: always. Never when a
   newer run stands for it (section `newer`): `pipeline.yml` lets the last run of a pull request cancel the one before,
   others that of a ref, and an older one that is started again would be the last. A branch can have a pull request
   into each base, and none cancels the run of another: the number that GitHub writes in each Pipeline tells them apart.

   GitHub does not always write it: a Pipeline that did not start, or whose file calls no proof, names no pull request,
   and CodeQL never does. Any other names it from the queue on, and a run without a number does not get one later. The
   group of concurrency holds the number, and no fact that GitHub gives says which it was. So such a newer run is never
   taken for one that stands for the older. While it goes on it could be of the same group, where the older one, started
   again, would stop it: the older one waits for its end (`held`). Once it has ended, nothing is left to stop, and the
   older one starts, the oldest first when several wait. If both are of one group the newer one, started after it, stops
   it in its turn. The sweep names the run that waits and those it waits for. It never drops it: it leaves its number to
   the next sweep, and so does each after it, until the run starts or nobody waits for it. When the other run fails, its
   end wakes the sweep. When it succeeds, or its first attempt is cancelled, nothing does, and the older one waits for
   the next sweep that anything starts. The schedule asks for one each hour, and GitHub gives fewer: on 24 December 2026
   at 14:52 and 20:41, and at 01:22 the next day. So that wait can last for hours. It is accepted: a wake for
   each run that succeeds would be a job for each of them. The merge of a pull request waits for such a run by the same
   rule (ADR-0065, point 17).
9. **What a called workflow says is asked for, never assumed.** GitHub drops the outputs of a called run that ends
   cancelled. `merge` and `tag` read the commit of `rattle-proof.yml` and are red when there is none (ADR-0062, point
   14).
10. **A merge makes no other pull request late.** One waits for `main` only when the merge of the two would have
    decisions that neither `main` nor the run of the pull request has (ADR-0062, point 16). A rule that asks every
    branch to be up to date would start the tests of all the open pull requests again at each merge.

### The interval of the cache

A key changes with `Cargo.lock` and with the files that configure the compiler (`rust-toolchain.toml`,
`.cargo/config.toml`, `ci.json`). Between the change and the next run, each pull request compiles what the last entry of
the same compiler lacks, or everything when the compiler changed.

| Quantity | Value | Source |
| --- | --- | --- |
| Changes of a key, λ | 7 in 16 days, 3 of them of the compiler: 0.018 an hour | `git log origin/main` on those files, 8 to 23 December 2026 |
| Runs of the Pipeline for pull requests, ρ | 123 in the same days: 0.32 an hour | GitHub's list of runs |
| Compiled again by one such run, t | 7 min at most: `unit-build` 4, `e2e` 3 | "Results"; the Linux build of release v0.14.0 |
| A run that finds the three keys, b | three machines for 20 s: 1 min | the checkout and one lookup |

A run every T hours costs b/T, and the wait for an entry λρtT/2 on average. The sum is least at T = √(2b/λρt) = 7 hours.
The schedule asks for 6, the nearest that divides a day. GitHub starts fewer runs than are asked for: every two hours
asked for, it gave one every 7.7 hours in the median, which stays at that optimum. GitHub evicts an entry that nobody
read for 7 days, 28 times the interval; the next run finds it missing and writes it.

No check is dropped or weakened, and no limit was raised.

### The pipelines are this repository's own

`pipeline.yml`, `pipeline-post-merge.yml` and `pipeline-after-merge.yml` were first rendered from a template of
zetetic-team-subagents, and say in their first line that they are now files of this repository (ADR-0062). Rendering
them again would undo points 3 to 6, and the tests of the stages would fail.

## What was not chosen

- **Larger caps.** A thousand in place of 256 moves the failure to the next repository.
- **A cursor that the server keeps.** An offset over a sorted list needs no state, and survives a restart of the server.
- **Splitting the crate** so that less is compiled for a change. The tests of the library are most of the suite, and
  they compile with the crate that holds them.
- **Giving `e2e` the binary of `environment`.** Its lints and its documentation tests need the compiled library, which
  the binary alone does not give; the two jobs run side by side, so it would save machine time and no waiting.

## Results

Release builds of the commit before this change and of this one, on the graph of architect-os at `bce0db44` (68,809
nodes) and on generated Rust files. Linux container, four processors shared with other work, so only the ratios count.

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
| `check_security_gates`, 1,000 symbols | 29.8 s, an answer of 1.9 MB | 0.2 s (ADR-0062), pages |
| Index of a function with 200 statements of the same kind | 4.3 s | 1.1 s |
| Index of a function with 1,000 of them (110 KB) | more than 100 s | 1.5 s |
| Index of a function with 2,000 of them | not measured | 2.2 s |
| Index of a file of 2,000 pairs of functions (828 KB) | 13.3 s | 5.3 s |

With pages alone, `check_security_gates` took 18.3 s: it asked its questions one symbol at a time. ADR-0062, of the same
change, reads the facts of all the symbols at once.

Each correction has a test with an input past the old bound, which failed before. The ones that measure time compare the
same work at two sizes: four times the input takes less than eight times the time.

The `unit` stage ran as the workflow runs it, on the same container: compiled once, then each of the five parts and the
report in a target directory that held the package of programs only. The build took 4 min without a cache, the package
is 211 MB, a part took 4 to 7 min on processors shared with other work, 2,870 tests passed, 15 were ignored (ADR-0066 has given each a result since), none failed,
and the report read the five parts as one run with 94 % of the lines covered.

## What only a hosted run can prove

- The published library of LadybugDB on `ubuntu-24.04-arm`: the experiment ran on x86-64.
- The durations below, the reading by a pull request of a cache that the schedule wrote, the promotion of a binary, and
  the new start of a job that had no machine.

| Run | Measured before | Expected now | From which measured parts |
| --- | --- | --- | --- |
| Pipeline of a pull request | 15 to 60 min | 13 min | the longest of `unit` (build 5.7, a shard 4, report 1.5) and Windows (8.6 to 11.8), after `contract` |
| The same, when an input of the proof changed (ADR-0062, ADR-0064) | the proof of one program, 12.5 min in each run | not known: about 45 min, estimated in ADR-0064 for a container that did other work too | the proof of thirty programs, which runs beside `unit` |
| Release, binaries promoted | 25 min | 5 to 6 min | Linux on ARM is built: 2.3 min for v0.14.0; bill of materials 1.5, bundle and publication 1.5 |
| Release, nothing to promote | 25 min | 8 to 9 min | the same, with Windows built: 5.8 min |
| Fuzz, each night | 36 to 49 min | 17 to 29 min | the same nights without 20 min of C++ |

Runs of 25 December 2026, which have ended, give three of these answers:

- the Pipeline of a pull request whose proof had to be made took 13 min 18 s, 12 min 44 s of them the job of the proof
  beside the tests (run 51694656600);
- the release 0.17.0, with the binaries for Linux x86-64, macOS and Windows taken from the tests of `main`, took
  5 min 27 s (run 51706951505), where 0.16.0 took 25 min 6 s;
- two jobs on `main` got no macOS machine. Their run ended at 02:03:32, was started again at 02:03:50 by nobody but
  `job-retry.yml`, and succeeded at 02:08:20 (run 51703929510, attempts 1 and 2).

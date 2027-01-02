# Evaluation and measurements

Each figure on this page names the test or file it comes from and the date
it was measured. Figures from different dates or engine versions are not
comparable with each other.

## Contents

- [Graph tools compared with a Grep/Glob/Read baseline](#graph-tools-compared-with-a-grepglobread-baseline)
- [Calls of Java compared with a compiler](#calls-of-java-compared-with-a-compiler)
- [Indexing cost on a real repository](#indexing-cost-on-a-real-repository)
- [Bulk insert strategies](#bulk-insert-strategies)
- [Search index size](#search-index-size)
- [Synthetic 500-file fixture](#synthetic-500-file-fixture)

## Graph tools compared with a Grep/Glob/Read baseline

This offline retrieval evaluation compares graph queries with a fixed
substring-search and full-file-read protocol on an authored four-language
corpus (Python, TypeScript, Go, Rust): 20 questions across five capability
dimensions. [`PRE_REGISTRATION.md`](../benchmarks/eval_headtohead/PRE_REGISTRATION.md)
records the hypotheses and protocol, committed before the first run. The
results below are the post-#92 run in
[`results.json`](../benchmarks/eval_headtohead/results.json); earlier runs are
saved beside it. [`MANIFEST.md`](../benchmarks/eval_headtohead/MANIFEST.md)
has the provenance, and [`reproduce.sh`](../benchmarks/eval_headtohead/reproduce.sh)
the command. The evaluation is deterministic and needs no API key or external
corpus; building it requires the Rust toolchain and dependencies.

| Metric (mean ± sample stdev, n=20) | Graph tools | Grep/Glob/Read baseline | Source field |
|---|---:|---:|---|
| Retrieval precision | 1.00 ± 0.00 | 0.65 ± 0.33 | `aggregate.{graph,explorer}.precision` |
| Retrieval recall | 1.00 ± 0.00 | 1.00 ± 0.00 | `aggregate.*.recall` |
| Payload token proxy | 43.14 ± 17.26 | 550.36 ± 330.28 | `aggregate.*.tokens` |
| Modeled tool calls | 1.00 ± 0.00 | 5.20 ± 1.64 | `aggregate.*.tool_calls` |
| Mean per-question token ratio (baseline / graph) | 14.26x | | `aggregate.token_ratio_explorer_over_graph.mean` |
| Mean per-question tool-call ratio | 5.20x | | `aggregate.toolcall_ratio_explorer_over_graph.mean` |

All four hypotheses, H1 to H4, are supported in the current run under this
protocol. The original run falsified H4: graph recall was 0.825 against 1.00.
Its five losses (`go-D3`, `go-D4`, `rs-D2`, `rs-D4`, `ts-D4`) remain in
`raw_results.2026-07-26-pre-fix-87.json`, and fixes #87 and #92 closed those
gaps. The corpus informed those fixes, so the current result is a regression
benchmark on the code the fixes were written against.

Costs are modeled from payload sizes; no AI-client bill or tool trace was
observed. The graph leg serializes a benchmark-specific compact envelope of symbol
identities, and the baseline counts its substring-hit transcript plus the full
matching files. Both use a payload-size / 4 token proxy. Each graph question
is assigned one call; each baseline question is assigned two calls plus one
per matching file. Indexing, client prompts, actual MCP response envelopes and
model reasoning are excluded. The 14.26x figure is a mean of per-question
ratios; dividing the aggregate payload volumes gives 12.76x, a different
statistic. The optional answer-quality judge (`AP_EVAL_JUDGE_CMD`) did not
run. These measurements establish file-retrieval results and protocol costs.
AI-agent success, hallucination reduction and real-world token savings were
not measured.

The payload token proxy is therefore not a session cost, and no token saving
is claimed for real sessions. An independent audit of v0.14.0 (issue #451, macOS arm64)
measured real `get_impact` answers at 400 to 1,070 tokens on its own corpus
(this envelope averages 43 over the benchmark questions, a different corpus
and version, so the two are not a like-for-like ratio), found `git grep`
output smaller than the graph answer on 4 of 5 questions, and measured the
tool prompt at 7.6k tokens (`core`) to 16.7k (`full`). The audit's break-even
of 15 to 33 questions per session divides that prompt by about 507 tokens per
question, which is this benchmark's gap (550.36 − 43.14), not a measured
saving. On the audit's five questions grep output was smaller on four; the
audit gives no summed difference, so whether the prompt cost is ever recovered
against grep is not established. Those figures come from the audit and have
not been reproduced by a script in this repository.

`benchmarks/token_surface` renders representative responses through the
handlers' own `token_surface::render_list`, but neither real end-to-end handler
responses nor the tool prompt are measured in this repository yet. No energy
or CO2 figure is derived either: this repository measures no joules, and a
token count does not convert to watt-hours. The aim
remains that a question which one structural query answers does not need a model
to read the files again.

## Calls of Java compared with a compiler

Measured on 2027-01-01 with the release binary of ADR-0067. Twelve public
applications (3,265 to 114,578 lines) were compiled, and the calls that `javac`
writes in the bytecode were compared with the graph by file, name and line. The
resolver was tuned on these twelve, so the figures are those of a regression
test, not of a repository that it never saw. The program that compares is not
in this repository.

| | `c68b015`, before | ADR-0067 |
|---|---:|---:|
| Calls found | 45.79 % | 99.89 % (30,094 of 30,128) |
| Edges that are right | 68.26 % | 99.94 % (30,105 of 30,124) |
| `exact` answers that are wrong | 1,406 | 0 |
| `exact` answers that are right | 1,111 | 3,814 |

Twenty-five other public applications were measured with the same
program. The resolver was not tuned on them, but they served to choose between its
versions, so they are not a final test either.

| | 0.17.0 | ADR-0067 |
|---|---:|---:|
| Calls found | 32.49 % | 99.63 % (113,624 of 114,043; 99.4 to 99.9 at 95 %) |
| Edges that are right | 63.27 % | 99.58 % (113,798 of 114,283) |
| `exact` answers that are wrong | 5,243 of 8,497 | 42 of 11,577 (0.36 %) |

Of the 42, 30 miss a caller that only generated code holds, 4 miss a call that
the source writes, and 8 name a caller that does not call.

The final test is two other sets of public repositories, on which no version of
the program had run. Each was measured once, with the program built from
`e6d6a2f`. The order and the conditions were written before the measure. 0.17.0 was measured after it, for the column of comparison.
The intervals at 95 % resample the repositories.

| 268 repositories, 591,211 calls | 0.17.0 | ADR-0067 |
|---|---:|---:|
| Calls found | 41.22 % (243,684) | 99.17 % (586,279; 98.3 to 99.7) |
| Edges that are right | 70.69 % (245,324 of 347,047) | 99.80 % (589,459 of 590,660; 99.7 to 99.9) |
| Methods whose every caller is found | 45.66 % (113,174 of 247,865) | 98.92 % (245,182 of 247,865; 98.0 to 99.6) |
| `exact` answers that are wrong | 39,223 of 70,994 (55.25 %) | 69 of 93,867 (0.07 %) |

| 25 repositories, 85,429 calls | 0.17.0 | ADR-0067 |
|---|---:|---:|
| Calls found | 47.35 % (40,454) | 98.78 % (84,386; 96.2 to 99.9) |
| Edges that are right | 70.45 % (40,640 of 57,687) | 99.96 % (84,805 of 84,838; 99.9 to 100.0) |
| Methods whose every caller is found | 55.34 % (19,213 of 34,721) | 97.52 % (33,859 of 34,721; 93.1 to 99.8) |
| `exact` answers that are wrong | 3,150 of 5,950 | 0 of 7,474 |

The calls counted are those of the class files that `javac` wrote, whether the
index read their source or not: a source that it does not read, such as one over
1 MiB or with a syntax tree of more than 512 levels, counts with its calls as
missed.

Of the 69 wrong `exact` answers, 54 miss a caller that only generated code
holds, 11 miss a call that the source writes, and 4 name a caller that does not
call. They are in 15 of the 263 repositories that got an `exact` answer. The
errors of one repository go together, so the upper bound of the rate at 95 % is
0.29 % with the correlation that was fixed before the measure (0.19), and 0.13 %
with the one that these repositories show (0.02). A rate below 0.1 % is not
proved.

Reviews of the pull request, and generated programs, then corrected the
program. Most of the faults were a call that could be certain and wrong, in code
that these sets rarely hold. The corrected program was run again on each set:

| Run again with the corrected program | Calls found | Edges that are right | `exact` answers that are wrong |
|---|---:|---:|---:|
| the 268 repositories | 586,368 of 591,211 (99.18 %) | 589,548 of 590,663 (99.81 %) | 67 of 90,006 (0.07 %) |
| the last 25 repositories | 84,386 of 85,429 (98.78 %) | 84,805 of 84,839 (99.96 %) | 0 of 7,472 |
| the other 25 repositories | 113,626 of 114,043 (99.63 %) | 113,800 of 114,283 (99.58 %) | 37 of 11,115 (0.33 %) |

These are second runs, so they are not a final test: they show that the
corrections lost nothing there. The row of the 268 is the program of `62d1dd3`.
The commits after it bound what a hostile file may cost, and correct what a
`break` reaches, which `equals` a record has, and what a configuration of Gradle
or an exclusion puts before the compiler. They were not measured on it;
the twelve repositories had the same figures up to `057468d`. The 67 are in 14 repositories, and the upper
bound of their rate at 95 % is 0.29 %, or 0.13 % with the correlation that these
repositories show. No correction was chosen from these sets. The
twelve repositories have the figures of the first table, which had 4,104 right
`exact` answers before the corrections. Most of those lost since are in one
repository, whose first list of versions is not in it.

The generated programs look for what the repositories do not hold. Each is a
small program made of overloads, raw types, wildcards, lambdas and references,
and `javac` 21 says what each call means. They found errors again and again while
the program was corrected, and each of those is a test. The program was then run
on nineteen new batches: 61,580 programs held 2,731,854 answers that it called
certain, and 5 were wrong, about 2 in a million. After the corrections of the last
review it was run on nine more: 29,424 programs, 1,355,362 certain answers, none
wrong; and with `62d1dd3` on six more: 21,136 programs, 994,431 certain answers,
one wrong. That one and the first of the five had the same cause, a `break` that
`javac` does not hold reachable where the specification does. It is corrected, and
48 statements that `javac` 21 compiled are the test. The other four are open:

| What the source writes | The program takes | `javac` takes |
|---|---|---|
| `h6(c ? () -> { } : b ? () -> h0(s) : () -> { })` | `h0(Object)` | `h0(X)`, `X extends CharSequence` |
| `f(n())` after an anonymous class on one line | `<X> f(X)` | `f(C2)` |
| `h1(i, cmp(null))` | `h1(Integer, UnaryOperator<String>)` | `h1(int, Number)` |
| `h6(new Q1().st(y -> { return l.isEmpty(); }), 1)` | `<X> h6(Number, X)` | `h6(Long, float)` |

The batches just before showed two more, where the program and `javac` take one
overload each: `h1(x -> h2(c), ..)` between `h2(C1<?>)` and `h2(Object)`, and
`h0(q, q)` between `<X> h0(Object, X)` and `<X> h0(X, Map<String, X>)`, with
`var q = l.stream().collect(toMap(y -> y, y -> go.get()))`. They are open too.
A rate on such programs says
nothing of real code, which is simpler. The generator is not in this repository.

The calls that a compiler inserts without a text (364 of them, mostly an
implicit `super()`) are not in the figures of the twelve and have no edge. Among these, the lowest
precision of a repository is 97.24 %: it holds a generated copy of classes that
its other modules generate again at each build.
[ADR-0067](adr/ADR-0067-a-java-call-is-bound-by-the-rules-of-its-compiler.md)
has the rules and what they leave out.

## Indexing cost on a real repository

Issue #448. The baseline comes from 2026-11-10 at main `72bc505`, with one
run per row (n=1, no variance estimate). Only the default node count has
been updated. The baseline used a Linux x86_64 cloud container (4 vCPU Intel Xeon
@ 2.10 GHz, 15 GiB RAM), rustc 1.95.0, release build with lbug 0.21.2 built
from source (`LBUG_BUILD_FROM_SOURCE=1 ZSTD_SYS_USE_PKG_CONFIG=1`, as CI did
then). Corpus: django tag `5.1.3` (commit `69bf08e3`, 6,824 tracked
files, of which `index_codebase` reported 6,748 as indexed), shallow clone.

| `full_ast` | Wall time | Peak RSS | Graph on disk | Nodes | Edges |
|---|---:|---:|---:|---:|---:|
| `false` (default) | 53 s | 533 MiB | 111 MiB | 219,875 | 219,318 |
| `true` | 747 s | 1,531 MiB | 1,091 MiB | 4,270,311 | 4,266,921 |

The default node count reflects the [2026-12-21 Linux run at `6c9d414`](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/50875309518/job/157048843064).
It indexed 6,748 files with 219,875 nodes and 219,318 edges in 29 s
(528 MiB peak RSS, 109 MiB on disk). The resource baselines above are unchanged.
On the same corpus, `query_graph` found 156,156 `CallSite` nodes with v0.15.0
and 156,157 with `6c9d414`. Both graphs contain the `dynamicModule` constant.
The latter also records the [dynamic import in its initializer](https://github.com/django/django/blob/69bf08e3a32492998871eb91ad84b3c8d8117180/tests/staticfiles_tests/project/documents/cached/module.js#L14)
as a call site.

At `72bc505` the default graph had 219,874 nodes. The full-AST layer added
4,050,437 nodes, 94.9 % of the `true` graph, comprising
4,047,603 `AstNode` rows (94.8 %) and 2,834 `FileContent` rows, counted with
`query_graph` (`MATCH (n:AstNode) RETURN count(n)`). The `AstNode` share
matches the 94.7 % the 2026-10-10 audit found on release v0.14.0 (macOS
arm64: 480 s, 1.7 GB resident, 1.2 GB graph, with the layer always on). The
audit has no row without the layer and ran on another machine, so only that
node share is comparable with it, not the times or sizes.

Procedure: one MCP stdio session per row (`--profile full`), `initialize`,
then one `tools/call` of `index_codebase` with `path` the django checkout,
a fresh empty `output_dir`, `"full": true` and the row's `full_ast`. Wall
time is measured around that call. Peak RSS is `ru_maxrss` from
`getrusage(RUSAGE_CHILDREN)` in the driver after the server exits; each row
ran in its own driver process whose only child was the server, so it is the
server's peak. Disk is `du -sm <output_dir>/graph`.

The `e2e` job of the Pipeline re-runs the `false` row with the same
procedure (`scripts/check_index_cost.py`, issue #448) on the binary it has
just built: the node count must equal that of the table above, and wall time,
peak RSS and graph size must stay under twice its figures, a ceiling below
the smallest gap the 2026-10-10 audit reported (peak memory, 3.2 times). The
runner is not the table's machine, so only the node count is compared
exactly. Re-run on 2026-11-23 at `8c1a9ff` on a 4-vCPU Linux x86_64
container: 6,748 files, 219,874 nodes, 219,318 edges, 44 s, 541 MiB peak RSS,
114 MiB on disk. The `true` row (twelve minutes) is not re-run.

## Bulk insert strategies

Re-measured on 2026-07-28 with `lbug 0.18`, rustc 1.95.0, macOS 26.5.1 arm64,
by re-running the nine compile-and-run probes in
[`tests/lbug_bulk_investigation.rs`](../tests/lbug_bulk_investigation.rs)
(`cargo test --release --test suite lbug_bulk_investigation:: -- --nocapture`, 199
edges per strategy). The ranking matches the original run on `lbug 0.15.3`;
the absolute figures are not comparable across the two runs, because both the
engine version and the machine changed. The crate now depends on `lbug 0.20`,
and this table has not been re-measured on it.

| Strategy | ms/edge |
|---|---|
| Raw string per edge (naive) | 9.658 |
| Prepared statement, no transaction | 6.924 |
| `BEGIN TRANSACTION` + prepared + `COMMIT` | 0.328 |
| UNWIND + typed `LogicalType::Struct` | 0.127 |

The chosen path (UNWIND with a typed struct) is 76 times faster than the naive
one in this measurement. A first version used `LogicalType::Any`, which fails
the binder; the typed struct form works. Prepared statements are cached in a
`RefCell<HashMap<query, PreparedStatement>>` on the `GraphStore`. Clustering
fills one in-memory `HashMap<id, label>` in a single pass, which replaced a
per-node Cypher round-trip (`probe_node_label_for_process`).

## Search index size

The sparse TF-IDF index replaced a dense `N × V × 4B` matrix. The README of
April 2026 reported it 30.5 times smaller on this codebase (108 KB against
3.2 MB); its size grows with the number of non-zero terms instead of the
vocabulary size. The measuring test is
[`tests/tfidf_size_report.rs`](../tests/tfidf_size_report.rs), which indexes
the crate's own `src/` and prints the index size. Its output was not
committed, and the figure has not been re-measured since.

## Synthetic 500-file fixture

[`tests/scalability_bench.rs`](../tests/scalability_bench.rs) generates 500
Rust files (about 10K lines), indexes them end to end, and fails if the run
takes 60 seconds or more. The README of April 2026 reported about 38 seconds
for index, resolve, cluster and search index together; that figure was not
committed with its conditions and has not been re-measured.

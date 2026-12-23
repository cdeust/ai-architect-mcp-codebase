# ADR-0062: every fact behind the verdict comes from a proof

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `rattle/`; `src/decisions/`; `scripts/ci_rattle.sh`; `scripts/proof_inputs.py`;
`scripts/proof_record.py`; `.github/workflows/rattle-proof.yml`; `scripts/proved_sources.py`;
`src/graph_store/by_name.rs`; ADR-0059, whose rows "the printing of the table" and "the nine
facts are right" this record replaces; ADR-0061 (size decides the work);
ADR-0064 (the other decisions of the server and those of the CI, proved the same way).

## Context

- ADR-0059 proves the rule of the verdict and says that two steps are not proved: the
  printing of the table, and the nine facts that the verdict reads.
- On 23 December the owner asked for both.
- The nine facts were code in six modules: comparisons, lists of conditions, sums over a
  syntax tree, an algorithm on a graph. Each had tests of examples.
- A table answers for a finite number of combinations. A fact is about any number of rows:
  edges, symbols, nodes of a tree. So a table alone cannot hold it.

## Decision

1. **The printing is in the theorem.** `main` of each program builds the bytes and writes
   them. `rattle/decision_table` proves that a run which ends with status 0 has written
   exactly `specs.table`, and that it makes no other call than those writes. `reads_back`
   proves that the rule by which the server reads a table (the first line that begins with
   the section and the cells) gives the decision's own answer, for every table whose
   sections have different names.
2. **What a fact asks of one row is a table.** Ten programs answer for the verdict and its
   facts, and each prints one file of `src/decisions/`. The server reads the cells from the graph, the diff or the
   source and looks the answer up. A missing row is an error, never a default answer.
3. **What a fact says of all rows is a theorem of any length.** `rattle/row_rules` proves
   that a tally is over its limit exactly when more rows count than the limit. Each program
   states its fact with it: found exactly when some row counts, or more rows than the limit.
4. **What loops is the proved text.** The tally and the sums over a syntax tree are Rattle
   functions with contracts. The server compiles the same text without the lines that only
   the prover reads. `scripts/proved_sources.py` makes the copies. It only leaves lines out,
   and the stage compares them each time.
5. **The components of a graph come with a certificate.** Tarjan's algorithm stays plain
   Rust, and nothing relies on it. It gives two trees for each component, one that leads
   from a root to every node and one that leads back. The server asks a table about each
   edge and each node. The theorems say that if all pass, two nodes have the same component
   exactly when each reaches the other, in a graph of any size. A certificate that fails is
   an error of the call. The method is that of R. M. McConnell, K. Mehlhorn, S. Näher and
   P. Schweitzer, "Certifying algorithms", Computer Science Review 5(2), 119–161, 2011,
   [doi:10.1016/j.cosrev.2010.09.009](https://doi.org/10.1016/j.cosrev.2010.09.009).
6. **Each table of the graph is read once in a call,** whatever the number of changed
   symbols. The names are joined with `UNWIND`.
7. **What is proved is what the commit holds, and nothing in it turns the proof off.**
   `scripts/proof_inputs.py` takes the inputs of the proof (`rattle/`, the tables, the pins, the
   scripts, the workflow of point 10) from git, with the mode, the path and the digest of each,
   and writes them to a folder of their own. That is what Bazel gets. An input that is a link or
   another repository stops the stage, and so does a file that is not in the commit or differs
   from it. The rules of Rattle have `proved = False` and `axioms`, and a module can be patched.
   So each `BUILD.bazel` and `MODULE.bazel` has to be, byte for byte, the text that the script
   writes, `MODULE.bazel.lock` the one whose digest it holds, and every other file of `rattle/` a
   source, a specification, a proof or a weakened set. Bazel reads no `.bazelrc`.
8. **What `main` has proved is not proved again.** The digest of that list names a record. An
   artifact of this name only says which run to look at, and nothing in it is read. The run
   counts if GitHub says six things of it: it is of this repository, of the branch `main`,
   started by the schedule, of the workflow `rattle-proof.yml`; one attempt of its job `proof`
   made the proof and succeeded; and the tree of its commit holds the same inputs, each with the
   same mode and digest. A run that found a record made no proof: it skips the step that keeps
   one, and GitHub says so in the same job. The rule is a table that `rattle/proof_record`
   proved (ADR-0064).
9. **A change never says of itself that it need not be proved.** The question of point 8, the
   programs that it runs and the table that it reads are those that `main` holds: the script
   takes them from the first parent of the commit, into a folder of their own. It asks only for
   a commit of `main`, or for the merge that GitHub tries for a pull request into `main`, since
   the parent of another commit may be of the same branch. When `main` lacks one of these files,
   or the commit changes one, the proof is made. So the name of a record, a digest of the files
   of the commit, covers the files that judge as well: they are the same. No table spares a
   proof alone: without a run that was kept, and after any error, everything is proved.
10. **One workflow leaves the records.** `rattle-proof.yml` runs on a schedule of `main`. Its one
    job runs the script and nothing else, so its success is that of the proof.
11. **A verdict asks for the proof of its own commit.** The script gives the commit it answered
    for. The job `merge`, and the job `tag` in both workflows, are red when it is another one
    or none, for example because a change of `ci.json` no longer starts the script.

### What was not chosen

- **A closed walk through each component as its certificate.** It can be quadratic. A path of
  n/2 nodes that ends in n/2 branches, each back to the start, needs n/2 × n/2 steps. The
  two trees take one edge and one depth per node.
- **Tables for the tally and for the comparison of two numbers.** The first version had them:
  a comparison went through one table of digits, driven by a loop that was itself not proved.
  The comparison of two machine numbers is now that of rustc, which is trusted anyway.
- **A cache of the CI for the record.** The caches of a pull request are its own, and
  `actions/cache/restore` looks there first and doesn't say where it found one. A pull
  request could write a false record in one commit and hide it in the next. A run started by
  `workflow_run` can't write the caches of `main`
  ([GitHub's documentation](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#cache-access-for-low-trust-workflow-triggers)),
  and the pipeline after a merge is such a run. The record is an artifact.
- **The question in the version of the pull request.** It was so at first. A pull request that
  turns `needed` into `done` in one line of the table then had no proof, no comparison of the
  tables and no weakened set, and a green job.
- **A record of the pipeline after a merge.** GitHub gives such a run the commit that was
  `main` before the merge, not the one it tests. Run 51241980748 has the `head_sha` 963daadf
  and tested f5083d22; run 51260595767 has f5083d22 and tested 2c012621. So nothing that
  GitHub says of the run names the files it proved. The run could write that in its artifact,
  but any run can write that.
- **A record of the pipeline on a push.** The commit is right, but a merge by the resolver
  starts no such run: the last one before this change is of 22 December, 09:22 UTC. The
  success of `regression` is also that of its other commands, and it doesn't say that the proof
  was among them.
- **An `IN` list for the names.** On the graph of architect-os, with its 4,579 functions, a
  match with `IN` took 96 ms for 1,000 names and 1,463 ms for 20,000. Joined with `UNWIND`
  it took 67 ms and 804 ms, nearly all of it to parse the list.
- **A program for the lists of words** (the kinds of syntax nodes, the words of visibility,
  the names that suggest authentication). To say that `if_statement` is a branch in Go is to
  read an input. No specification says it better than the list.

## What the proof covers, and what it does not

"Any number" means that the theorem holds for lists, trees or graphs of any size.

| Step | Assurance | Where |
|---|---|---|
| The verdict, for its 512 combinations | Proved | `verify_verdict`: `passes_only_clean`, `clean_passes`, `blocking_blocks`, `blocks_only_on_blocking`, `is_monotone` |
| The printing of every table | Proved | `decision_table`: `is_printing`, `is_printed`, `has_stopped` |
| How a table is read back | Proved for the rule | `decision_table`: `reads_back`; each program's `reads_…` |
| `dangling_reference` | Proved, any number of edges | `dangling_reference`: `dangles_only_without_target`, `without_target_dangles`, `found_is_some_edge`, `some_edge_is_found` |
| `new_cycle` | Proved, graphs of any size | `new_cycle`: `mutual_is_one_component`, `one_component_is_mutual`, `new_has_several_and_was_none`, `several_and_was_none_is_new`, `found_is_some_component`, `some_component_is_found` |
| `security_failed` | Proved, any number of symbols | `security_gates`: `grave_fails`, `failing_is_grave`, `found_is_some_symbol`, `some_symbol_is_found`, and one theorem or more for each gate |
| `doc_contradicted` | Proved, any number of claims | `doc_claims`: `contradicted_count_is_never_true`, `count_never_true_is_contradicted`, the same for variants and visibility, `found_is_some_claim`, `some_claim_is_found` |
| `scope_incomplete` | Proved | `change_scope`: `incomplete_without_selector`, `no_selector_is_incomplete` |
| `over_threshold` | Proved, trees of any size | `complexity`: `measures_a_tree`, `over_exceeds_one`, `one_that_exceeds_is_over`, `found_is_some_function`, `some_function_is_found` |
| `cloned` | Proved, any number of spans | `cloned`: `shared_has_a_place`, `apart_has_no_place`, `kept_are_apart`, `only_the_nearest_can_have_it`, `reported_is_some_shape`, `some_shape_is_reported` |
| `dead_symbol` | Proved, any number of symbols | `dead_symbol`: `dead_has_no_use`, `no_use_is_dead`, `found_is_more_than_the_limit`, `not_found_is_within_the_limit` |
| `god_node` | Proved, any number of symbols | `god_node`: `new_is_beyond_and_had_none`, `beyond_and_had_none_is_new`, `found_is_more_than_the_limit`, `not_found_is_within_the_limit` |
| The tally and the sums | Proved | contracts of `over_limit`, `measure`, `compare` |
| The committed tables and copies are the proved ones | Compared byte for byte | `scripts/ci_rattle.sh` |

No decision behind the verdict is left without a proof. The others are in ADR-0064. These are
not decisions, and are not proved:

- **The inputs.** What a row of the graph says, which lines a diff touches, the kind of a
  syntax node, the words that a list holds. The parser and the resolver can be wrong, and
  the accuracy benchmark of this repository measures how often. This covers the quartiles
  behind the fence of `god_node`, whose arithmetic has tests against R, and the hash that
  gives two pieces of code the same shape.
- **The Rust between a row and a table.** It names the cells, asks one question per row and
  stops at the first error. `Table::answer` has a test that reads every row of every table,
  which is all that it can be asked. `select`, the walk of a syntax tree and the check of a
  certificate are loops that visit each item once. Tests show that none is skipped, on
  examples and on all graphs of four nodes. A theorem can't: these loops run over closures,
  the nodes of tree-sitter and rows of the graph store, and Rattle proves only code whose
  types it has a specification for. To copy the items into a type of its own first takes one
  more loop of the same kind.
- **One property of syntax trees.** The search for clones is linear because two nodes of a
  tree lie one in the other or apart. `only_the_nearest_can_have_it` assumes it.
- **The trusted base.** The Rattle compiler at its pinned digest, with its proof checker.
  rustc, which has to read the copied loops as Rattle does: they use slices, `match`,
  comparisons and saturating sums on 64-bit numbers.

## Two rules that were wrong

Both were on `main`. Each has a test that failed before the correction.

- **A function that calls itself counted as a cycle of several nodes** if its name had a
  comma, as in the twin `#[cfg(any(unix, windows))]`. The check counted commas in a joined
  text. The verdict was `block`. Components are now lists of nodes
  (`a_function_that_calls_itself_is_no_cycle_whatever_its_name`).
- **The keyword of a branch counted as a second branch.** In tree-sitter the word `if` is a
  node of its own, below `if_expression`, and its kind is the name of Ruby's whole statement.
  So `if`, `while`, `for`, `else` and `case` counted twice, one level deeper the second time.
  `over_threshold` was found on functions that are within their thresholds. A word now counts
  only where the grammar has no node for its branch, such as the `else` of an `if` in Go,
  Java and Kotlin or the guard of a `match`. Those places are listed from the grammars
  (`a_branch_counts_once_in_every_language`,
  `a_keyword_counts_where_no_other_node_stands_for_its_branch`).

## Results

Measured on 23 December 2026 in a Linux container with 4 CPUs that other work was using as
well (load average between 12 and 28), so the times are upper bounds.

**The proof.** `scripts/ci_rattle.sh` ran whole on these ten programs, with no proof kept from
an earlier run. ADR-0064 gives the numbers for the programs of today. It exited 0 after 31 min 43 s. Of that, 29 min 11 s went on one `bazel build`
of all the programs, and most of the rest on the five weakened sets, each refused at the
theorems it names. The ten tables were the committed files, byte for byte. For comparison,
one program took 12 min 33 s on `ubuntu-latest`, a machine that did nothing else (run
51151197640). The two times come from different machines, so they don't say what nine more
programs cost; the first run of this change on `ubuntu-latest` will. The build used up to
9.0 GB of memory, for the theorem of Rattle's own `core` library. An earlier attempt was
killed there when a test suite ran beside it in the same 16 GB, so the stage needs a machine
to itself. Bazel's registry can't be reached from this container. Its files came from a local
copy, which Bazel checks against the digests of `rattle/MODULE.bazel.lock`.

When `main` has proved the same files, the stage only looks for the record: the check of the
copied sources takes 0.06 s, and there are four requests to GitHub for the first run that may
count: the list, the run, its jobs, its tree. No run has left a record yet, because the
workflow starts once it is on `main`. That path is tested with GitHub replaced
(`scripts/tests/test_proof_record.py`).

**The interval of the schedule.** The method is that of ADR-0061, "The interval of the cache".
Between a change of an input on `main` and its record, each pull request proves again what
`main` holds. A run every T hours that finds its record costs b/T, and the wait costs λρtT/2.

| Quantity | Value | Source |
|---|---|---|
| Changes of an input on `main`, λ | 0.018 an hour | assumed equal to that of the cache keys: the proof came to `main` on 23 December, too late for a rate of its own |
| Runs of the Pipeline for pull requests, ρ | 0.32 an hour | ADR-0061 |
| The proof, t | 45 min | the estimate of ADR-0064 |
| A run that finds its record, b | 30 s | the checkout and four requests |

The sum is least at T = √(2b/λρt) = 2 hours, and the schedule asks for that. GitHub gave one run
every 7.7 hours in the median to a schedule of two hours (ADR-0061), so the wait will be longer
than the best one. It costs machine time and never a check: without a record, everything is
proved.

**The answers.** A build of `main` before this change and one after it were compared on three
calls of `verify_codebase_changes`, between commits `b297e1b` and `2c01262` of this
repository: one each way, and one with thresholds of 1. The three verdicts are the same.
Every other field is the same except the complexity of functions, which is never higher than
before. In the call with thresholds of 1, the sum of `cyclomatic` over the 139 functions went
from 738 to 541, and that of `cognitive` from 963 to 501. With the normal thresholds, 14
functions over them became 7 one way, and 18 became 7 the other way. The 5,200 flags of
`check_security_gates` for 2,119 symbols are the same, in the same order. So are the verdicts
of 2,093 claims about documents.

**The time of a call.** Milliseconds, release builds:

| Call | Before | After |
|---|---|---|
| `check_security_gates` on the graph of architect-os, 1 symbol | 29 | 55 to 112 |
| the same, 100 symbols | 1,602 | 56 to 129 |
| the same, 1,000 symbols | 18,937 | 114 to 187 |
| the same, 4,000 symbols | not measured | 331 to 436 |
| `verify_codebase_changes`, from `b297e1b` to `2c01262` | 31,637 to 45,994 | 1,747 to 2,287 |

The range is that of three calls in a row. A call for one symbol now reads the same tables as
a call for a thousand, which costs it some 50 ms. `a_thousand_symbols_take_as_many_queries_as_one`
and `claims_on_a_hundred_files_take_as_many_queries_as_on_one` count the queries.

## Consequences

- A change of a rule starts in `rattle/`: the specification, the code, the properties, then
  the output committed as the new table. The stage refuses a table that its
  program doesn't print.
- Five patches in `rattle/weakened/` make every program wrong in one place. The stage
  requires the checker to refuse each, at the file that the patch names: the rule against its
  specification, the printing, the meaning (rule and specification changed together), and the
  code and the meaning of the two libraries. A theorem that says nothing would accept one.
- An answer of `codebase_verify` can carry an error where it had a verdict: when a table lacks
  a row or a certificate fails. Neither can happen with the committed tables and a right
  algorithm, and neither may pass for a verdict.
- `regression` reads the list of artifacts, and the event, the jobs and the tree of a run. Its
  token has `actions: read` and `contents: read` for it. If GitHub doesn't answer, everything
  is proved.
- An artifact lives 90 days. If no input changes for that long, the next run of the schedule
  proves again and leaves a new record.
- A change of an input proves everything in its pull request, once more after the merge, and
  once in the schedule. The proof runs beside the tests, so nothing waits for it but the merge.
- `pipeline.yml` and `pipeline-post-merge.yml` come from a template of zetetic-team-subagents.
  The output `proved` of `regression`, its checkout of two commits and the checks of point 11
  have to be in it as well, or a new rendering removes them, and
  `scripts/tests/test_ci_rattle.py` fails.
- After a merge that changes one of the files of point 9, the schedule proves again each time,
  until another commit is on `main`: the parent holds the other version. Pull requests are
  spared by the first of these records.
- `scripts/ci_rattle.sh` and the workflows run in the version of the pull request, as every check
  of `regression` does. A pull request that rewrites them can make its own run green. That is a
  change of a program, which the review reads, and no longer one cell of a table.
- A new program needs a `BUILD.bazel` with the text of `build_file` in `scripts/proof_inputs.py`.
  A new version of Rattle needs a new `MODULE.bazel.lock`, and its digest there.

**Rollback:** revert the pull request. The tables and the rules are only in this repository.
The record of a run is found by a digest that no other version has.

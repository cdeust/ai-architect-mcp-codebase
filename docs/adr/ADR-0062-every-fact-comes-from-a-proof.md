# ADR-0062: every fact behind the verdict comes from a proof

**Status:** Accepted. The gate, points 1 to 3 and 7 to 18, came to `main` first and by itself, so that what it covers
was proved before its delivery. Points 4 to 6 came with the programs of the server.
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `rattle/`; `rattle/surface.json`; `src/decisions/`; `scripts/ci_rattle.sh`;
`scripts/proof_inputs.py`; `scripts/proof_record.py`; `scripts/ci_git.py`;
`.github/workflows/rattle-proof.yml` and `rattle-record.yml`; `scripts/proved_sources.py`;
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
   and `regression` compares them each time.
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
   scripts, the workflows of point 13) from git, with the mode, the path and the digest of each,
   and writes them to a folder of their own. That is what Bazel gets. The rules of Rattle have
   `proved = False` and `axioms`, and a module can be patched, so whether the files are proved at
   all is a decision too: the section `export` of `rattle/proof_record`. It asks seven facts, and
   each has to hold.
   - *files*: each is a file, in a place that the script names, and is what the commit holds. A
     link, another repository or a file beside the commit is refused, and so is an input that is
     missing.
   - *builds*: each `BUILD.bazel` is, byte for byte, the text that the script writes.
   - *toolchain*: the pins say where Bazel and Rattle come from, each with its digest, and
     `.bazelversion` is that Bazel. Bazel reads no `.bazelrc`.
   - *modules*: `MODULE.bazel` is the text of the script, and its lock the one whose digest it holds.
   - *claims*: point 11. *weakened*: point 12. *surface*: the list of point 17 has what the proof
     reads, and names nothing that the commit lacks.

   Each fact is asked of every file. A refusal names every file at fault, not the first one.
8. **What `main` has proved is not proved again.** A proof leaves a record: an attestation, signed
   with the certificate that GitHub gives one job
   ([GitHub's documentation](https://docs.github.com/en/actions/concepts/security/artifact-attestations)).
   - *What it is about* is the manifest of the proof: the path, the mode and the digest of each file
     that judges, the workflows and the scripts, and of each file that is judged. The proof also
     refuses a list of what decides (point 17) that names a path the commit doesn't have, so the
     manifest says which of its paths are there.
   - *What it says* is that manifest whole, the commit that was tested, the commit whose files
     judged, and the run, the attempt and the job that proved.
   - *Who signs it* is the job `sign` of `rattle-record.yml`, once the job of the proof has
     succeeded. It runs no program of `rattle/`. It reads the files of its own commit, and takes of
     the proof the commit and the attempt, which that job wrote before it ran any program. Only the
     schedule of `main` starts this workflow, and none can call it, so no other run gets a
     certificate with its name.

   `gh attestation verify` checks the signature and the certificate. Five facts then decide, in the
   section `receipt` of `rattle/proof_record`: it is of this kind; the certificate is that of this
   workflow file on `main`, on a machine of GitHub; the run that it says proved is the run of the
   certificate, by the job `proof / proof`, in the attempt of the certificate or one before it; the
   two commits are those of the certificate; and its manifest is that of the commit under
   judgement. A record that lacks a part keeps nothing, and neither does an answer that is none.
9. **A change never says of itself that it need not be proved.** The question of point 8, the
   programs that it runs and the table that it reads are those that `main` holds: the workflow
   checks them out beside the commit, and starts them from there. They answer only for a commit
   that has the same ones. When `main` lacks one of these files, or the commit changes one, the
   proof is made. The files that judge are in the manifest too, so a proof by another workflow or
   another script is the proof of something else. No table spares a proof alone: without a record
   that was kept, and after any error, everything is proved.
10. **The proof is a job of its own, and what it builds has no token in reach.** Bazel's sandbox
    is no guard here. On `ubuntu-latest` it is `processwrapper-sandbox`, for all 54 processes of
    [the proof of one program](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/51151197640/job/157971858325).
    It arranges the files, and leaves the environment, the processes and the network in reach
    ([Bazel's documentation](https://bazel.build/docs/sandboxing)). `unset` leaves a variable in
    `/proc/<parent>/environ`. So the job of `rattle-proof.yml` has two steps. The first has the
    token: it names the commit and the attempt, asks for the record, and starts no file of the
    commit. The second builds and runs programs of the commit, and is given nothing. What the job
    gives was written by the first step. Of the second it takes only whether it succeeded.
11. **A program is proved to keep the claim of a printer, and no other.** A theorem of `main`
    says what a program may do, and the program is run once it is proved. If the program could
    choose the claim, it could be proved to send a file away. So `proofs/Guarantee.antt` has to
    be, byte for byte once the name of the program is replaced, the text whose digest
    `scripts/proof_inputs.py` holds: it writes its table on the standard output, and makes no
    other call to the system. `proofs/Lib.antt` has to begin with the lines that name that claim,
    since one that is not named is not checked. `decision_table/specs/Lib.antt`, which says what
    printing is, is held in the same way. The pinned Rattle refuses two files for one module and
    a crate with the name of one of its own, so no second file stands for any of these. Another
    honest claim gets its digest there, once it was read.
12. **A weakened set changes the sources of the commit and nothing else.** `patch` can create a
    file, follow a path out of its folder, and hand a script to `ed`. Before anything runs,
    `git apply --numstat` and `--summary` say what each set changes. It has to be `.rt` and
    `.antt` files that the commit holds, with no creation, removal, new name or new mode.
    `git apply` then makes the change, so the program that was asked is the one that acts.
13. **One workflow proves, for every caller.** `pipeline.yml` and `pipeline-post-merge.yml` call
    `rattle-proof.yml` for the commit they judge, beside the tests. `rattle-record.yml` calls it for
    `main`, and is the only one that signs. Point 21 says where the job takes the commit from.
14. **A verdict asks for the proof of its own commit.** The job `merge`, and the job `tag` in both
    workflows, need the job `proof`, and are red when it answered for another commit or for none.
    The resolver asks for `proof / proof` among the jobs that succeeded.
15. **One merge at a time.** The end of each Pipeline and of each review starts a resolver, and
    two could merge at once. The second would have judged by the tables that `main` had before
    the first. The job `resolve` is now alone in its group, reads the rules of `main` when its
    turn comes, and `queue: max` keeps those that wait: without it GitHub cancels all but the last
    ([changelog, 7 May 2026](https://github.blog/changelog/2026-05-07-github-actions-concurrency-groups-now-allow-larger-queues)).
    A hundred can wait. That bound is GitHub's. A run that it cancels past it merges nothing, and
    three things start the merge again: a new run of the Pipeline, a new review of the head, or the
    same run started again. The last holds here because a resolver keeps nothing of an earlier
    attempt. Its event names the run that woke it, and it asks GitHub for the pull request, its
    reviews, its threads and `main` as they are then. It refuses only a run of the Pipeline that has
    a newer attempt. It cannot tell a merge of its own earlier attempt from one of another run, so
    it tests the merge commit again unless a run of `main` does: a commit can be tested twice, and
    none goes untested because the run that merged it stopped before the tests. In architect-os a
    merge job that is started again merges nothing, by design, and only a new run of its resolver does.
16. **A merge is judged on its result, not on what moved.** GitHub pins the head of a merge and not
    its base. Two pull requests that each change a decision could each be proved with the `main` of
    before and both merge: `main` then had a set that nobody proved. So the resolver makes the merge
    itself, with git and the `main` of that moment (`git merge-tree`, in a clone without the
    contents of files, `scripts/ci_git.py`). It looks at what the resulting tree has of the files
    that turn a fact into a decision. The merge goes on when they are those that `main` has now, or
    those that the run of this head judged. If they are neither, it waits. If the two sides
    conflict, or the run does not say what it judged, it waits as well. Git that fails or goes
    silent for a minute is another matter: no new head would change it, so the run ends red, as it
    does when a call of the API fails, and is started again. Each of the two is enough, so a merge goes
    on however far `main` has moved. The question comes first, before anything is asked about the
    review, and again just before the merge, when `main` can have moved: the merge is
    then made anew. The rule is the section `together` of `rattle/merge_gate` (ADR-0064). A merge
    that waits ends green, and its notice names the files and says what starts it again: `main`
    merged into the branch, whose new run judges the two together, and the review of that new
    head. When the pull request has spent its three reviews the notice says that too, and where the
    commits go then (`docs/agent-guidance.md`, rule 3). It is the second exception to
    rule 4 of `docs/agent-guidance.md`.
17. **One list says which files decide.** `rattle/surface.json` has `rattle/`, the folders of
    tables, each reader of a table, each program that asks one, and the workflows that call the
    proof and that merge. A tree is compared by its own list, which is in `rattle/` and so on the
    list itself. A test reads every file of the repository outside the documents and the tests, and
    refuses the list if it lacks a file that names the programs, a table or a reader, or if it has
    one that doesn't (`test_decision_surface.py`).
18. **What the run judged is GitHub's word, not the run's.** GitHub keeps with a run the commit that
    it took each called workflow from (`referenced_workflows`). The Pipeline calls the proof with
    `./`, so from the commit that it tests: the merge that GitHub made of the head into the base.
    The second parent of that commit has to be the tested head. Nothing that runs in the Pipeline
    can write this. If GitHub names no such commit, or two, the merge waits and the notice gives the
    cause.
19. **What merges was tested with a commit of `main`.** The Pipeline runs for a pull request into any
    branch, and GitHub starts no run when the base is changed. A pull request into another branch,
    then given `main` as its base, kept the green run of the two together. Point 16 compares the files
    that decide, and no other: the unit, end-to-end and install jobs had tested code that `main` does
    not have. So the first parent of the commit that the run judged has to be in the history of `main`
    as it is at the merge (`git merge-base --is-ancestor`). It can be any commit there, however old:
    `main` that has moved holds no merge, as before. If it is no commit of `main`, the merge waits, and
    the notice names it and asks for a new head, whose run is of `main`. Every merge asks this, a
    low-risk update of dependencies and a change of the documentation as well: the question is part of
    `together`, before the one about the review. The commit of point 18 is now read for each merge.
20. **What merges was reviewed against the base that it has.** The review reads what the head changes
    in its base, and GitHub starts no review when the base is changed. Once a pull request was approved
    into another branch, then given `main` as its base and run again by the Pipeline, the approval
    still counted: `main` could get the commits of that branch, which the review had not been shown. A
    review now counts only if its run was created after the last event of the pull request whose name
    speaks of its base (`base_ref_changed`; GitHub has it for six pull requests of architect-os in
    December 2026). It is the fact `same_base` of the section `review_run`. The review of a Dependabot
    update needs no such fact: it is made in the run that merges, and is asked for only when the pull
    request goes into `main` (ADR-0063).
21. **No caller chooses the commit that is judged.** The job took its name as an input, and checked out
    what it was given. The callers gave the right one, and the job did not know it: a run in the context
    of `main` writes the caches that its other runs read, and CodeQL said that this one would run any
    commit there (`Cache Poisoning via execution of untrusted code`, check of 5c5a507 on #654). The job
    now judges the commit of its run, which is the merge that GitHub made of a pull request, or a commit
    of `main`. Only the run after a merge has another to judge, since GitHub gives it the one before. Its
    caller names the merge, and the job takes the history of `main`, and no other branch, into its
    checkout before it looks for that name there. Git does not know a commit that `main` does not have.
    A test plays the step on a server that gives any commit by its name, as GitHub does, with a commit
    of another branch (`test_rattle_workflows.py`).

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
  and the pipeline after a merge is such a run.
- **An artifact that names a run, and a reading of that run, its jobs and its tree.** The record was
  this at first. Each answer of GitHub was true, and none of them said which attempt of which job
  had proved which files: that was put together from the name of the artifact, a list of jobs and the
  tree of a commit. A certificate says who signed, in one piece, and what is signed says the rest.
- **A signature in the job of the proof.** Any program that the job runs could ask GitHub for a
  certificate in its name. The job that signs runs none.
- **A signature for each proof of a pull request.** Its run has the workflows of the pull request, so
  its certificate says what the pull request wants. It can only be that of a file of `main`.
- **The question in the version of the pull request.** It was so at first. A pull request that
  turns `needed` into `done` in one line of the table then had no proof, no comparison of the
  tables and no weakened set, and a green job.
- **A record of the pipeline after a merge.** GitHub gives such a run the commit that was
  `main` before the merge, not the one it tests. Run 51241980748 has the `head_sha` 963daadf
  and tested f5083d22; run 51260595767 has f5083d22 and tested 2c012621. So the
  certificate of such a run names a commit that it did not prove.
- **A record of the pipeline on a push.** The commit is right, but a merge by the resolver
  starts no such run: the last one before this change is of 22 December, 09:22 UTC. The
  success of `regression`, which held the proof then, was also that of its other commands, and
  didn't say that the proof was among them.
- **The proof as a command of `regression`.** It was so at first. The job had the token in the
  environment of `ci_regression.sh`, a parent of every program that the proof builds, and one of
  its outputs was written by a script of the pull request.
- **A sandbox of our own around Bazel.** It would be one more thing to trust and to keep right. A
  step without a secret, whose output nobody reads, needs no wall around it.
- **A review of the claim in place of its digest.** A claim that is too wide looks like one that
  is right. The digest moves the question to one line of `scripts/proof_inputs.py`, which no new
  program touches.
- **A branch that has to be up to date with `main` before it merges.** Each merge would make every
  other pull request late, and start its tests again: with n of them open, some n²/2 runs, nearly
  all for changes that have nothing to do with each other. Only two changes of the decisions wait here.
- **A comparison of what the two sides moved.** The first version held a merge when both `main` and
  the pull request had changed an input since the base, and let it go when one side had. Ordinary
  histories refute that. `main` has the change of the pull request when the run judges them, and
  takes it back later beside a change of its own: the pull request brought nothing, by that
  comparison, and the merge gives `main` the two together. `main` moves a file into a folder that
  decides while the pull request edits it at its old path: the pull request changed no such file,
  and the merge does. Both are fixtures now.
- **A run of the Pipeline when the base is changed** (the type `edited`). GitHub sends the same event
  for a new title or description. Each would cancel the run in progress and start another, or give the
  head a green run whose jobs were all skipped. And until that run ends, the green one of the old base
  would merge all the same.
- **The merge that GitHub makes to test a pull request** (`merge_commit_sha`, `mergeable`). It is made
  later than `main` moves, and stays the one with an older `main` until then: on 23 December 2026 a
  pull request of ai-architect-mcp-spec said `mergeable: true` with such a merge.
- **The merge queue of GitHub.** It tests each merge with the ones before it. GitHub gives it to the
  repositories of an organization
  ([GitHub's documentation](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue)),
  and this one belongs to a person.
- **A proof in the job of the resolver, of `main` with the pull request.** It would take the time of
  a whole proof in the one group where every merge waits its turn.
- **The commit from the event, an artifact or an output.** The event and the pull request name the
  base as it was when the event was sent, or as it is now, and not the one that the run was made with.
  Any step of the run can leave an artifact, and a step that runs code of the pull request is one of
  them. An output of a job stays in its run.
- **The gate and every decision of the server in one pull request.** The gate would have judged for the
  first time in the change that it judges. One review would have read 670 files, and GitHub gives the diff of
  a pull request for 300 at most.
- **Sections that no script asks yet.** Six were written: the threads that a person leaves open, the
  review that a run makes itself, and that of a Dependabot update. To deliver them here would have spared a
  second proof of two programs. But a table that nobody reads is dead code, and says of the merge what the
  merge doesn't do. A decision is proved before it is delivered, and delivered with what asks it. Two tests of
  `scripts/tests/test_ci_decisions.py` hold that: a script asks each section of `scripts/decisions/`, and no
  script gives a fact that is always the same.
- **The alert of CodeQL dismissed, or the input given another name.** The three callers of the job gave it
  commits that were safe, so the alert named no way in. But the rule was in the callers, where the next one
  could break it. It is now in the job.
- **The resolver left inside the workflow file.** A table can't be read without a checkout, and a
  resolver half in the file and half in a script would be two copies of its rules. The job `resolve` checks out
  `scripts/` of `main`, as `workflow_run` takes the workflow file from there too.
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
| What it says that some row counts, or none | Proved, any number of rows | `row_rules`: `found_is_some_row`, `some_row_is_found`, `none_counts` |
| The tally and the sums | Proved | contracts of `over_limit`, `measure`, `compare` |
| What a merge gives `main` was judged | Proved, from what git says of three trees | `merge_gate`: `merged_is_mains_or_judged`, `mains_is_enough`, `judged_is_enough`, `neither_is_stale`, `stale_is_neither`, `unread_waits`, `conflict_waits` |
| What merges was tested with a commit of `main` | Proved, from what git says of the history | `merge_gate`: `merged_was_tested_with_main`, `other_base_waits`, `other_base_is_not_mains` |
| What is proved is admitted by all seven facts | Proved | `proof_record`: `exported_has_all`, `all_is_exported`, `one_fault_withholds` |
| A proof is left out only for a record that has all five facts | Proved, any number of records | `proof_record`: `kept_is_a_proof`, `a_proof_is_kept`, `one_doubt_passes_over`, `done_was_proved` |
| The committed tables and copies are the proved ones | Compared byte for byte | `scripts/ci_rattle.sh` |
| What merges was reviewed against the base that it has | Proved, any number of reviews | `merge_gate`: `approval_read_this_change` |
| No merge commit is left untested by a run that may have made it | Proved, any number of runs of `main` | `after_merge`: `own_merge_is_tested`, `again_is_tested_or_covered` |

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
- **What `gh`, git and Sigstore do.** That a signature is GitHub's, that a certificate is that of a job,
  and that `git merge-tree` makes the merge that GitHub makes. The last was measured: the tree of
  git was that of GitHub in each of the 737 squash merges of this repository and of
  ai-architect-mcp-spec (`scripts/ci_git.py`).
- **The moment between the last reading of `main` and the merge.** GitHub takes the head as a
  condition of a merge and nothing about the base. The merges of the resolver come one after the
  other (point 15), so only a person who merges by hand in that second can cross it. A merge by hand
  asks no table at all. The proof of `main` after the merge is then red, and nothing is tagged.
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

**The proof.** An earlier `scripts/ci_rattle.sh` ran whole on these ten programs, with no proof kept from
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

When `main` has proved the same files, the job only looks for the record: two checkouts and one
`gh attestation verify`. No run has signed a record yet, because the workflow starts once it is on
`main`. That path is tested with `gh` replaced: `scripts/tests/played_proof.py` plays the steps of the
workflows with their conditions, and its stand-in for Bazel looks for the token in every process
above it. The real `gh attestation verify` can't run in this container, whose network refuses the
servers that give the roots of trust. The names of its fields were read in the source of gh v2.89.0,
and in the certificate that GitHub gave the release 0.16.0 of this repository. So a hosted run will be
the first to show a real signature verified here. If a field had another name, the record would be
passed over and everything proved.

**The fixtures.** Each refusal of points 7 to 14 has a copy that breaks it, and a test that fails
if the copy passes: `test_ci_rattle.py` (each fact of point 7, and one commit with all of the faults,
which are all named), `test_proof_record.py` (the record, the token, the outputs) and
`test_rattle_workflows.py` (each rule of the two workflows). The records are one of an earlier attempt,
signed by a later one; one of a run after which a file of the proof changed, its workflow for example;
one of the same files; and those that are refused: another run, another attempt, another job, another
commit, another judge, another manifest, another signer, another kind, and each field left out.
`test_ci_proved_together.py` runs the resolver from the event to the merge for points 16 to 19, on
commits that a real git makes and serves: a change of a reader and a change of a table, judged apart, in
either order; a change of documents; a change that `main` took and took back; a file moved into a folder
that decides; a conflict; `main` that moves between the two readings; each way in which the commit
that was judged is not known; and a run with `main` as it was, with another branch, with one that
`main` has taken since by a merge or by a squash, for a change that is reviewed, for one that needs
no review and for the documentation. `test_ci_review_dictates_merge.py` has the reviews of before and
after a change of the base, and `test_ci_merge_receipt.py` a run that merged and is started again.

**The commit that a run judged (point 18).** GitHub's documentation shows `referenced_workflows` and does
not define it, so it was read. Run 51318883230 of ai-architect-mcp-spec, a pull request whose workflow
calls another with `./`, names the commit cbe6ee19 for it, here in its second attempt. The parents
of that commit are 71765c94, a commit of `main`, and 05dfcb76, the head of the run. Git makes the same
tree from the two.

**The time of point 16.** The commits and trees of this repository without the contents of files are
1.7 MB: git fetched them from GitHub in 0.5 s, and made the merge in 0.2 s.

**The interval of the schedule.** The method is that of ADR-0061, "The interval of the cache".
Between a change of an input on `main` and its record, each pull request proves again what
`main` holds. A run every T hours that finds its record costs b/T, and the wait costs λρtT/2.

| Quantity | Value | Source |
|---|---|---|
| Changes of an input on `main`, λ | 0.018 an hour | assumed equal to that of the cache keys: the proof came to `main` on 23 December, too late for a rate of its own |
| Runs of the Pipeline for pull requests, ρ | 0.32 an hour | ADR-0061 |
| The proof, t | 45 min | the estimate of ADR-0064 |
| A run that finds its record, b | 30 s | two checkouts and one question, not measured yet |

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
  the output committed as the new table. The job `proof` refuses a table that its
  program doesn't print.
- Five patches in `rattle/weakened/` make every program wrong in one place. The job
  requires the checker to refuse each, at the file that the patch names: the rule against its
  specification, the printing, the meaning (rule and specification changed together), and the
  code and the meaning of the two libraries. A theorem that says nothing would accept one.
- An answer of `codebase_verify` can carry an error where it had a verdict: when a table lacks
  a row or a certificate fails. Neither can happen with the committed tables and a right
  algorithm, and neither may pass for a verdict.
- The step of the job that asks for the record has a token with `attestations: read` and
  `contents: read`. If GitHub doesn't answer, everything is proved. `regression` has no token any more.
- A record stays until somebody deletes it. Then the next run of the schedule proves again and signs a
  new one. One is signed for each set of files that is proved on `main`, not for each run.
- A record of this public repository is written to the public log of Sigstore too. It holds paths and
  digests of files that anybody can read here, and nothing else.
- A change of an input proves everything in its pull request, once more after the merge, and
  once in the schedule. The proof runs beside the tests, so nothing waits for it but the merge.
- `pipeline.yml` and `pipeline-post-merge.yml` come from a template of zetetic-team-subagents.
  The job `proof`, the checks of point 14 and the group of point 15 have to be in it as well, or a
  new rendering removes them, and `scripts/tests/test_ci_rattle.py` and
  `test_ci_held_merge_is_not_a_failure.py` fail.
- A Pipeline that ran before this change has no job `proof`. The resolver doesn't merge on it: the
  pull request needs a new run, which its next push starts.
- What proves a pull request runs in its own version, as every check does. One that rewrites it can
  make its own run green, so a change of one of these files has to wait for the owner. They are those of
  `rattle/surface.json`: the workflows that prove, sign and merge, the scripts of the proof, the
  resolver with what it imports, and the tables. The list that the resolver holds a merge for is that of
  ADR-0065. Where a file is not on it, only the review stands between such a change and `main`.
- Two pull requests open at once that both change what decides merge one after the other: the second
  needs a run with the first in its branch. It needs a proof of its own if an input of the proof
  changed. No other pull request waits.
- A new file that asks a table belongs on `rattle/surface.json`. `test_decision_surface.py` prints what
  to add.
- A new program needs a `BUILD.bazel` with the text of `build_file` in `scripts/proof_inputs.py`.
  A new version of Rattle needs a new `MODULE.bazel.lock`, and its digest there.

**Rollback:** revert the pull request. The tables and the rules are only in this repository.
A record is kept only for
the very files that it names.

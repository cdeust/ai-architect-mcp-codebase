# ADR-0064: every decision of the server and of the CI is proved before it is delivered

**Status:** Accepted, in two parts. This one has the decisions that the gate and the merge take. Those of the server,
and of the parts of the CI that do not exist here yet, come with what asks them.
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `rattle/`; `src/decisions/`; `scripts/decisions/`; `scripts/ci_decisions.py`; `scripts/ci_steps.py`;
`scripts/ci_rattle.sh`; ADR-0062 (the gate, and the method).

## Context

- The resolver merges without a person. Whether it may is a decision of some thirty facts: the run, its jobs, the pull
  request, the review, the files. They were conditions in Python, in a workflow file of 1,600 lines, with tests of examples.
- On 23 December 2026 the owner decided that the proof of a decision comes before its delivery, never after.
- A test of examples is weakest where these decisions are used: a list of any length.

## Decision

1. **Each decision that the gate, the record and the merge take has a program in `rattle/`,** with its specification, its
   theorems for any number of rows, the proof of its printing and of its reading, and weakened versions that the checker
   must refuse. The method is that of ADR-0062.
2. **The code reads the printed table, and holds no second rule.** The programs of the CI look their answers up in
   `scripts/decisions/`, the server in `src/decisions/`. A caller gathers facts, asks, and acts on the answer. A question
   that the table does not answer is an error, never a default.
3. **A fact that costs a request is asked last.** `scripts/ci_decisions.py` takes a fact as a value or as a function. It
   asks the facts in the order of the header, and stops when every line left has the same answer. So the table also says
   which requests to GitHub are needed.
4. **An answer has a name, and the name says what to do.** The steps of the resolver answer `pass`, `refuse_…` (this run
   merges nothing, and that is an error) or `hold_…` (the merge waits, which is no failure). The sentence that a person
   reads for each is in `scripts/ci_steps.py`, and a test compares its keys with the tables.
5. **One job proves them all.** `scripts/ci_rattle.sh` proves the programs, compares every table with what its program
   prints, and requires a program for each table and a table for each program. What spares that proof is itself a proved
   decision: when `main` has proved the very files of the commit (ADR-0062, points 7 to 14).

## The decisions

Facts are in the order of the columns. What a fact reads is an input: the proof takes it as given. Each section is asked
by the script that the table names, and a test fails when one is asked by none.

### The CI (`scripts/decisions/`)

| Program, section | Facts | Answers | Taken in | Input |
| --- | --- | --- | --- | --- |
| `tested_run` `run` | by_pull_request, completed, succeeded, of_this_repository, of_pipeline, outside_main | `pass`, `refuse_other_event`, `refuse_not_successful`, `refuse_other_repository`, `refuse_other_workflow`, `refuse_other_branch` | `ci_resolver.py` | the run, as GitHub gives it |
| `wake` | of_a_review, completed, succeeded, pipeline_succeeded | `pass`, `refuse_not_successful`, `hold_no_pipeline` | `ci_resolver.py` | the run that woke the resolver |
| `matrices` | environment_full, environment_linux, install_full, install_linux | `all`, `linux_alone`, `environment_inexact`, `install_inexact`, `unlike` | `ci_resolver.py` | the names of the jobs |
| `job` | once, completed, succeeded | `pass`, `refuse_not_once`, `refuse_not_successful` | `ci_resolver.py` | the list of required jobs |
| `coverage` | all_systems, documentation_only | `pass`, `refuse_not_covered` | `ci_resolver.py` | — |
| `identity` | from_here, to_here, to_main, same_head | `pass`, `refuse_other_repository`, `refuse_other_branch`, `hold_head_advanced` | `ci_resolver.py` | the pull request |
| `admission` | some_job_not_green, names_tested, names_proved, same_commit | `pass`, `refuse_not_green`, `refuse_nothing_tested`, `refuse_nothing_proved`, `refuse_other_commit` | `ci_admission.py`, in the job `merge` and in the two jobs `admission`, before a tag | what became of the jobs before it, and the two commits that they name |
| `merge_gate` `readiness` | is_open, ready, title_holds, label_holds | `pass`, `refuse_not_open`, `refuse_title_holds`, `refuse_label_holds` | `ci_resolver.py` | the words that hold a merge |
| `needs` | low_risk | `nothing`, `review` | `ci_resolver.py` | — |
| `together` | read, merges, of_main, keeps_judges, by_mains_judges, is_mains, is_judged | `pass`, `hold_unread`, `hold_conflict`, `hold_other_base`, `hold_owner`, `hold_other_judges`, `hold_stale` | `ci_merge_result.py` | the merge that git makes with `main` as it is then, the commit that GitHub keeps with the run, what `ci_judges.py` names of the files that differ, and what `rattle/surface.json` lists of the three trees |
| `pull_review` `admission` | pull_found, budget_left, asked_again, head_reviewed | `review`, `no pull request`, `budget spent`, `head reviewed` | `ci_review_budget.py` | the open pull requests, their labels and their runs |
| `standing` | taken_up, readable, loss_told | `taken`, `open`, `lost` | `ci_review_later.py` | the results that the reviews kept |
| `scope` | result_whole, results_known, pushed_known, pushed_shown, head_moved | `since`, `whole` | `ci_review_later.py` | what git gives between two heads |
| `reading` | before_shown, same_change, same_base, modified_since, pushed_shown | `read`, `pushed`, `whole` | `ci_review_later.py` | the versions of a file that a review compared |
| `seen` | given_whole, lines_shown | `yes`, `no` | `ci_review_later.py` | — |
| `display` | known_type, readable, removed | `shown`, `named`, `cut` | `ci_review_shown.py` | the first bytes, the name and the mode of a file |
| `complete` | lists_agree, files_shown, controls_found | `yes`, `no` | `ci_review_input.py` | the files that git and GitHub list |
| `verdict` | input_complete, results_known, all_answered, all_approve, blocker_open | `approve`, `block`, `none` | `.github/claude-review/publish.py` | what the sessions answered |
| `explained` | approves, names_blocker, earlier_open | `yes`, `no` | `.github/claude-review/publish.py` | the answer about one part |
| `resumable` | input_complete, all_answered, all_explained | `yes`, `no` | `.github/claude-review/publish.py` | — |
| `loss_carried` | results_known, loss_said | `yes`, `no` | `.github/claude-review/publish.py` | — |
| `leaves` | looked_for, left_before | `yes`, `no` | `ci_review_budget.py` | the artifacts of the attempts before |
| `review_hold` `passed_over` | budget_skipped, budget_ended_well, input_skipped | `yes`, `no` | `ci_review_gate.py` | the jobs of an attempt |
| `review_hold` | awaited, running, made, answered, same_base, approves, others_approve | `pass`, `hold_awaited`, `hold_running`, `hold_unmade`, `hold_unanswered`, `hold_moved`, `hold_blocked`, `hold_others` | `ci_review_gate.py` | the runs of the reviews, and the steps that GitHub writes of them |
| `after_merge` `confirmation` | merged, this_commit | `confirmed`, `not_confirmed` | `ci_resolver.py` | the pull request after the request to merge |
| `push` | by_push, this_commit, of_pipeline, on_main, to_come, completed, said | `counts`, `passed_over` | `ci_resolver.py` | the runs of the commit |
| `after` | merged_before, push_covers, woken_by_review, started_again | `tests`, `covered`, `tested_at_merge` | `ci_resolver.py` | — |
| `dependency_update` `commit` | by_dependabot, committed_by_github, verified, some_update, one_type_each | `counts`, `passed_over` | `ci_merge_policy.py` | the signature, as GitHub checked it |
| `update` | minor, patch | `low`, `not_low` | `ci_merge_policy.py` | the type that Dependabot wrote |
| `file` | of_github, named | `low`, `not_low` | `ci_merge_policy.py` | `low_risk_files` of `ci.json` |
| `change` | by_dependabot, one_commit, commit_counts, some_update_not_low, some_file, some_file_not_low | `low`, `not_low` | `ci_merge_policy.py` | every path that the merge changes in `main`, from git |
| `documentation_only` `part` | ends_badly, has_a_reserved_character, is_a_device | `portable`, `not_portable` | `ci_merge_policy.py` | the names that Windows reserves |
| `path` | in_the_documentation, some_part_not_portable | `documentation`, `code` | `ci_merge_policy.py` | `docs_paths` of `ci.json` |
| `systems` | of_a_pull_request, listed, some_path, some_code | `linux_alone`, `all` | `ci_merge_policy.py`, called by `ci_platforms.py` and the resolver | every path that the tested commit changes in its base, from git |
| `proof_record` `entry` | has_a_place, is_file, is_program | `counted`, `refused` | `proof_inputs.py` | the path and the mode that git lists |
| `export` | files, builds, toolchain, modules, claims, weakened, surface | `exported`, `refused` | `proof_inputs.py` | the bytes of each file, beside the texts and the digests that the script holds |
| `receipt` | this_kind, this_signer, this_run, these_commits, same_files | `kept`, `passed_over` | `proof_record.py` | the statement and the certificate that `gh` verified |
| `proof` | kept | `done`, `needed` | `proof_record.py` | — |

What is proved of them, for any number of runs, jobs, comments, files and records:

- **A merge.** What merges was tested by this repository's own pipeline, on the very commit that merges, and each required
  job is there once and succeeded. What merges without a low risk was approved by the reviews. A missing part never merges.
  What a merge gives `main` of the files that decide is what the run judged, or what `main` has already. Each of the two is
  enough, and neither of them waits (ADR-0062, point 16).
  Its run was judged by the files of `main`, and it changes none of them: a change of a judge is the owner's (point 22).
- **A review (ADR-0065).** An approval is of the whole pull request: every part was answered and approved, none has a
  Blocker, whatever their number, and the input was whole. A file is recorded as shown only when a review was given its
  whole change with its lines. A result that can be read stays open until a review that was given it takes it up, and one
  that is lost blocks. The merge is free only when the last review that was asked for has ended, is of the change as it
  merges now, and approves it, as each other one does that no review was given since.
- **An admission.** A commit is said to be ready, or tagged, only when every job before that step succeeded and the proof
  is of the very commit that they tested. A commit that nobody named is never enough (point 14).
- **The tests of a merge commit.** It goes untested by a run only if a run of `main` tests it, or if another run merged it:
  one that is started again, and may have merged it itself, leaves it to a run of `main` alone.
- **A dependency update.** What merges unread is one commit of Dependabot that GitHub signed; each of its updates is minor
  or a patch, and each of its files is one that `ci.json` names, outside `.github/`.
- **The systems.** Nothing is tested on Linux alone unless git gave every path, each path is documentation, and Windows
  can hold each part of its name. One path of code is enough for the three systems.
- **What is proved.** What is counted is a file in a place that the script names. The files of a commit are proved exactly
  when none of them is a stranger or missing, and the build files, the toolchain, the modules, the claims, the weakened sets
  and the list of what decides are as the script says. One fault of any kind stops the proof.
- **The record of a proof.** The proof is spared exactly when some record is of this kind, signed by the workflow of `main`
  that signs them, says the run and the commits of its own certificate, and is about the same files. One such record is
  enough among any number of others, and without one everything is proved.

## What is not in a table

- **A rule of one yes/no fact that has one use.** A table of two lines says no more than the condition. `needs` and `proof`
  are such tables because a theorem joins each to the step before it: what merges unread, and what is left unproved.
- **The facts themselves,** such as whether a path is on the list of `ci.json`, or which attempt of a job is the last.

## What was not chosen

- **One table for the whole of a merge.** It would have more than thirty facts, and more lines than anybody can read. Each
  step has its own, and the specification of each program joins its steps for the theorems (`merges` in `merge_gate`).
- **The decisions of the CI in Rust,** next to those of the server. The jobs that take them run before anything is compiled,
  and without a toolchain. They read a file with the standard library of Python.
- **A generator run by the build.** The parts that repeat from program to program (the printing of a section, its reading)
  were written by a script outside the repository, and are committed as they are. What is proved is what is read.

## Results

The proof and its times are in ADR-0062.

**The answers.** The tests that say which merge is made, held or refused expect what they expected before, but for what
ADR-0065 changes in the reviews. Two things are new: the merge asks for the job `proof / proof`, and it waits when nobody judged what it gives `main`
(ADR-0062, points 14 and 16). Some of the tests read the source of the resolver in the workflow, or knew a held merge by
the first words of its message. They now call the function, read the table, and look at the type of the error.

## Consequences

- A change of one of these rules starts in `rattle/`: specification, code, theorems, then the printed table. An edit of a
  table alone is refused by the job `proof`, and so is a table without a program.
- `scripts/decisions/` is an input of the merge. The resolver reads it from `main`, like its own programs, and never from the
  pull request.
- The proof says nothing of the inputs. If GitHub says that a job succeeded, the table takes it as given.

**Rollback:** revert the pull request. The tables and the callers change together, and nothing outside this repository reads
them.

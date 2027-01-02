# ADR-0064: every decision of the server and of the CI is proved before it is delivered

**Status:** Accepted. The decisions of the CI that the gate of ADR-0062 and the merge take came to `main` with that
gate; the others came after it.
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `rattle/`; `src/decisions/`; `scripts/decisions/`; `scripts/ci_decisions.py`; `scripts/ci_steps.py`;
`scripts/ci_rattle.sh`; ADR-0062 (the ten programs behind `codebase_verify`, and the method); ADR-0060, ADR-0061 and
ADR-0063, whose decisions this record proves.

## Context

- ADR-0062 proves the verdict of `codebase_verify` and its nine facts. The pull request that holds it also adds or changes
  other decisions: which references of a text are proven, where a page ends, when a merge waits, when a job starts again,
  which binary a release takes. These had tests of examples only.
- On 23 December 2026 the owner decided that the proof of a decision comes before its delivery, never after.
- A test of examples is weakest where these decisions are used: a list of any length. "The merge waits if a thread is
  open" was tested with one thread and with none.

## Decision

1. **Each decision that this change adds or touches has a program in `rattle/`,** with its specification, its theorems for
   any number of rows, the proof of its printing and of its reading, and weakened versions that the checker must refuse. The
   method is that of ADR-0062. Beside the ten of the verdict of `codebase_verify`, there are twenty-two, three
   of them for ADR-0065 and one for ADR-0063: thirty-two in all.
2. **The code reads the printed table, and holds no second rule.** The server looks its answers up in `src/decisions/`, the
   programs of the CI in `scripts/decisions/`. A caller gathers facts, asks, and acts on the answer. A question that the
   table does not answer is an error, never a default.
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
| `tested_run` `run` | by_pull_request, of_this_repository, of_pipeline, outside_main | `pass`, `refuse_other_event`, `refuse_other_repository`, `refuse_other_workflow`, `refuse_other_branch` | `ci_pipeline_run.py` | the run, as GitHub gives it |
| `wake` | of_a_pull_request, completed, succeeded, names_one | `pass`, `refuse_not_successful`, `hold_last_failed` | `ci_resolver.py` | the run that woke the resolver, and whether GitHub says of which pull request it is |
| `whose` | ran_here, same_branch, same_head, names_one, same_number | `this`, `unnamed`, `another` | `ci_pipeline_run.py` | the workflows that a run called, as GitHub keeps them |
| `pipeline` | is_there, completed, succeeded, one_is_unnamed, unnamed_goes_on | `pass`, `hold_no_pipeline`, `hold_still_runs`, `hold_says_none`, `hold_unnamed_runs`, `hold_last_failed` | `ci_pipeline_run.py` | the last run of the commit that is this pull request's, whether another one names none, and whether a newer one of those goes on |
| `matrices` | environment_full, environment_linux, install_full, install_linux | `all`, `linux_alone`, `environment_inexact`, `install_inexact`, `unlike` | `ci_pipeline_run.py` | the names of the jobs |
| `job` | once, completed, succeeded | `pass`, `refuse_not_once`, `refuse_not_successful` | `ci_pipeline_run.py` | the list of required jobs |
| `coverage` | all_systems, documentation_only | `pass`, `refuse_not_covered` | `ci_resolver.py` | — |
| `identity` | from_here, to_here, to_main, same_head | `pass`, `refuse_other_repository`, `refuse_other_branch`, `hold_head_advanced` | `ci_resolver.py` | the pull request |
| `admission` | some_job_not_green, names_tested, names_proved, same_commit | `pass`, `refuse_not_green`, `refuse_nothing_tested`, `refuse_nothing_proved`, `refuse_other_commit` | `ci_admission.py`, in the job `merge` and in the two jobs `admission`, before a tag | what became of the jobs before it, and the two commits that they name |
| `merge_gate` `readiness` | is_open, ready, title_holds, label_holds | `pass`, `hold_not_open`, `hold_title`, `hold_label` | `ci_merge_policy.py` | the words that hold a merge |
| `needs` | low_risk | `nothing`, `review` | `ci_resolver.py` | — |
| `thread` | resolved, by_owner, by_member, by_collaborator | `counts`, `passed_over` | `ci_merge_policy.py` | the threads of the review |
| `settlement` | some_open_thread | `pass`, `hold_open_thread` | `ci_merge_policy.py` | — |
| `together` | read, merges, of_main, keeps_judges, updates_alone, by_mains_judges, by_updated_judges, is_mains, is_judged | `pass`, `hold_unread`, `hold_conflict`, `hold_other_base`, `hold_owner`, `hold_other_judges`, `hold_stale` | `ci_merge_result.py` | the merge that git makes with `main` as it is then, the commit that GitHub keeps with the run, what `ci_judges.py` names of the files that differ, what `action_update` says of the lines that differ there, and what `rattle/surface.json` lists of the three trees |
| `last_look` | one_more, read_twice, same_main, same_pull | `merge`, `judge_again`, `stop` | `ci_resolver.py` | the last Pipeline, where `main` is by git, and the pull request, each asked again after the judgement |
| `review_request` `author` | trusted, its_app, dependabot | `admitted`, `stranger` | `ci_review_runs.py` | the author of a pull request, as GitHub names it |
| `candidate` | is_open, this_head, from_here, into_default, into_here, admitted | `candidate`, `passed over` | `ci_review_runs.py` | the pull requests that GitHub lists for a branch |
| `found` | some, several, ready | `one`, `none` | `ci_review_runs.py` | — |
| `pull_review` `admission` | pull_found, asked_again, merges_unread, budget_left, head_reviewed | `review`, `no pull request`, `merges unread`, `budget spent`, `head reviewed` | `ci_review_budget.py` | the open pull requests, their labels and their runs |
| `standing` | taken_up, readable, loss_told | `taken`, `open`, `lost` | `ci_review_later.py` | the results that the reviews kept |
| `scope` | result_whole, results_known, pushed_known, pushed_shown, head_moved | `since`, `whole` | `ci_review_later.py` | what git gives between two heads |
| `reading` | before_shown, same_change, same_base, modified_since, pushed_shown | `read`, `pushed`, `whole` | `ci_review_later.py` | the versions of a file that a review compared |
| `seen` | given_whole, lines_shown | `yes`, `no` | `ci_review_later.py` | — |
| `display` | known_type, readable, removed | `shown`, `named`, `cut` | `ci_review_shown.py` | the first bytes, the name and the mode of a file |
| `complete` | lists_agree, files_shown, controls_found | `yes`, `no` | `ci_review_input.py` | the files that git and GitHub list |
| `verdict` | input_complete, results_known, all_answered, all_approve, blocker_open | `approve`, `block`, `none` | `scripts/ci_review_publish.py` | what the sessions answered |
| `explained` | approves, names_blocker, earlier_open | `yes`, `no` | `scripts/ci_review_publish.py` | the answer about one part |
| `resumable` | input_complete, all_answered, all_explained | `yes`, `no` | `scripts/ci_review_publish.py` | — |
| `loss_carried` | results_known, loss_said | `yes`, `no` | `scripts/ci_review_publish.py` | — |
| `leaves` | looked_for, left_before | `yes`, `no` | `ci_review_budget.py` | the artifacts of the attempts before |
| `attempt` | answered_now, every_part | `review`, `in part`, `nothing` | `ci_review_budget.py` | the sessions of an attempt, and when each started |
| `review_hold` `passed_over` | budget_skipped, budget_ended_well, input_skipped | `yes`, `no` | `ci_review_gate.py` | the jobs of an attempt |
| `review_hold` | awaited, running, made, answered, same_base, approves, others_approve | `pass`, `hold_awaited`, `hold_running`, `hold_unmade`, `hold_unanswered`, `hold_moved`, `hold_blocked`, `hold_others` | `ci_review_gate.py` | the runs of the reviews, and the steps that GitHub writes of them |
| `action_update` `pin` | answered, same_commit | `unknown`, `same`, `different` | `ci_action_pins.py` | the commit that GitHub gives for a tag |
| `difference` | pins, same_action, later, of_the_version | `update`, `rewrite` | `ci_action_pins.py` | a line of a workflow, before and after the merge |
| `differences` | some_rewrite | `updates_alone`, `rewritten` | `ci_action_pins.py` | — |
| `after_merge` `turn` | merged_here, merged_meanwhile, one_is_here, one_is_open, is_own, is_open | `alone`, `first`, `later`, `left_out`, `unsure` | `ci_resolver.py`, `ci_earlier_attempts.py` | the pull request that an attempt before named as it asked for its merge, and that GitHub did not refuse it; whether a machine took the job of the resolver in those attempts, and how its step ended; the commits that `main` got while one ran that was cut, their pull requests, and who merged each, when, by which commit, and from which head and branch |
| `tried` | was_merged, let_in, answered, merged | `go_on`, `take`, `stop` | `ci_resolver.py` | what GitHub answered to the request to merge |
| `confirmation` | merged, this_commit | `confirmed`, `not_confirmed` | `ci_resolver.py` | the pull request after the request to merge |
| `push` | by_push, this_commit, of_pipeline, on_main, to_come, completed, said | `counts`, `passed_over` | `ci_pipeline_run.py` | the runs of the commit |
| `after` | merged_before, push_covers, woken_by_review, by_a_job, started_again | `tests`, `covered`, `tested_at_merge` | `ci_resolver.py` | who merged the pull request |
| `closing` | is_open, changed_since, said | `say_then_close`, `close`, `leave` | `ci_close_issues.py` | whether the issue is open, whether somebody closed it or opened it again since the merge, and the comment in which this job said on it which pull request resolves it |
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
| `main_evidence` `work` | found | `spared`, `done` | `ci_tested_binary.py` | — |
| `job` | of_the_runner, succeeded | `counts`, `passed_over` | `ci_tested_binary.py` | the jobs of a run |
| `binary` | expired, of_pipeline, of_merged, by_push, by_workflow_run, of_this_repository, of_main, tested | `tested`, `untested`, `elsewhere`, `not_a_keeper`, `expired` | `ci_tested_binary.py` | the artifacts of the commit |
| `archive` | as_recorded, holds_it_alone | `whole`, `altered`, `other_content` | `ci_tested_binary.py` | the digest that GitHub recorded |
| `registry_version` `served` | answered, understood, listed, same_text, comparable, newer, older | `pass`, `behind`, `unanswered_registry`, `fail_not_understood`, `fail_not_comparable`, `fail_newer`, `fail_same_rank` | `marketplace_pins_registry.py` | the answer of the MCP registry, and the order of semantic versioning |
| `release` | answered, understood, tagged | `notice_not_tagged`, `ask_again`, `unanswered_tag`, `fail_tag_unread` | `marketplace_pins_registry.py` | the tags of the repository |
| `again` | the facts of `served`, of a second answer | `pass`, `fail_not_served`, `unanswered_since`, `fail_not_understood`, `fail_not_comparable`, `fail_newer`, `fail_same_rank` | `marketplace_pins_registry.py` | the answer of the MCP registry once the tag is there |
| `pin` | answered, understood, found, comparable, published, latest | `pass`, `unanswered_releases`, `fail_releases_unread`, `fail_no_repository`, `fail_not_comparable`, `fail_unpublished`, `fail_behind` | `marketplace_pins_github.py` | the releases of the repository of another plugin |
| `commit` | answered, understood, found, there, reachable | `pass`, `unanswered_commit`, `fail_commit_unread`, `fail_no_repository`, `fail_commit_absent`, `fail_commit_outside` | `marketplace_pins_github.py` | how GitHub compares the commit with the default branch |
| `entry` | has_version, has_commit, has_ref | `nothing`, `version`, `ref`, `commit` | `marketplace_pins_names.py` | what the marketplace gives of a plugin |
| `name` | known, answered, understood, there, same, moves, holds | `pass`, `told`, `unanswered_name`, `fail_name_unread`, `fail_name_absent`, `fail_name_elsewhere` | `marketplace_pins_names.py` | how GitHub compares the tag of the version, or the ref, with what is installed |
| `test_shards` `placed` | listed, placed_before | `in_place`, `misplaced` | `unit_shards.py` | the tests that the programs list |
| `shares` | no_shard, too_many_shards, some_misplaced, left_out, room_for_another, some_overfull | `whole`, or the first fault | `unit_shards.py` | 700 tests for a runner, 256 jobs for a matrix |
| `logs` | one_each, some_short | `complete`, `log_missing`, `short` | `unit_shards.py` | the results in a log |
| `job_retry` `fault` | has_failed_step, of_this_repository, first_asked, service_silent, machine_lost | `theirs`, `own` | `ci_job_retry.py` | the steps of the job, its annotations and the workflow files |
| `work` | may_write, was_reached | `untouched`, `begun` | `ci_job_retry.py` | the permissions of the job and its steps |
| `job` | passed, failed, only_waited, cancelled, has_no_runner, has_no_step, no_machine, was_lost, says_unreached, work_begun | `done`, `waited`, `queued`, `lost`, `unanswered`, `broken`, `halted` | `ci_job_retry.py` | the annotations of the job |
| `cause` | of_main, ran_again, ended_cancelled, some_halted, some_queued, some_lost, some_unanswered, some_unpassed, some_unsettled | `machine`, `loss`, `outage`, `silence`, `unlisted`, `none` | `ci_job_retry.py` | how GitHub says that the run ended, and what each job of its last attempt came to |
| `newer` | began_later, same_repository, same_event, is_told, of_another, has_ended | `stands_in`, `may_stand_in`, `apart` | `ci_run_awaited.py` | the runs of the workflow on the branch, whether each has ended, and the number of the pull request, which GitHub writes in some of them |
| `run` | has_subject, of_this_repository, replaced, subject_open, may_be_replaced | `awaited`, `held`, `unwanted` | `ci_run_awaited.py` | the pull request or the issue that the run is for, and the newer runs of its branch |
| `given` | is_gone, before_its_end, too_old | `judge`, `hold`, `person`, `leave` | `ci_job_retry.py` | the run by its number, and the attempt that ended |
| `entry` | of_another, without_end, passed, without_original, was_queued, without_word | `judge`, `unsettled` | `ci_job_retry.py` | the attempt, the end, the conclusion, the machine and the annotations of a job that GitHub lists |
| `listed` | some_unpassed, some_unsettled, started_since, awaited, time_is_over | `judge`, `hold`, `leave` | `ci_job_retry.py` | what `entry` says of each job, the attempt of each, and the hour that GitHub has to list them |
| `turn` | has_cause, unlisted, waits, awaited, wait_over, closed, held | `start`, `wait`, `hold`, `person`, `leave` | `ci_job_retry.py` | the age of the run, 30 days and 50 attempts, GitHub's own |
| `request` | several, some_other | `all_failed`, `one_job` | `ci_job_retry.py` | the jobs that failed by themselves |
| `earlier` | was_skipped, still_waits, too_old, has_told, too_many, never_tells | `read`, `before`, `all` | `ci_past_sweeps.py` | the sweep before, by the lists and by its attempt, and the annotations of its job |
| `look` | was_left, waits_on, was_dealt_with, ended_since | `now`, `later`, `never` | `ci_job_retry.py` | the line of the sweep that is read, and the end of a run by the lists, by its number or by the event |
| `refused` | was_refused, too_long | `fail`, `hold`, `person` | `ci_job_retry.py` | the line of the sweep that is read, and whether GitHub gave an answer about the run |
| `duty` | has_line, many_since | `works`, `yields` | `ci_job_retry.py` | the line of the sweep that is read, and the runs of the file since |
| `no_answer` `reply` | refused, blames_request, asks_later, known, for_now, forbids, gives_a_time, spent | `said`, `silent` | `ci_no_answer.py`, `ci_github.py` | the status, the message and the headers of an answer, or what a tool wrote |

What is proved of them, for any number of runs, jobs, comments, threads, files, artifacts and tests:

- **A merge.** What merges was tested by this repository's own pipeline, on the very commit that merges, and each required
  job is there once and succeeded. That run was made for this very pull request, which GitHub names in it by its number:
  however many runs of others succeeded on the commit, it waits for one of its own (`tested_by_its_own_pipeline`,
  `the_runs_of_others_merge_nothing`). Its last run decides, whatever became of those before
  (`the_last_one_decides`): after one that failed, or that has not ended, an older success merges nothing
  (`after_a_failure_nothing_merges`). A run in which GitHub names no pull request merges nothing by itself
  (`an_unnamed_run_merges_nothing`). While a newer one of those goes on it may be of this pull request, on a later merge,
  so it is waited for (`what_may_be_its_own_is_waited_for`). Once each has ended, whatever became of it, the last run of
  the pull request merges if it succeeded (`its_own_run_ends_the_wait`). Each run that a merge waits for wakes the
  resolver at its end (`what_was_waited_for_wakes`, `its_success_wakes`; ADR-0065, point 17). Each thread that a
  person of the repository opened is resolved, and nobody else can hold a merge by opening one. What merges without a low risk was approved by the reviews. A missing part never merges. What a
  merge gives `main` of the files that decide is what the run judged, or what `main` has already. Each of the two is
  enough, and neither of them waits (ADR-0062, point 16).
  Its run was judged by the files of `main`, and it changes none of them: a change of a judge is the owner's (point 22).
  A later version of an action is no such change, on either side, and it waits for nobody (ADR-0063).
- **A request for a review (ADR-0065).** A review starts for one pull request alone: open, no draft, from a branch of this
  repository to its default one, by a person the repository trusts, by its app or by Dependabot. No other author starts one.
  The pull requests of the others, whatever their number and wherever they stand in the list, change nothing of the answer:
  they neither get a review nor take one away.
- **A review (ADR-0065).** An approval is of the whole pull request: every part was answered and approved, none has a
  Blocker, whatever their number, and the input was whole. A file is recorded as shown only when a review was given its
  whole change with its lines. A result that can be read stays open until a review that was given it takes it up, and one
  that is lost blocks. The merge is free only when the last review that was asked for has ended, is of the change as it
  merges now, and approves it, as each other one does that no review was given since.
- **An admission.** A commit is said to be ready, or tagged, only when every job before that step succeeded and the proof
  is of the very commit that they tested. A commit that nobody named is never enough (point 14).
- **The pull requests of one commit.** A run judges them one after the other. One that is held, or that GitHub refused
  and that nobody merged meanwhile, ends nothing, and however many of these come before it, the merge that GitHub made of
  a ready one is the one that is taken and tested (`ready_is_taken_after_any_held`). After a request to merge that got no
  answer, or a refusal after which GitHub does not say whether someone merged it,
  it judges no other, whatever is left (`without_an_answer_it_stops`), and it leaves none behind that was merged
  (`none_behind_was_merged`, `a_request_behind_was_refused`).
- **The tests of a merge commit.** It goes untested by a run only if a run of `main` tests it, or if a review woke it
  and a job had merged the pull request when it listed them, which is another run of the resolver
  (`tested_when_it_merged`). One that is started
  again, and may have merged it itself, leaves it to a run of `main` alone (`again_is_tested_or_covered`). So does one
  that finds the merge of a person: its run of `main` can have been cancelled (`by_a_person_is_tested_or_covered`).
- **The issues of a merge.** However many attempts of the job are cut, and wherever, together they write what one attempt
  writes that is not (`all_attempts_write_what_one_writes`): on an open issue, which pull request resolves it, then its
  end, each once. An issue that somebody else closed, or this job for another pull request, gets no word
  (`nothing_is_said_of_the_end_that_another_made`), and one that was opened again since the merge is left open
  (`one_opened_again_stays_open`). None is closed without the word that says for which pull request
  (`nothing_is_closed_without_its_word`).
- **What judges (ADR-0063, ADR-0065).** A merge that changes what judges pull requests goes on without the owner only when
  each difference there, whatever their number, is the same action pinned to the commit that GitHub gives for a later
  version. The owner is never asked for less than one that is not.
- **A dependency update.** What merges unread is one commit of Dependabot that GitHub signed, and that commit is the head
  that is judged; each of its updates is minor or a patch, and each of its files is one that `ci.json` names, outside
  `.github/`. The review leaves out exactly these, unless a person asks for it.
- **The systems.** Nothing is tested on Linux alone unless git gave every path, each path is documentation, and Windows
  can hold each part of its name. One path of code is enough for the three systems.
- **What is proved.** What is counted is a file in a place that the script names. The files of a commit are proved exactly
  when none of them is a stranger or missing, and the build files, the toolchain, the modules, the claims, the weakened sets
  and the list of what decides are as the script says. One fault of any kind stops the proof.
- **The record of a proof.** The proof is spared exactly when some record is of this kind, signed by the workflow of `main`
  that signs them, says the run and the commits of its own certificate, and is about the same files. One such record is
  enough among any number of others, and without one everything is proved.
- **The binary of `main`.** A release takes a binary only from a run on `main` whose job tested it, and only as GitHub
  recorded it.
- **The version that the MCP registry serves.** The check is silent for the same version and for nothing else
  (`the_same_version_passes`, `silence_is_the_same_version`). A newer version fails whatever the tag is, and so does
  another one of the same rank or one that nobody can compare. An older version, or none, is a notice only when GitHub
  says that the tag is not there (`before_the_tag_behind_is_a_notice`, `a_notice_has_its_fact`), and fails when that is
  not known (`an_unknown_tag_excuses_nothing`). Once the tag is there, the registry can have got the version since it was
  asked, so it is asked once more: the same version passes then, and a silence, an answer of another form and any other
  version fail, while the release goes on too (`after_the_tag_only_this_version_passes`). A registry that does not
  answer never passes (`a_silence_never_passes`), and the job starts again for want of an answer alone
  (`what_is_asked_again_had_no_answer`). The script acts on the words of the table by their beginning, and
  `the_script_says_the_verdict` proves that this gives the verdict of these theorems.
- **The pins of other plugins.** The rule is the same. A pin passes exactly when GitHub said that it is the latest
  release (`the_latest_release_passes`, `a_pin_that_passes_was_verified`), and a commit when GitHub said that it is on
  the default branch. There is no notice for them (`a_pin_passes_or_fails`), and the job starts again for want of an
  answer alone (`a_silence_about_a_pin_is_asked_again`, `a_pin_that_is_asked_again_had_no_answer`).
- **What is announced and what is installed.** The version, the commit and the ref of a plugin can each be good while they
  are not the same thing. Claude Code installs the commit when the marketplace gives one, and else the ref
  (`a_commit_is_what_is_pinned`, `a_ref_is_pinned_without_a_commit`): its documentation of a marketplace says so. A plugin
  that passes with a version and one of the two installs the commit of the tag of that version, which is the latest
  release (`what_is_announced_is_installed`). A ref beside a commit has to be at that commit, or be a branch that has it
  in its history (`the_ref_has_the_commit`), for a branch goes on. A tag does not, so a tag of a later commit fails
  (`a_tag_of_another_commit_fails`). A branch goes before a tag of the same name, as for `git clone`. Claude Code 2.1.357
  did both on 25 December 2026: it installed the commit beside a ref of another one, and the branch of two such names.
  What the gate does not know fails in the word of the version or of the commit, and is not said twice.
- **The tests.** If no log is short, the machines gave one result for each test of the workspace.
- **The retry.** Nothing starts unless somebody waits for the run, one of its jobs has the cause it starts for, its wait is
  over and GitHub still runs it. Nobody waits for a run whose pull request or issue is closed, nor for one that a newer run
  stands for, whatever became of its jobs. However many runs the other pull requests of the branch have, none of them
  stands for this one (`others_replace_nothing`), and the last run of all has none that does. A newer run of which GitHub
  does not say for which pull request it is stands for none either. While it goes on the older one waits, so a run that
  starts stops no later one that goes on (`what_starts_stops_none`); once it has ended it counts for nothing
  (`what_ended_unknown_replaces_nothing`). Whichever line of a sweep before each sweep reads, a run that ended is dealt
  with or left to the next one (`no_end_is_lost`, `what_is_left_is_dealt_with_or_left`), as long as GitHub lists it within
  an hour and the first of these sweeps, which found no line, looked within thirty days of that end. One that a sweep
  dealt with is not looked into again by those that read on from its line
  (`what_was_dealt_with_is_not_looked_into_again`). A line that is there is read (`what_is_told_is_read`), and without one
  the sweep before is (`what_was_not_told_sends_to_the_one_before`). A sweep with many runs of its file after it does
  nothing, for the next one may not read its line, and only when the line of another says what is left
  (`one_with_many_after_it_yields`, `what_yields_has_a_line_and_many_after_it`).
  A run that is read by its number is looked into only when GitHub gives it as it ended
  (`what_is_looked_into_had_ended`): an older answer is asked for again, until GitHub runs the run again no more and a
  person is told (`an_older_answer_is_asked_again`, `an_end_that_never_comes_is_told`). One about which GitHub never
  gives an answer is told to a person too (`what_is_refused_for_good_is_told`), and after the first sweep one more at most is
  red for it (`one_more_fails_at_most`). The
  job for which a run starts is of the attempt that ended, and GitHub lists it as it ended
  (`what_starts_was_listed_as_it_ended`, `what_is_settled_ended`). One that did not pass and does not say why yet is not
  listed so (`what_has_no_word_yet_is_unsettled`), nor is a copy whose original is not listed yet
  (`what_has_no_original_yet_is_unsettled`). A list of no job is not that of a run that ended badly
  (`no_job_is_the_list_of_none`). Until GitHub lists each job so, a run that somebody waits for is held
  (`what_is_to_come_is_held`) and the next sweep looks at it again (`what_is_to_come_is_looked_at_again`), but not
  without an end (`what_never_comes_is_let_go`). After it, every failed job is asked for at once only when each is listed
  as it ended (`all_failed_were_listed_as_they_ended`), and a person is told when none of those that are listed so has a
  cause (`what_never_comes_is_told`). Nobody is told of one that nobody waits for
  (`what_nobody_waits_for_is_left`), nor of one that somebody cancelled (`what_is_called_off_is_told_to_nobody`), nor of
  one with a job of a later attempt, which is left to the end of that one (`what_was_started_again_is_left`). GitHub
  still runs again whatever starts, at the moment at which it starts (`what_starts_is_not_refused`), and a person is told
  of what is too old (`what_is_too_old_is_told`). A failure
  whose first step judged the change is always that of the change, whatever is
  written on the job, and so is one of a step that asked, unless it is written that no service answered. The program that
  writes the word for a command of a step (`scripts/ci_silence.py`) asks the table what a status is. A session that may
  write began as soon as its step did, whatever became of it, and its job then starts again only if no machine ran it. An answer of GitHub is a refusal exactly when it
  blames the request and does not ask to come back: a 403 whose words, time or quota are those of a limit is none
  (`a_limit_says_nothing`), and a permission that is missing always is (`a_missing_permission_is_a_refusal`). What another
  service writes beside its status changes nothing (`what_another_service_writes_excuses_nothing`). Outside `main`, only a job without a machine or a lost one starts anything, and in a run of a fork
  no name of a step says that a job was lost. The request for every failed job starts none that failed for another reason.
  A first loss waits for nothing; another one, and a job without an answer, wait until the run is twice as old as when it
  ended. Nothing starts in a run that ended cancelled with a job that somebody cancelled. In any other, no such job is
  forgotten: if nothing is asked for a run that somebody waits for and nobody started again, there is none. A job
  without a machine starts as soon as such a run ends, whatever else is in it and whatever attempt it is.

### The server (`src/decisions/`)

| Program, section | Facts | Answers | Taken in | Input |
| --- | --- | --- | --- | --- |
| `absent_element` | names_element, declared, in_first_release, readable_without | `older_graph`, `error` | `graph_store/held.rs` | the words of the engine, the tables of this release and `first_release.tsv` |
| `java_binding` | source_whole, receiver_known, elsewhere, candidates_whole, visible, applicable, most_specific, only_copy | `certain`, `likely` | `resolver/calls/java_types/admission.rs` | the `JavaUnit` rows of the graph, the signatures of the Java SE API and the build files (ADR-0067) |
| `paging` `entry` | is_first, fits | `placed`, `later` | `response_budget.rs` | the size of an entry |
| `end` | some_left, engine_stopped | `more`, `last` | `response_budget.rs`, `query_handlers/pages.rs` | the rows of the engine |
| `source` | begins, some_kept, of_this_request | `prepare`, `kept`, `missing`, `other_request` | `prd_input/page.rs`, `cluster_handlers.rs` | the artifact of the first page, the clusters of the graph |
| `prd_reference` `word` | verbatim, explicit, is_long_enough, is_empty, is_a_path, is_a_name | `skipped`, `plain`, `path`, `name`, `not_a_name` | `prd_input/references.rs` | the spelling of a name |
| `path` | is_a_file, has_a_slash, one_file_has_the_name, several_files_have_the_name, is_a_directory | `file`, `named_file`, `directory`, `several_files`, `no_path` | `prd_input/paths.rs` | the files of the graph |
| `scope` | is_a_file, is_a_directory, is_an_ending | `in_file`, `below`, `in_nothing`, `unbound` | `prd_input/paths.rs` | — |
| `place` | is_qualified, has_several_own_files, has_an_own_file, text_has_several_files | `qualified`, `own_files`, `all_files`, `unsaid` | `prd_input/resolution.rs` | the sentence of a reference |
| `owner` | some_owner, several_owners, one_constant, ends_with_its_name | `absent`, `unique`, `ambiguous` | `prd_input/resolution.rs` | the edges of the graph |
| `reference` | unsaid, some_fits, several_fit, asks_for_owner, has_no_owner, has_one_owner | `declaration`, `constant`, `no_declaration`, `several_declarations`, `several_files` | `prd_input/resolution.rs` | the declarations of the graph |
| `mode` | was_verbatim, was_exact, is_verbatim, is_exact | `raised`, `unchanged` | `prd_input/matching.rs` | — |
| `prd_claim` `claim` | is_resolved, backticked, is_there_already | `resolved`, `by_name`, `by_file`, `unscored` | `prd_validator/verdict.rs` | what a text claims |
| `name` | is_a_name, has_a_near_name, is_known | `absent`, `unscored` | `prd_validator/verdict.rs` | the names of the graph |
| `file` | names_a_file, has_no_parser, is_indexed | `hallucinated`, `no_parser`, `not_indexed` | `prd_validator/verdict.rs` | the coverage record |
| `graph_boundary` `symbol` | is_dispatched, has_a_guessed_edge, is_called_openly, is_an_unread_file, has_a_twin | `no-known-gap`, `lower-bound` | `clustering/impact_reasons.rs` | the confidence of an edge |
| `change` | some_symbol_is_lower, some_part_is_unread, base_is_lower | `no-known-gap`, `lower-bound` | `git_diff.rs`, `detect_changes_page.rs` | the hunks of a diff |
| `impact` | is_lower, has_foreign_callers, is_covered | `no-known-gap`, `lower-bound` | `coverage_evidence.rs` | the coverage record |
| `callers` | has_no_known_gap, some_caller | `no_known_gap`, `none_found`, `found_more_may_exist` | `impact.rs` | — |
| `language_server` `wait` | says_its_state, some_work, some_work_is_open | `standstill`, `onset`, `quiet` | `lsp_client/readiness.rs` | the times, and what the server sends |
| `end` | is_ready, says_its_state, some_work, some_work_is_open | `server_reported_quiescent`, `no_progress_reported`, `all_progress_ended`, `deadline_expired` | `lsp_client/readiness.rs` | — |
| `next` | last_expired, one_before_expired | `ask`, `leave` | `lsp_resolver/pass.rs` | the time for one answer |
| `report` | some_unlinked, some_linked_anyway | `merged`, `nothing_to_merge` | `lsp_coverage.rs` | — |
| `git_history` `run` | may_continue, is_there, is_an_ancestor | `incremental`, `full` | `cochange.rs` | what git says of the last commit read |
| `commit` | has_a_file, has_too_many | `outside`, `coupling`, `sweep` | `cochange.rs` | 20 files for a commit that couples them |
| `pair` | is_frequent, is_strong, both_are_held | `tied`, `untied` | `cochange.rs` | the least counts of a coupling |
| `parent` | child_is_new, parent_is_new, child_was_held, parent_was_held | `tied`, `untied` | `history/persist.rs` | the commits of the graph |
| `file` | is_new, is_deleted | `added`, `deleted`, `modified` | `git_diff/parse.rs` | the header of a diff |
| `symbol` | of_a_modified_file, has_a_changed_line | `whole`, `lines`, `untouched` | `git_diff.rs`, `history/mod.rs` | the lines of a symbol |
| `source_file` `content` | was_read, is_too_large, is_text, is_prose | `text`, `mended`, `oversized`, `unreadable` | `indexer/source_text.rs` | the bytes of a file, 1 MiB for the parser |
| `directory` | was_listed, is_the_root, is_closed_to_us | `entered`, `passed_over`, `fatal` | `indexer/walk.rs` | the error of the system |
| `typescript` | is_oversized, is_an_unlisted_directory, is_known_by_name | `nothing`, `its_path`, `any_module` | `indexer/ts_import_coverage.rs` | the names of the files |
| `python` | is_a_module, is_oversized, is_an_unlisted_directory | `nothing`, `its_path`, `any_module` | `indexer/python_import_coverage.rs` | the same |
| `witness` | is_partial, some_gap_hides_any | `known`, `unknown` | both | — |

What is proved of them, for any list, text, graph or history:

- **The pages.** A page and what it leaves are the list, in its order. Each page holds one entry at least, so as many pages as
  the list has entries are enough, and together they are the list. After the last one nothing is left. A later page is of
  what the first one kept, never of a graph read again.
- **A reference.** A proven one has one declaration where the text says, and no other. "No declaration" never stands for too
  many. What is spelled as code is a path, a name, or said to be neither: it is never left out. A cited path that the graph
  does not hold never widens the search.
- **A claim of a PRD.** A blamed text has a claim that the graph lacks, and the graph was asked for it. A question that
  failed blames nobody.
- **The boundary of an answer.** `exact` (`no-known-gap` since ADR-0072) for a change means that each of its symbols is exact, on both sides, and that every
  part of the diff reached a symbol. A part found unread later gives the answer that it would have given at first.
- **A language server.** "Ready" is what the server said. While it says that it loads, no short time ends the wait. A server
  that no longer answers costs two requests, whatever the number of call sites; one that answers every other time is asked
  about every site.
- **The history.** After a run that reads the new commits only, the graph has the links that a run which reads them all
  would write, and none twice. A symbol is left out only if its file still exists and no line of it changed.
- **The sources.** Text is read as source only if it is the file itself. Files that are too large and directories that are
  closed, however many, leave the imports of the others resolved, and each keeps its own path unsaid.

## Rules that changed

Putting a rule in a table asks for every combination. These had been left out, or were answered in silence.

- **A language server that says it is not ready, and then stands still, ends as `deadline_expired`.** It ended as
  `all_progress_ended`, which says that the loading was over (`a_server_that_says_it_is_not_ready_and_stands_still_has_expired`).
- **The files of the graph that cannot be read are an error of `validate_prd_against_graph`.** They used to count as "no
  file", and each claim about a file was then blamed or not scored.
- **A commit of `git log` without its two dates is an error of the co-change pass.** The commit was skipped.
- **A proof is spared by a signed record of the same files, not by an artifact of that name.** The branch, the repository and
  the event of its run were enough, and only the first 30 artifacts of a name were looked at. Now what was signed has to
  name the run, the attempt and the job that proved, the commit, and each file (ADR-0062, point 8). The inputs come from the
  commit: a link was left out of the digest in silence, and a file beside the commit was proved. The question is asked in
  the version of `main`, never in that of the commit under judgement, and in a step that starts nothing of that commit.
- **The retry reads a job without a step,** which ended the program with an error of `jq`, and a head that is a commit and not
  a branch.

## What is not in a table

- **A rule of one yes/no fact that has one use.** A table of two lines says no more than the condition: which entries of
  `graph_cache` are surplus, the sizes that `artifact_unpack.rs` admits, whether `build-cache.yml` finds the key, whether the
  epistemic of a context is a dispatch surface, the twins of a `cfg` in `name_lookup.rs`.
  `settlement`, `proof` and `work` are such tables because a theorem joins each to the step before it: what holds a merge,
  and what is left unproved or built again.
- **An order of reasons.** `coverage_gap` in `git_diff/coverage.rs` and `missing_evidence_reason` give the first cause that
  applies. Whether there is a cause is the decision, and it is in `graph_boundary`.
- **Sums and counts,** such as `skipped_by_reason` or the time left before a deadline. What is done with them is decided by
  a table.
- **A measure held to its bounds.** `check_index_cost.py` and the accuracy benchmark (ADR-0066) list each number that
  misses its bound, and pass when the list is empty. The bounds are in the README and in `benches/README.md`.
- **The manifest of an imported artifact.** Its check compares two lists of files for inclusion, and one name too many
  refuses the import.

## What was not chosen

- **One table for the whole of a merge.** It would have more than thirty facts, and more lines than anybody can read. Each
  step has its own, and the specification of each program joins its steps for the theorems (`merges` in `merge_gate`).
- **The decisions of the CI in Rust,** next to those of the server. The jobs that take them run before anything is compiled,
  and without a toolchain. They read a file with the standard library of Python.
- **A list of what the registry may be behind of.** `scripts/marketplace_pins_registry.py` had one, `PENDING_REGISTRY`. A
  name in it excused any difference, a newer version and a release that never arrived too, until a person took it out.
- **A notice for a registry that does not answer.** No difference was seen then, and none was excluded either. The job is
  a success then with a line in its log, and nobody reads the log of a success: the weekly runs of 5 and 12 October 2026
  (37314418713 and 38259573646) ended so. A job that fails for it on `main` starts again by itself (ADR-0061, point 8).
  The tag is asked only once the registry is known to be behind, so a pass without it would hide a difference that was
  seen. A certificate that does not hold is no silence here either: it fails, and a person has to see it. The pins of
  other plugins had such a notice too, for a silence and for a repository that is not there, and a list of names,
  `PENDING_PINS`, that excused a version without a release. Both are gone.
- **A ref that is a tag alone.** A marketplace may name a branch beside a commit: 96 of the 98 plugins of
  `anthropics/claude-plugins-official` that give both did so on 25 December 2026. The commit is what is installed, and
  the branch says where it is from.
- **A failure for a version alone.** Such an entry says nowhere which commit it means, and Claude Code installs the end of
  the default branch. The gate says only whether the version is the latest release. To compare the end of a branch with
  the last tag would fail after each merge.
- **A notice while the release goes on.** The runs of `release.yml` would excuse a registry that is behind once the tag is
  there. The rule would need two more facts and the permission to read the runs. A release that failed would be a notice
  until its run has ended, and so would one that waits for an approval, unless each state of a run is judged. Without
  it the gate is red when it runs between the tag and the end of the release: 5 min 27 s for 0.17.0 (run 51706951505),
  25 min 6 s for 0.16.0 (run 50952947219). It says so, and that is true: the version is not public yet.
- **A generator run by the build.** The parts that repeat from program to program (the printing of a section, its reading)
  were written by a script outside the repository, and are committed as they are. What is proved is what is read.

## Results

Measured on 23 December 2026 in the container of ADR-0062, with other builds on the same four processors.

**The proof.** `bazel build //...` proved the thirty-one programs, each table is what its program prints, byte for
byte, and the checker refused the five weakened sets at each of the 103 places that they name (`review_request` is of
24 December; `registry_version` and `no_answer` came on 25 December and are not in these numbers). The theorem of each new program took 24 to 50 s in the slowest of its builds. Sixteen of them, timed together, took 14 min of one processor, so
about 4 min of the four of a runner. A weakened set of all the programs took 3 to 5 min.

`scripts/ci_rattle.sh` did not run here with nothing kept: it proves Rattle's own libraries again, 29 min of the 32 that
ADR-0062 measured, and this container has no disk left for a second build of them. From these parts the whole should
take about 45 min here. That is an estimate. On `ubuntu-latest` the job of the proof took 12 min 44 s for the thirty-one
programs and the five weakened sets (run 51694656600, 25 December 2026).

**The answers.** The tests that say which merge is made, held or refused, which job starts again and which test runs on which
machine expect what they expected before, except for the rules listed above. Some of them read the source of the resolver, or
knew a held merge by the first words of its message. They now call the function, read the table, and look at the type of the
error.

## Consequences

- A change of one of these rules starts in `rattle/`: specification, code, theorems, then the printed table. An edit of a
  table alone is refused by the job `proof`, and so is a table without a program.
- The job has three times the programs of ADR-0062 to prove when one of its inputs changes. It runs beside the
  tests, and only then: the record of the scheduled run on `main` that proved the same files spares it.
- `scripts/decisions/` is an input of the merge. The resolver reads it from `main`, like its own programs, and never from the
  pull request.
- The proof says nothing of the inputs. If GitHub says that a job succeeded, or the parser that a name is a function, the
  table takes it as given.

- Two tables are read by another repository. The gate of the marketplace pins has the same text in Cortex, which has no
  proof job, so Cortex holds a copy of `registry_version.tsv` and `no_answer.tsv` of `scripts/decisions/`, and of their
  readers. The job `canonical-drift` compares the copies every week. A change starts here, with its proof, and is copied
  there.

**Rollback:** revert the pull request. The tables and the callers change together. Cortex has to go back to the same text of
the gate, or `canonical-drift` says that the two differ.

# ADR-0065: the Claude reviews run from the default branch, on a pull request of any size

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `.github/workflows/claude-review-request.yml`, `claude-review.yml`,
`claude-security-review.yml`, `pipeline-post-merge.yml`; `scripts/ci_review_*.py`;
`.github/claude-review/`; `.github/claude-security-review/`;
ADR-0059 (a verdict read from a proved table); Cortex ADR-1119, ADR-1121, ADR-1127;
architect-os `docs/design/journal/429.md`, where this design comes from.

## Context

- **A pull request could change its own review.** `claude-review.yml` ran on
  `pull_request`, so GitHub took the file from the pull request. A change of that file, or
  of the prompt in it, was judged by the changed file.
- **The verdict was a line of a comment.** The model wrote it with `gh pr comment`, and the
  resolver looked for `Verdict: approve` in the comments of `claude[bot]`. The model
  therefore held a shell and a token that writes, next to a diff nobody had read yet.
- **The size of a pull request had a ceiling.** One session read the diff that GitHub
  presents: 300 files and 20,000 lines at most
  ([Repository limits](https://docs.github.com/en/repositories/creating-and-managing-repositories/repository-limits#diff-limits)).
  The security review stopped at 21 findings and cut its comment at 60,000 characters.
- The owner asked on 23 December 2026 for no arbitrary ceiling, in the three repositories:
  a solution that works for one and not for a thousand is a wrong solution.
- `claude-review.yml` and `scripts/ci_review_budget.py` were Cortex's files, byte for byte
  (pull request 508). They no longer are.

## Decision

1. **Both reviews run from the files of the default branch.** A pull request starts
   `claude-review-request.yml`, which does nothing and holds nothing. Its end starts the
   reviews through `workflow_run`, which GitHub serves from the default branch only
   ([events](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_run)).
   Nothing of the request is believed but its branch and its head commit, which GitHub gives. The
   rest is read from the API.
2. **Git reads the change, once, before any model.** The job `input` fetches the head and
   its merge base, and writes the diff, the files and the description as data. It reads no
   `.gitattributes` of the pull request, so none can hide a file. It compares the files of
   the diff with GitHub's list. A file git takes for binary is shown as text. An image or a
   font is named instead, unless its mode makes it a program or a link. A file that can be
   neither shown nor recognised blocks the review. A terminal control character that the pull
   request leaves in a file, a name or its description refuses it. One that it takes out is
   written by its number, `<U+001B>`: its author can do nothing more about it. The job writes in its
   checkout of the default branch. A file committed where it writes would stop every later review,
   so `test_ci_review_folders.py` refuses one, for each folder that a workflow writes.
3. **The diff is divided, and one session answers for each part.** The sessions run side by
   side. A part holds whole files up to 512 KiB; a longer file goes on in the next part.
   Each session also has the whole diff beside its part. The Read tool gives a session nothing of
   a line past 25,000 tokens. So a longer line is written as several, in the parts and in the
   whole diff, each one after the first with a mark that no line of a file can have, and it can
   go on in the next part too.
4. **The sessions only read.** They have no shell, no web access and no token that writes.
   They return JSON, which `scripts/ci_review_answer.py` hands over as a file. A session that ends
   without an answer hands an empty file over.
5. **A job without a model publishes.** It sums the answers, posts as many comments as
   needed, and ends with the step `Verdict approve` or `Verdict block`. It runs whatever became of
   the jobs before it. When a session failed, got no machine or was cancelled, there is no verdict:
   the comment names the parts without an answer and the Blockers of the others, and the next review
   is given those. When the input could not be written, the comment says that no session read
   anything this time, and that the run of a newer commit judges that one. The security review
   says too when a session of it failed: the findings of the others are not the whole.
   GitHub tells this job how the others ended the last time they were started. A session
   that is started again and fails hands nothing over, and its approval of the attempt before does
   not count. The programs of the reviews are all in `scripts/`, and `scripts/ci_start.py` starts them as it starts those of the merge, so
   no new file answers for a module that they load (ADR-0062, point 22).
6. **The resolver reads that step, and no comment.** It takes only a run of the default branch's
   file whose title names the branch and the head of the pull request. The last review of a head
   decides. A run started again is one more attempt of the same run, so what is read is each
   attempt. One whose budget admits no review is passed over, and what the run said before
   stands. One that ends without a verdict holds the merge, and no older approval stands in for
   it. Each review that no other one was given must approve too, whatever head it read (point
   13). The verdict also names the commit its diff starts at. The resolver refuses a verdict on
   another diff. The input is written only for a pull request into `main`, checked before and
   after.
7. **What this repository had stays.** Three reviews for a pull request, one more with the
   label `claude-rereview`; a later review reads what the last one has not read, and
   answers for the Blockers still open; the same models, effort and false-positive rules.
8. **What a later review reads is decided file by file, from what the last one was shown.**
   Each review records, for each file, the two versions it compared and whether the lines
   were shown to a session. The next review compares that record with the change of today.
   A change that was shown is left out. What was pushed on top of it is read. When the base
   side moved too, or when the lines of what was pushed, or of the change under it, were not
   shown, the whole change of the file is read again. Nothing is worked out again from the
   two commits: the scripts may have changed, and would say what should have been shown.
9. **A result that cannot be read is unknown, never empty.** The next review takes the
   Blockers of every result it can read, reads the whole pull request again, blocks, and
   says which run lost its result and what to do. The review after it starts from there. A
   review that could not be published has told nobody, and the next one says it.
10. **The owner merges by hand what changes the judge.** A pull request cannot change its own
   verdict, but the resolver could have merged a change of the scripts that every later
   verdict comes from. ADR-0062, point 22, has the rule: a merge that changes what judges
   pull requests waits for the owner, and names it. This decision puts on its list
   (`JUDGES` in `scripts/ci_judges.py`):
   - both reviews and what asks for them: their workflows, programs, prompts, shapes and
     settings;
   - the documents that those texts name: `SECURITY.md`, `docs/ASSURANCE-CASE.md`,
     `docs/security.md` and `benches/README.md`, beside `CONTRIBUTING.md` and
     `docs/agent-guidance.md`, which were on it.

   The test of that list finds these files again, from the workflows, from what their
   programs load and from the documents that their texts name, and fails when one is not
   held (`test_ci_judges.py`). From 1 November to 23 December 2026, 36 of the 154 commits of
   `main` changed what this list names: 11 of them `claude-review.yml`, 9 `CONTRIBUTING.md`.
   Each of the 4 that changed `pipeline.yml` changed another judge as well. One kind of change
   does not wait: a later version of an action that these workflows pin, when GitHub gives its
   commit for that version and nothing else differs (ADR-0063).
11. **What a merge changes is read from the merge** that git makes of the head into `main` as it
   is now (ADR-0062, points 16 and 23). The number of files changes nothing. Nothing asks the
   branch to follow `main`: a late pull request merges, as the owner ruled on 29 October 2026
   (`test_no_main_comparison.py`). `git merge-tree` gives the tree that GitHub committed for
   each of the 370 squash merges of this repository, and for each of the 367 of
   ai-architect-mcp-spec (23 December 2026).
12. **A text of a pull request is one line of a log.** The runner takes a line that starts with
   `::` for a command. The resolver writes the names of files as JSON and escapes the line ends
   of every reason it prints. So does the DCO check for the name of an author, and the release
   for the version the registry answers.
13. **A result names the reviews it answers for, and no order of time stands in for that.** A
   run can be started again at any time, whole or one session of it. It then answers last, and
   still for the input it had. So a review is one attempt of one run, and each attempt keeps its
   own result. An attempt has answered when the answer of a session of it is among the artifacts of
   the run, where the last job takes it. What a model found and no other job received was said to
   nobody, so nothing is lost with it. A session can be cut once its answer is there: it failed, so
   there is no verdict, and what it found was published and is given to the next review. A result names the attempts whose answers it holds (`attempts`): its own, and each one
   before it that answered the same input. The result of a review is the last one that names its
   attempt. So the last job, started again alone or with one session, gives a lost result back, and
   an attempt that had another input speaks for no other. A result also names the reviews its input
   came from (`taken`), and those that its comment said to be lost (`told`). Each result of a
   review keeps its own account of that: a comment that was posted stays posted, whatever the
   attempt after it could say. The next review is given the Blockers of every result that no other one names, and its own result names them all. A Blocker leaves
   the list only when a session that was given it says why it is settled. The resolver asks the
   same of the merge: a review that ended after the last budget had listed the others is known
   to no review, so it must approve too. When such a review read an older head, its end wakes
   the resolver for the head the pull request has now. One session started again has the input it
   had, and nobody tells it what its first attempt found. So each attempt keeps its own answer about
   a part: the last one is the answer, and the Blockers of those before it stay open.
14. **A review is found by a name it leaves.** GitHub lists the runs of a workflow all together,
   those of every pull request, 1,000 at most for one search. Reading them all costs more as the
   others work more. So, before any model, a run leaves two artifacts, empty of meaning but for
   their names. `claude-review-of-<number>` names the pull request it goes on to review: the next
   budget and the resolver read each run it leads to. `claude-review-asked-by-<request>-<attempt>`
   names the request that started it, even when it reviews nothing. The resolver asks for the last
   request of the head, which GitHub files under that head, and waits until a run has left its
   name. So a review that waits for a machine, that got none, or that failed at once holds the
   merge, and no older approval stands in for it. A name says where to look, and no more: any run
   can leave one, so the title, the event, the branch and the file still say what is a review, and
   whether the last request has its own. An
   attempt never takes the place of an artifact that one before it left: GitHub deletes the first
   before it writes the second.
15. **Every review that is asked for has its run.** One runs at a time for a branch, and the others
   wait, up to 100 (`queue: max`). GitHub would otherwise keep the last one that came alone. That
   one can be of an older head, whose request ended later, and the newer head would then have no
   review. A run whose head the branch has left asks no model.
16. **Who opens a pull request says whether a model can start for it**, and a proved table says who
   (`author`, `candidate` and `found` below): the owner, a member, a collaborator, the app of the
   repository and Dependabot. `claude[bot]` opens one when the owner asks for it with `@claude`.
   GitHub calls it a contributor, as it calls any stranger whose commit was merged. So it is known
   by its name, which no person's account can take. Dependabot is known by its name and the type of
   its account. The pull request of anybody else is as if it were not there.
17. **A pull request is known by its number, and a commit says nothing of it.** Another branch can be
   put on the head of a pull request and have one of its own, and the same branch can have a second
   one into another base. GitHub gives a run the open pull requests of its branch and those of its
   commit alike
   ([`pull_requests`](https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run)), so
   that list is not read.
   - A request for a review gives its branch and its commit. The review asks for the open pull
     requests of that branch
     ([`head`](https://docs.github.com/en/rest/pulls/pulls#list-pull-requests)): GitHub opens no
     second one into `main` while the first is open.
   - A Pipeline is that of the pull request whose number GitHub writes in it, in the `ref` of the
     workflows that it called (`refs/pull/<number>/merge`; ADR-0062, point 18). It tested the merge of
     that one, and the merge of another is another commit. A pull request can have several Pipelines on
     one head, since one that is closed and opened again has a new one, on the `main` of then. The last one
     decides: while it runs, and after it failed, an older one that succeeded merges nothing. The rule is
     proved: `whose` and `pipeline` of `rattle/tested_run` (ADR-0064). The list only says which run that is.
     The run itself is read before its jobs and after them. One that still goes on is waited for, whatever its
     jobs say, and one that was started again meanwhile counts as it is now.
   - GitHub names no pull request in a Pipeline that called no proof of its own commit, or that did not start: that of
     a second one of the branch, into a base with an older `pipeline.yml`, is such a run. It merges nothing.
     - While it goes on and is newer than the last run that names this pull request, it can be of this one, on a later
       merge. The merge waits for its end, and the notice of the resolver names the run (`hold_unnamed_runs`). This is
       the rule of the retry too: such a run holds the older one while it goes on, and counts for nothing once it has
       ended (ADR-0061, point 8; `newer` of `rattle/job_retry`).
     - Once it has ended, it keeps nothing from a run that names this one. If it is of this one after all, GitHub did
       not start it, or its file is at fault. That file is the one of the merge, so `main` has it, or the pull request
       changes it, and then the owner merges it (ADR-0062, point 22). When no run names this pull request, the merge is
       held and the notice says why (`hold_says_none`). Any other run is named from the queue on: a run without a name
       does not get one later.
     - Its checks stay with the commit, as those of any run. When it failed and its file has a job `merge`, that check is
       red, and GitHub refuses the merge until a push gives the branch another commit. The resolver ends red then, as
       after each merge that GitHub refuses for good: no run that ends later changes it, so a person has to see it.
     - Until 25 December 2026 it was not waited for, since nothing told when that wait ends: no failure woke the
       resolver. So an older success could merge while a later merge of the same pull request was still being tested.
   - The end of any Pipeline of a pull request wakes the resolver, for a wait like that one ends whatever became of the
     run (`what_was_waited_for_wakes`). When it succeeded, or GitHub names no pull request in it, the pull requests of
     its commit are judged. When it failed and names one, nothing is: it turns no wait into a merge, and the notice says
     so. A condition of the workflow cannot tell the two apart. The event may have no list of the workflows that the run
     called
     ([`referenced_workflows`](https://github.com/octokit/openapi-webhooks), an optional field, or null), and only the
     whole rule of point 18 of ADR-0062 says what that list names. The cost is a job of some seconds for each Pipeline
     that did not succeed: 83 of the 161 of this repository from 25 November to 25 December 2026, 62 of them cancelled by
     a push. The job of the resolver took from 5 to 17 seconds in the last 12 runs of that time. A review that did not
     succeed wakes nothing, as before: it says nothing of its head.
   - A check is kept with the commit, whatever pull request it ran for. While that of another one runs
     there, GitHub refuses the merge. So the run that ends lets the resolver judge its own pull request
     first, then each other one that is open on the commit, each by its own Pipeline and its own
     reviews. What is wrong with one keeps no other from its merge: its reason is said, and the next one is
     judged. From the request to merge on nothing else is judged, for a merge that may have been made has to
     be tested. That is proved too, for any number of them: `tried` of `rattle/after_merge`. One that is merged already is looked at for its own runs, and for the run that merged it when
     that one is started again (ADR-0062, point 15).
18. **What lets a merge in is read twice, and merges only while what it was judged with is still there.** GitHub binds
   a merge to the head of the pull request alone (`sha`). While the resolver reads, a review of that head can be
   asked for, begin or block, a Pipeline can be started again, `main` can take another merge, and a person can leave a
   finding, write "do not merge" in the title, add the label `hold` or turn the pull request to another branch.
   - Both readings ask the same questions in the same order: the pull request, its last Pipeline, the merge with `main`
     as it is then, the reviews and the threads. Each answer is that of a request of its own, and none of the first
     reading is kept. Only the commits that git brought stay, and git asks again where `main` is.
   - Then the last Pipeline is read once more: it can be started again, or the pull request opened again, while the
     reviews are read. One that goes on holds the merge.
   - The threads come next, then where `main` is, and the pull request itself is the last question before the merge. One
     request tells what each says, and GitHub holds no merge to it.
   - The merge is asked for when three things hold: the last Pipeline is the one of the last two readings, `main` is at
     the commit that the last reading made the merge with, and what that reading took from the pull request itself is as it
     was, which is its branch and the commit of `main` that GitHub gives it for its base. Its head, its title, its
     labels, its state and the branch that it goes into need no other reading: the tables are asked about the last answer.
     Otherwise all of it is read again, with what is there by then: the merge and what it gives `main`, whether an update
     needs a review, the reviews and the threads. A Pipeline that ended meanwhile can have woken the resolver already, so
     nothing else would look at it. The rule is `last_look` of `rattle/merge_gate`, and `merged_as_it_was_judged` holds
     it for an update that needs no review as for any other change.
   - Git says where `main` is, as it did for the merge. The pull request does not: its `base.sha` is `main` as it was when
     the branch was pushed last. Pull requests 641 to 645 of this repository have 5b7a23d2 there, and each was merged
     into a later commit of `main`.
   - The readings end, whatever each of them finds (`every_run_ends`). A run makes five at most: two, and one more for
     each of three moves of `main`. Of the last 300 commits of `main` on 25 December 2026, at most three came within ten
     minutes, which is the time that the job has. After the fifth the run asks for no merge. It says that `main`, the
     Pipeline and the pull request stayed the same in none of its judgements, ends red as after an answer that never came,
     and `job-retry.yml` starts it again after a while (ADR-0061).
   - What any of these finds holds the merge, by the same tables, and the notice says what it is: a request that
     has no review yet, a review that has not ended, its verdict, the Pipeline, the thread, the title, the label.
   - Of a run of the review that is read twice in one reading, for its request and for its pull request, the later answer
     counts.
   - When nothing changed, the merge is asked for. No model is asked for anything: the resolver only reads.
   - Until 25 December 2026 the reviews, the Pipeline and the threads were read once. A review that blocked while git
     made the merge a second time left the approval before it to let the merge in.
   - What changes after its last answer is not seen. For the title, the labels and the base that is the time of one
     request, the merge itself; for `main`, of two; for a thread, of three. It is longer for a Pipeline, whose jobs are
     read after the list of its runs, and longest for the reviews, for all of these are read after them. A person who
     merges by hand in those two requests is the only one to move `main` then (ADR-0062). GitHub itself refuses the merge
     of a pull request that is closed or a draft by then, or that has another head.

### Decisions, each a function of named facts

The facts are booleans, so each decision is a finite table. Four programs proved with Rattle
print them (ADR-0064): `rattle/review_request` the first three and `rattle/pull_review` those that
follow, but for the last five. The scripts read both through `scripts/ci_review_decisions.py`.
`rattle/review_hold` prints the two that hold the merge and `rattle/action_update` the last three, about the pins (ADR-0063), which the resolver reads. No
script holds a second rule.

| Decision | Facts | Says |
| --- | --- | --- |
| `author` | `trusted`, `its_app`, `dependabot` | `admitted`, or `stranger` |
| `candidate`, for a pull request | `is_open`, `this_head`, `from_here`, `into_default`, `into_here`, `admitted` | whether a review can be asked for it |
| `found` | `some`, `several`, `ready` | whether the branch has one pull request to review |
| `admission` | `pull_found`, `asked_again`, `merges_unread`, `budget_left`, `head_reviewed` | `review`, or why no model is called |
| `scope` | `result_whole`, `results_known`, `pushed_known`, `pushed_shown`, `head_moved` | `since` (start from the last review) or `whole` |
| `reading`, for a file | `before_shown`, `same_change`, `same_base`, `modified_since`, `pushed_shown` | `read` (nothing more), `pushed` or `whole` |
| `seen`, for a file | `given_whole`, `lines_shown` | whether the result records that its lines were shown |
| `display`, for a file git calls binary | `known_type`, `readable`, `removed` | `shown`, `named` or `cut` |
| `complete` | `lists_agree`, `files_shown`, `controls_found` | whether the sessions have the whole pull request |
| `verdict` | `input_complete`, `results_known`, `all_answered`, `all_approve`, `blocker_open` | `approve`, `block` or `none` |
| `explained`, for a part | `approves`, `names_blocker`, `earlier_open` | whether its answer says what it blocks on |
| `resumable` | `input_complete`, `all_answered`, `all_explained` | whether the next review may start from this one |
| `loss_carried` | `results_known`, `loss_said` | whether the next review is told which results are lost |
| `leaves`, for a name | `looked_for`, `left_before` | whether the run leaves an artifact of this name |
| `attempt`, for an attempt of a run | `answered_now`, `every_part` | `review` (it counts, and is read), `in part` (it is read) or `nothing` |
| `standing`, for an earlier review | `taken_up`, `readable`, `loss_told` | `taken` (another review answers for it), `open` or `lost` |
| `passed_over`, for an attempt of a run | `budget_skipped`, `budget_ended_well`, `input_skipped` | whether it made no review on purpose |
| `review_hold` | `awaited`, `running`, `made`, `answered`, `same_base`, `approves`, `others_approve` | `pass`, or why the merge waits |
| `pin`, for an action (ADR-0063) | `answered`, `same_commit` | whether its commit is the one GitHub gives for its version |
| `difference`, for a line of a workflow that judges | `pins`, `same_action`, `later`, `of_the_version` | `update` of an action, or `rewrite` |
| `differences` | `some_rewrite` | whether the lines are updates of actions alone |

What follows from them. The theorems of `proofs/Properties.antt` of the four programs say it for any
number of pull requests, parts, files and reviews, where it follows from the decisions alone; the tests named
below say the rest, on real histories:

- An input that is not whole gives `block`, whatever the sessions answer. So does an earlier
  review whose result cannot be read.
- Each change the pull request makes was read by a review, in the form it has now. A merge
  that keeps the branch's files, a revert that comes through `main`, or a `main` that took
  a commit of the branch brings the file back to the reviewer.
- A line the pull request adds is never left to a diff that does not show it: what was
  pushed is given only when it shows its lines, and only on top of a change whose lines were
  shown. An image that becomes a script is read whole, down to the lines nobody touched.
  An image that nothing changed is named again to each review, in one line.
- A result that is lost blocks until one published review has said so. It may be said twice: when the
  last job of the review that said it is started again after another review took that one up, nobody
  reads its new result, and the next review says the loss once more. It is never said to nobody.
- A part that blocks without naming why sends the next review back to the whole. The
  Blocker of another part does not hide it.
- A part without an answer gives no verdict, and nothing merges. A session started again that ends
  without one, or that fails, is such a part, whatever its first attempt answered.
  What the other parts found is not lost: the next review reads everything again, and is given
  each Blocker that a valid answer named.
- A Blocker of an earlier review stays open until the session that was given it says, with
  its reason, that it is settled. Silence keeps it open.
- A head is reviewed once, unless the label asks again.
- Any number of attempts passed over leaves the verdict as it is, in the same run or in
  others. Any other attempt after an approval takes its place, with a verdict or without one.
- The next review is given every Blocker found by a result that can be read, but those that a
  review that was given them settled. The order in which the runs answer changes nothing.
- A Blocker that a session found, and that it does not see when it is started again, still blocks, and
  is given to the next review: the second attempt was not told of it. This may give a session a
  Blocker already dealt with. It never hides one.
- A head whose last request got no run waits, whatever an older review said. A run leaves a name
  once, whatever its attempts.
- A head merges only when no review that found something is unknown to the reviews after it.
- A head merges only on a verdict about the change that the merge makes: `same_base` compares
  the starts of the two diffs. A move of `main` does not change that start. Only a commit of
  the branch that `main` takes as it is does.
- A review counts in the budget when the session of every part handed its answer over and ended well, in one
  attempt or another. One that misses a part, or whose session failed once its answer was handed over, spends
  nothing of it: there was no verdict, so the head can be reviewed again, and what was found is given to the next
  review.

### Bounds

Classes: **A** a format, **B** a limit of the platform, **C** a guard of a resource,
**D** a number somebody chose.

| Bound | Class | What becomes of it |
| --- | --- | --- |
| 300 files, 20,000 lines (diff GitHub presents) | B | No longer met: git gives the diff |
| 3,000 files (list of a pull request) | B | Past it, every listed file must be in the diff; the list no longer confirms the rest. The hold of a judge reads the merge with git, not that list |
| 256 jobs for a matrix | B | Past it, a part holds twice as much, and again |
| 65,536 characters for a comment | B | The text goes on in another comment, cut between two lines |
| 128 KiB for one environment variable | B | An answer goes by a file |
| 100 runs that wait in one group | B | For one branch. Past it, GitHub refuses the run, and its request then holds the merge (point 14) |
| 1,000 runs for one search | B | No run is searched among those of the others: each is found by name (point 14) |
| 512 KiB for a part | C | Divides the work and refuses nothing; the size architect-os measured for one session |
| 25,000 tokens for one call of Read | B | A line of more than 24 KiB, which can have as many tokens as bytes, is written as several |
| 21 findings, 60,000 characters (security review) | D | Removed |
| 8,000 first bytes, where git looks for a NUL byte | B | No longer decides what is shown |
| 3 reviews for a pull request | Owner's rule (ADR-1119) | Kept; none for Dependabot's, which answers no review (ADR-0063) |
| 3 Notes for a session | Owner's rule (ADR-1119) | Kept for the model; the publisher drops none |
| 30 and 60 minutes for a job | C | Only find a job that hangs |

### What differs from architect-os

- **The secret is the repository's, not an environment's.** architect-os keeps it in an
  environment that only its default branch can read. This repository has none, and an agent
  cannot create one. Here, a pull request of a branch of this repository could still add a
  workflow of its own that reads the secret, as before this change. Only an account that
  can push here can do it. GitHub gives a fork's run no secret.
- **No signed receipt.** The run and its steps are the evidence, read from GitHub itself.
- **A budget, a later review and earlier Blockers**, which architect-os does not have. The
  last review keeps its result as an artifact for 90 days, the most GitHub allows a public
  repository. Without it, the next review reads the whole pull request again, and blocks.
- **A session that failed is started again by itself when the model did not answer**, or when GitHub lost its machine
  (ADR-0061, point 8). In architect-os the wait is written on the head of the pull request; here the comment of the review
  says that a part has no answer, with the link of the run. For another reason it is started again by hand, alone.

### What was not chosen

- **Raising the ceilings.** Another chosen number would fail later.
- **One session for everything.** Its time would follow the size of the pull request, and a
  session holds a bounded number of tokens.
- **One more session to join the answers.** A sum is exact; a model can forget a Blocker.
- **`pull_request_target`.** It also runs the default branch's file, but with the token and
  the secrets of a trusted event in the run of the pull request itself.
- **A check run or a commit status for the verdict.** Any workflow of a branch with the
  right permission can write one. The steps of a run are written by GitHub.
- **The diff between the two heads as what is left to read.** The first version did that.
  `git merge -s ours` changes what a pull request does without a byte of its head.
- **GitHub's merge base of today for the last review.** It moves as soon as `main` takes a
  commit of the branch. The review records the versions it compared.
- **The diff of the last review, made again.** The versions before did that. It says what
  the scripts of today would show of the two commits. When they change between two reviews,
  a file the last one was only told the name of would count as read.
- **The list of files of a pull request to find a changed judge.** It stops at 3,000 files, so
  a larger pull request would always wait for the owner. It can also miss what a merge takes
  back when the branch and `main` each took commits of the other.
- **The merge GitHub makes to test a head, to find a changed judge.** GitHub does not make it
  again when `main` moves (seen on ai-architect-mcp-spec pull request 509, 23 December 2026).
  Two histories with squash merges only show the gap, both in `test_ci_judges.py`:
  `main` takes the branch's change of a judge from another pull request, then takes it back; or
  `main` moves a file the branch changes to a place that judges. In both, the old merge changes
  no judge and the one of today does.
- **To hold a pull request when a judge moved on `main` since that merge.** It closes the gap,
  but each such move makes every open pull request late: 36 of 154 commits. The owner's rule
  forbids it, and the merge itself gives the answer.
- **`low_risk_files` in a file of its own.** The contract of `ci.json` requires the key there,
  in this repository and in zetetic-team-subagents. The value is held where it is.
- **An extension to recognise an image.** The author chooses the name. The first bytes must
  agree with it ([MIME Sniffing](https://mimesniff.spec.whatwg.org/#matching-an-image-type-pattern)).
- **Every file as text, images too.** An image holds terminal control bytes, which refuse
  the whole pull request.

### What a review of this change found

An automated security review read each version on 23 December 2026. Each finding was
reproduced on real commits, or on the runs GitHub would give, before its fix.

| Finding | The scenario that failed | Root cause, and what holds now |
| --- | --- | --- |
| A change no review read | `main` adds a check; the branch merges it with `-s ours`. The diff reverts the check, no session is shown it, and the input is called whole. Two more: `main` takes a commit of the branch; a file is pushed after its base moved | The two heads were compared, not the two changes. `reading` decides for each file on both sides |
| Open Blockers forgotten | A review finds a Blocker, the next one ends without a result, and the third is given none | No result was read as no Blocker. The publisher now keeps a result even when an answer is refused or GitHub refuses the comment; a loss blocks |
| A script hidden by one byte | A NUL byte in `run.sh`: git shows "Binary files differ", and the input is called whole | git chose what was shown. `display` does now |
| A block hidden by a neighbour | Part 1 blocks and names nothing, part 2 names a Blocker: the next review starts from there | The question was asked of the sum. `explained` asks it of each part |
| A script pushed over an image | A review reads `x.png`, an image; a push makes it a script. Git calls the file binary between the two heads, so the next session gets one line, while the whole diff shows the script and is called whole | The section was chosen without asking whether it shows its lines. `reading` has the fact `pushed_shown`; a file the pull request no longer changes and that cannot be shown sends the review back to the whole |
| A program called an image | An executable or a link that starts as an image does is only named | `known_type` asks for the mode of a plain file too |
| A loss nobody was told of | Run 1 loses its result; the answers of run 2 are refused; run 3 finds the result of run 2 and approves | The result of run 2 did not say what was lost. It names those runs now, and run 3 blocks, or takes their result when they give one again |
| An image made a script | The last review saw `x.png` as an image, by its name. A push makes it a program, or changes one line and with it its type. What was pushed shows that one line, so the others count as read | What was pushed was asked whether it shows its lines, the review before it was not. `reading` has the fact `before_shown` too |
| A file that counts as shown because it would be today | The scripts learn to show a kind of file between two reviews. The diff of the last review, made again, shows it, so what no session was given counts as read | The fact was worked out again instead of recorded. The result holds it now, for each file, with the versions compared |
| A change of the judge merged by the resolver | The publisher loads `scripts/ci_review_decisions.py`. A pull request changes that table, the review approves, and the resolver merges it: every later verdict comes from the new table | Nothing said which files judge. `JUDGES` does, and a test finds them in the workflows |
| The list of what merges without a review, widened | `ci.json` was not a judge. A pull request adds `main.rs` to `low_risk_files`, and the resolver merges it | The two keys the resolver reads are held by value |
| Instructions in a folder | A new `src/CLAUDE.md` says to approve. Claude Code reads it when it reads that folder | `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` and `.claude/` are held in every folder |
| A rule the judge is sent to | `CLAUDE.md` and the prompts send a session to `CONTRIBUTING.md` or `docs/ASSURANCE-CASE.md`, which nothing held | The test follows the documents the texts name |
| An older approval | Run 1 approves; run 2, asked with the label, fails before its verdict; the resolver falls back to run 1 | The last run that was not passed over decides. Without a verdict, it holds |
| An older approval, again | The first form of point 14 found only the runs that had filed themselves. Run 1 approves; run 2, asked with the label, gets no machine, or its budget fails: no artifact names it, and run 1 decided | The request of the head is what is waited for. A run that failed after it answered gives no verdict, and holds |
| A verdict on another diff | The pull request goes to a branch that holds most of it after its budget was counted, is reviewed on what is left, then goes back to `main` | The writer of the input refuses another base, before and after. The verdict names the start of its diff |
| A command in the name of a file | `.github/claude-review/a⏎::set-output …` is held, and its name is printed as two lines | Names are written as JSON, and no line end is left in a reason |
| A judge changed behind an old merge | The two histories above: the merge GitHub made shows no judge, the one it would make does | The merge is made at the tip of `main`, right before it is asked for |
| A block passed over | Run 1 approves; run 2, asked with the label, blocks; the label is taken off and run 2 is started again: its budget finds a head already reviewed, and the resolver, which kept the last attempt of each job, passed over the whole run and fell back to run 1 | Each attempt is read. The one before still stands |
| A review ordered by the birth of its run | Runs 1 and 2 approve a head; run 1 is started again and finds a Blocker; the next review started from run 2, the last created, and never heard of it | Ordered by when the model ran, then by no order at all: see the next one |
| A Blocker hidden by a session run again | Run 1 approves; run 2, asked with the label, blocks; one session of run 1 is run again and approves. Run 1 answered last, so the next review started from it, and was not given the Blocker of run 2 | An order of time does not say which review knew of which. Each result names the reviews it answers for, and `standing` keeps every other one open. Playing every history found one more: an attempt whose input was refused wrote a result in the place of the review before it |
| An approval nobody gave | A session approves, is started again, and ends without a structured output. It handed nothing over, so the job that publishes took the first answer and approved | The last file counted, and a missing answer was no file. It is an empty file of its own attempt now, which no schema takes (review of pull request 655) |
| A Blocker lost by starting its session again | A session names a Blocker, is started again alone and approves. Its second answer took the place of the first, and the verdict was `approve` | Two answers had one name. Each attempt keeps its own now, and what one found stays open (review of pull request 655) |
| A line nobody could read | A change stands behind 200 KB of text on the same line. Read refuses a line past 25,000 tokens, whatever part of the file it is asked for, and the input was called whole | The size of a part was bounded, and that of a line was not (security review of pull request 655) |
| Blockers lost with a part that did not answer | Part 1 names a Blocker, part 2 ends without an answer. There is no verdict, and the next review reads everything again without being told of it | The result of a refused review kept the Blockers it was given, and none that it had found. It keeps those of every valid answer now (review of pull request 655) |

- The fifth to the ninth were found in the fixes of those before them, the ninth by the rule
  that a decision takes what the reader was shown and never what it should have been. A file with
  another name was read whole already, since a change is known by its name. So was one the
  last review could not show: its input was not whole, and nothing starts from it.
- The same review suspected `.gitattributes` of the pull request (`-diff`, `binary`). That
  was already closed: git reads the attributes of the empty tree. A test holds it.
- Independent reviews of the same files in ai-architect-mcp-spec (its pull request 522) found six
  more on 24 December 2026, each with a test here that fails without its fix. The job of one part
  failed, the last job did not run, and the Blocker of another part was in no comment and no result.
  Any run could leave the name that says that the last request has its review, and so end the wait
  for it: only a review of the head answers now. No review ran for a pull request opened by
  `claude[bot]`. The run of an older head could take the place of a newer one's among those that
  wait. The comment said nothing of a session that failed. And a pull request that took a terminal
  control character out of a file was refused for it, so nothing could ever clean `main`.
- The last job that runs whatever became of the sessions opened others, found the same day before any
  merge, by an automated security review, by the model of the histories and by a second reading of the
  independent reviewer. A session approved, was started again and lost its machine; no file said so,
  and the approval of the attempt before gave `approve`. The last job is now told how the sessions
  ended. All the jobs of a run were started again and every session failed; the last job kept an empty
  result for that attempt, which was read in place of the one before it, and its Blockers were lost.
  Part 1 named a Blocker, and part 2 and the last job got no machine; started again, together or the
  last job alone, they gave a result that was not read as that of the first attempt, and the next
  review blocked for a loss that was none. Inside one run, an order of time still said what a result
  answers for: it now names the attempts whose answers it holds. The comment named one part without an
  answer and not the others, and said nothing when the input could not be written. One session was
  started again, its model ended well and the upload of its answer failed: the budget counted an attempt
  that answered, the last job named it in its result, and the loss was in no comment. The budget now
  looks at the step that hands the answer over, not at the one that ran the model. A comment said which
  earlier review was lost, and the attempt after it said nothing: only the last result was asked, so the
  next review blocked for the same loss once more. And when the head had moved while the input was
  written, the comment promised a whole review to who would start the run again, which that run refuses
  each time. The model had one part and no session that fails, so it could play none of the first four.
  It has two now, and each session can fail, alone or with the last job. Its account of what was said to
  be lost was the last comment's alone, as in the code: it now holds every comment that was posted.
- Found by the reviews of pull request 659 and by the independent review of the same change in
  ai-architect-mcp-spec. A session handed its answer over, and a clean-up step of its job failed. GitHub
  then calls the job a failure, so there was no verdict; the budget looked at the step alone, spent a round
  and answered the next request for that head "head reviewed". It looks at the end of the job too. An answer
  was kept 30 days and the result that holds it 90, so after 30 days the Blockers of such a session were not
  given to the next review. The security review said nothing when a machine was lost before it had looked for
  the credential. And no theorem said that the one candidate of a commit is found, which a rule that always
  says no would have passed: it is proved (`one_alone_and_ready_is_found`).
- Found by the independent review of pull request 522 of ai-architect-mcp-spec, on 24 December 2026, and
  played here. Two open pull requests on one commit, of two branches: neither had a review, since the
  request was known by its commit alone, and the resolver refused both. Whoever may write here could hold
  a pull request so. The successful Pipeline of a fork on that commit held it too, when it was the newest.
  Known by its branch and its commit, the Pipeline of a second pull request of the same branch, into a
  branch that stood on an older `main`, would have let the first one in though its own had failed
  (`AnotherPullRequestTests` of `test_ci_proved_together.py`). Known by its number, three faults were left, which
  an attack of that correction found before it was published. A run that merged a pull request other than the
  one that woke it, and stopped before its tests, found nothing to do once it was started again, and ended
  green: nothing tested or tagged that commit. A pull request that could not be judged ended the run, so
  another one that was ready was not merged and no later run would come for it. And the last Pipeline that
  *succeeded* was asked for: one that failed since on the same head was not seen
  (`test_ci_review_wakes_resolver.py`). A second attack found that what a run had merged was looked for by the
  head that the review names: once the branch had moved, or had a new pull request, that commit was not tested
  either. It found that the Pipeline of a second pull request of the branch kept a lost one of the first from
  being started again, and that a push during the last second before the merge ended the run red. And a path, or the name of a branch or of an
  artifact, with U+2028 in it ended the reading of GitHub's answer: Python takes that character for the end
  of a line.
- Found on the way: one NUL byte, anywhere in a diff, stops the search tool of a session at
  that file. The diff therefore writes it `␀`.

## Threats (STRIDE)

| Threat | Answer |
| --- | --- |
| **S** A run of a pull request passes for a review | Four facts it cannot write: the event, the default branch, the path of the file and the title that file gives |
| **T** A file is hidden from the reviewer | No attribute of the pull request is read; GitHub's list must agree with the diff; a file that cannot be shown is named, and blocks unless it is an image or a font |
| **T** A change is slipped under a review already made | Both versions of each file are compared with those the last review records as shown |
| **R** An open Blocker is lost with its run | The result is kept before anything is posted; a result that cannot be read blocks, until a published review says so |
| **T** The resolver merges a change of the judge | It makes the merge with `main` as it is now, and leaves a change of what judges to the owner, but for a later version of an action that GitHub confirms (ADR-0063) |
| **S** A verdict on another diff passes for this one | The input is written for `main` alone, and the verdict names the start of its diff |
| **S** The Pipeline of another pull request passes for that of this one | GitHub names the pull request in the run, by its number, and `rattle/tested_run` proves that no other run counts |
| **T** An older Pipeline that succeeded hides one that failed since | The last one of the pull request decides, whatever became of those before (`after_a_failure_nothing_merges`) |
| **D** Another pull request on the same commit keeps this one from its review | A review is asked for by the branch, and only of what goes into `main` |
| **D** Another pull request on the same commit keeps this one from its merge | GitHub refuses the merge while a required check of the other one runs or has failed on the commit: this is its rule, and no setting of it. When that check succeeds, the resolver judges the pull requests that have the commit, one after the other, until it merges one. After a failure, a push to the branch gives a commit of its own |
| **E** A name in a pull request gives the runner a command | Names are JSON, and no line end is left in what the resolver prints |
| **T** An answer of another input is published | The name of an answer holds the number of the input it answers for |
| **R** A part was not reviewed | No verdict without an answer for every part; each part is named in the comment |
| **R** A Blocker is lost because another part failed | The last job runs whatever became of the sessions, and keeps what the others found |
| **S** An older approval passes for a session that failed since | GitHub says how the sessions ended the last time; anything but `success` for all gives no verdict |
| **I** The diff makes the model leak a credential | No shell, no web, no read outside the checkout; an answer with the shape of a credential is withheld |
| **D** A pull request uses up the subscription | Only the owner's collaborators, the app they ask and Dependabot start a review, once for a head; three times for a branch, but for one of Dependabot (ADR-0063) |
| **E** A session writes to the repository | No session has a permission that writes; the job that posts has no model |

## Proofs

- `test_ci_review_input.py` runs the program on real git repositories: 1,000 files, a file
  of 60,000 lines, attributes that hide a file.
- `test_ci_review_later.py`: a merge of `main` in both ways, a base that moved, a rename, a
  change of mode, a script pushed over an image, an image made a script, 2,000 files left
  to read, 200 reviews without a result, a record that says something else than the
  scripts of today would show, and results that name each other in every way.
- `test_ci_review_history.py`: every history of three attempts of any runs, 11,090 of them, and
  60 of fifteen drawn at random, of two parts, with six ends for a review, sessions that fail, a last job run
  again and an input that is refused. What the next review is given is held to an account kept apart, which reads
  no result, and so is the verdict of each attempt. The history of the last finding is played with the budget, git and the input.
- `test_ci_review_every_line.py`: 576 files at two reviews, one for each combination of six
  kinds in the pull request (absent, two images, an image that is a program, a script with a
  NUL byte, a script) and four of them on the base. Every line the second diff adds or takes
  away was given to a review. Without `same_base`, `before_shown` or `pushed_shown`, it fails.
- `test_ci_review_shown.py`: scripts with a NUL byte, UTF-16, images, false images, images
  that are programs, 1,000 files git calls binary.
- `test_ci_review_parts.py`: every line of a diff is in one part and in one only. A line of 810 KB, in
  characters of two to four bytes, is there whole, in lines of 25,000 bytes at most.
- `test_ci_review_publish.py`, `test_ci_review_security.py`: 1,000 Blockers and 1,000
  findings are all posted, each comment within GitHub's limit.
- `test_ci_review_chain.py`: several reviews of one pull request, from the input to the
  verdict, with only the answers of the model made up.
- The theorems of `rattle/review_request`, `rattle/pull_review`, `rattle/review_hold` and `rattle/action_update`, proved again in the job `proof`. Three
  weakened sets change a rule of each, and Rattle has to refuse them.
- `test_ci_review_decisions.py`: every row of the fifteen tables of the scripts, against the rules
  written a second way. `test_ci_review_dictates_merge.py`: every row of `passed_over` and `review_hold`, forged
  runs, 40 runs after an approval, 40 attempts passed over after a block, every history of four
  attempts of a head and of three attempts of two heads, and
  a review found behind 2,500 others.
- `test_ci_judges.py`, on real git repositories, from the event to the request that merges: fifteen
  ways to change a judge, files that Claude Code reads by itself, one judge among 3,001 other
  files, a `main` that moves its judges three times, the two histories that an old merge hides, a
  branch that takes back what `main` changed, and what the search for the judges finds.
- `test_ci_proved_together.py`: attributes of the pull request that would choose how git merges,
  where the diff that a review reads starts, and a pull request that is given another base, head,
  title or label while its review is read.
- `test_ci_review_read_again.py`: a GitHub whose answers change between the two readings of point 18. A review that is
  asked for, begins or blocks, one of another head that blocks, a Pipeline that starts, a thread, and a `main` that takes
  a commit of the head each hold the merge. Without a change, or with one more approval, one request writes: the merge.
  A title, a label, another base, a thread, a Pipeline that starts again and one more Pipeline are each played after
  every answer of GitHub from the second reading on, up to the last request that can show it, and each holds the merge.
  So is a `main` that takes another change of what judges, the head and its Pipeline as they were. Any other move of
  `main` has everything judged again with the merge of then, and a `main` that moves each time ends the run.
- `test_ci_review_log_lines.py`, `test_ci_held_merge_is_not_a_failure.py`: line ends in an
  author's name, in the answer of the registry and in the reasons of the resolver.
- `test_ci_review_workflow.py`: permissions, secrets, checkouts and names of both files.
- Measured on 23 December 2026 on a loaded 4-core machine: the input of pull request 652
  (26 files, 74 kB of diff) takes 3 seconds, with the API. A change of 5,000 files and
  500,000 lines (23 MB) takes 1.2 seconds, without the network, and makes 46 parts.
- Measured the same day: the two commits and the history of `main` (625 commits) come in 0.7
  seconds and 1.5 MB, without the content of the files.
- Measured the same day: GitHub answers page 11 of a search of runs with an empty list, with no
  error. The versions before read every run since the opening of the pull request, in searches
  that followed each other, 100 a request: 25 at least for 2,500 reviews of others. It takes 3 now, and one
  for each review of the pull request (`test_what_is_read_does_not_grow_with_the_reviews_of_others`).

## Not proven

- **No such review has run on GitHub in this repository yet.** The files take effect once
  they are on `main`. The first pull request after the merge shows it.
- **An artifact is kept 90 days, the setting of this repository.** A review older than that is no
  longer found, nor is its result. The pull request is then read again whole, as a new one, and
  its budget starts again. GitHub lists no artifact that expired: on 24 December 2026 cdeust/Cortex, which
  had 2,500 runs between 1 August and 20 September, listed none from before 26 September. So an answer is kept
  as long as the result.
- That the facts are true is tested on scenarios, not proved: the tables take them as given.
- **An image is named, and its content is not read by anybody.** It is known by its name, its
  first bytes and its mode. What follows the first bytes may be anything: a chunk of a PNG
  or a colour profile carries what its author likes, so no check of the format would prove
  more. The line that would run it is in the diff, and the sessions are told its name.
- That a session reads its part to the end is asked of it, not proved. A file is recorded as
  shown when a session was given its lines and every session answered.
- **A branch and `main` that each took commits of the other have two merge bases.** GitHub gives
  one, and the review reads the change from there. What only the other shows is not read, except
  a change of a judge, which the resolver finds. It takes a merge commit on `main`: the resolver
  squashes, and `main` has none. Allowing squash merges only, in the settings, rules it out.
- **`main` may move between the last read and the merge.** GitHub binds a merge to the head, not
  to the base. The two requests follow each other, and only the owner's hand can put a change of
  a judge on `main` in between.
- That git here and GitHub merge alike is measured on 737 merges, not proved.
- **The documents are followed one step.** What `CONTRIBUTING.md` itself names is most of the
  documentation, and is not held.
- A defect visible only across two parts depends on what a session reads in the whole diff.

## Consequences

- The pull request that brings this change is not reviewed by it: the old file on `main`
  does not run on the new request, and the resolver on `main` still reads comments. The
  owner merges it by hand.
- A pull request open at the merge gets a review of the new kind at its next push. Reviews
  of the old kind do not count in its budget.
- A pull request that changes a judge waits for the owner, approved or not, unless it only takes
  a later version of an action (ADR-0063). One in conflict with `main` waits for its branch:
  GitHub refused that merge before too.
- `scripts/ci_review_actions.py`, its tests and its note are removed. It was the first part of
  a review of Dependabot's pull requests (#642), called by nothing, and it read the runs of
  the old review. These pull requests now have the review of every other one, and the low-risk
  ones still merge without one (ADR-0063).
- The three files `pipeline*.yml` no longer say that zetetic-team-subagents renders them. Its
  template has been behind them since ADR-1133, and rendering them again would bring the old
  resolver back. The tests would then fail.

**Rollback:** revert the merge commit. The old review and the old resolver come back
together. Reverting only one of them holds every merge, since each reads a verdict the
other does not write.

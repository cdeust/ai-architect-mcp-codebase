# ADR-0065: the Claude reviews run from the default branch, on a pull request of any size

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** `.github/workflows/claude-review-request.yml`, `claude-review.yml`,
`claude-security-review.yml`, `pipeline-post-merge.yml`; `scripts/ci_review_*.py`;
`.github/claude/answer.py`; `.github/claude-review/`; `.github/claude-security-review/`;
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
   Nothing of the request is believed but its head commit. The rest is read from the API.
2. **Git reads the change, once, before any model.** The job `input` fetches the head and
   its merge base, and writes the diff, the files and the description as data. It reads no
   `.gitattributes` of the pull request, so none can hide a file. It compares the files of
   the diff with GitHub's list. A file git takes for binary is shown as text. An image or a
   font is named instead, unless its mode makes it a program or a link. A file that can be
   neither shown nor recognised blocks the review.
3. **The diff is divided, and one session answers for each part.** The sessions run side by
   side. A part holds whole files up to 512 KiB; a longer file goes on in the next part.
   Each session also has the whole diff beside its part.
4. **The sessions only read.** They have no shell, no web access and no token that writes.
   They return JSON, which `.github/claude/answer.py` hands over as a file.
5. **A job without a model publishes.** It sums the answers, posts as many comments as
   needed, and ends with the step `Verdict approve` or `Verdict block`.
6. **The resolver reads that step, and no comment.** It takes only a run of the default
   branch's file whose title names the branch and the head of the pull request.
7. **What this repository had stays.** Three reviews for a pull request, one more with the
   label `claude-rereview`; a later review reads what the last one has not read, and
   answers for the Blockers it left open; the same models, effort and false-positive rules.
8. **What a later review reads is decided file by file, from what the last one was shown.**
   Each review records, for each file, the two versions it compared and whether the lines
   were shown to a session. The next review compares that record with the change of today.
   A change that was shown is left out. What was pushed on top of it is read. When the base
   side moved too, or when the lines of what was pushed, or of the change under it, were not
   shown, the whole change of the file is read again. Nothing is worked out again from the
   two commits: the scripts may have changed, and would say what should have been shown.
9. **A result that cannot be read is unknown, never empty.** The next review takes the
   Blockers of the last result it can read, reads the whole pull request again, blocks, and
   says which run lost its result and what to do. The review after it starts from there. A
   review that could not be published hands the loss on, and the next one says it.
10. **The owner merges by hand what changes the judge.** A pull request cannot change its own
   verdict, but the resolver could have merged a change of the scripts that every later
   verdict comes from. It now holds a pull request that changes one of these, and names it:
   both reviews (their workflows, programs, prompts, shapes and settings), what they tell a
   session to read (`CLAUDE.md`, `docs/agent-guidance.md`, `.claude/`, where Claude Code also
   finds its settings), and the two files of the merge chain. The list is `JUDGES`, in the
   resolver. A test finds the files again, from the workflows and from what their programs
   load, and fails when one is not in the list.
   The resolver compares the two sides of the merge GitHub made of the head to test it. It
   opens the few folders that lead to a judge, so the number of files changes nothing. GitHub
   runs the tests of a pull request on that merge, so it is there once they are green.
   `pipeline.yml` and `ci.json` say what the tests are; a change of them stays with the
   review. From 1 November to 23 December 2026, 5 of the 52 commits of `main` touched a judge.

### Decisions, each a function of named facts

`scripts/ci_review_decisions.py` holds all but the last two and asks nothing of anybody.
Those are in the resolver, which runs without a checkout. The facts are booleans, so
each function is a finite table that a proved program can print, as in ADR-0059.

| Decision | Facts | Says |
| --- | --- | --- |
| `admission` | `pull_found`, `budget_left`, `asked_again`, `head_reviewed` | `review`, or why no model is called |
| `scope` | `result_whole`, `results_known`, `pushed_known`, `pushed_shown`, `head_moved` | `since` (start from the last review) or `whole` |
| `reading`, for a file | `before_shown`, `same_change`, `same_base`, `modified_since`, `pushed_shown` | `read` (nothing more), `pushed` or `whole` |
| `seen`, for a file | `given_whole`, `lines_shown` | whether the result records that its lines were shown |
| `display`, for a file git calls binary | `known_type`, `readable`, `removed` | `shown`, `named` or `cut` |
| `complete` | `lists_agree`, `files_shown`, `controls_found` | whether the sessions have the whole pull request |
| `verdict` | `input_complete`, `results_known`, `all_answered`, `all_approve`, `blocker_open` | `approve`, `block` or `none` |
| `explained`, for a part | `approves`, `names_blocker`, `earlier_open` | whether its answer says what it blocks on |
| `resumable` | `input_complete`, `all_answered`, `all_explained` | whether the next review may start from this one |
| `loss_carried` | `results_known`, `loss_said` | whether the next review is told which results are lost |
| `_review_hold` | `running`, `given`, `approves` | empty, or why the merge waits |
| `_judge_hold` | `merge_known`, `judge_changed` | empty, or why the owner merges it |

What follows from them:

- An input that is not whole gives `block`, whatever the sessions answer. So does an earlier
  review whose result cannot be read.
- Each change the pull request makes was read by a review, in the form it has now. A merge
  that keeps the branch's files, a revert that comes through `main`, or a `main` that took
  a commit of the branch brings the file back to the reviewer.
- A line the pull request adds is never left to a diff that does not show it: what was
  pushed is given only when it shows its lines, and only on top of a change whose lines were
  shown. An image that becomes a script is read whole, down to the lines nobody touched.
  An image that nothing changed is named again to each review, in one line.
- A result that is lost blocks until one published review has said so.
- A part that blocks without naming why sends the next review back to the whole. The
  Blocker of another part does not hide it.
- A part without an answer gives no verdict, and nothing merges.
- A Blocker of an earlier review stays open until the session that was given it says, with
  its reason, that it is settled. Silence keeps it open.
- A head is reviewed once, unless the label asks again.
- A review counts in the budget when every part ran the model, in one attempt or another.

### Bounds

Classes: **A** a format, **B** a limit of the platform, **C** a guard of a resource,
**D** a number somebody chose.

| Bound | Class | What becomes of it |
| --- | --- | --- |
| 300 files, 20,000 lines (diff GitHub presents) | B | No longer met: git gives the diff |
| 3,000 files (list of a pull request) | B | Past it, every listed file must be in the diff; the list no longer confirms the rest. The hold of a judge reads git's trees, not that list |
| 256 jobs for a matrix | B | Past it, a part holds twice as much, and again |
| 65,536 characters for a comment | B | The text goes on in another comment, cut between two lines |
| 128 KiB for one environment variable | B | An answer goes by a file |
| 1,000 runs for one search | B | The search goes on from the oldest run it gave |
| 512 KiB for a part | C | Divides the work and refuses nothing; the size architect-os measured for one session |
| 21 findings, 60,000 characters (security review) | D | Removed |
| 8,000 first bytes, where git looks for a NUL byte | B | No longer decides what is shown |
| 3 reviews for a pull request | Owner's rule (ADR-1119) | Kept |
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
- **No automatic retry of a session that failed.** It is started again by hand, alone.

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
- **An extension to recognise an image.** The author chooses the name. The first bytes must
  agree with it ([MIME Sniffing](https://mimesniff.spec.whatwg.org/#matching-an-image-type-pattern)).
- **Every file as text, images too.** An image holds terminal control bytes, which refuse
  the whole pull request.

### What a review of this change found

An automated security review read each version on 23 December 2026. Each finding was
reproduced on real commits before its fix.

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
| A change of the judge merged by the resolver | `publish.py` loads `scripts/ci_review_decisions.py`. A pull request changes that table, the review approves, and the resolver merges it: every later verdict comes from the new table | Nothing said which files judge. `JUDGES` does, and a test finds them in the workflows |

- The fifth to the ninth were found in the fixes of those before them, the ninth by the rule
  that a decision takes what the reader was shown and never what it should have been. A file with
  another name was read whole already, since a change is known by its name. So was one the
  last review could not show: its input was not whole, and nothing starts from it.
- The same review suspected `.gitattributes` of the pull request (`-diff`, `binary`). That
  was already closed: git reads the attributes of the empty tree. A test holds it.
- Found on the way: one NUL byte, anywhere in a diff, stops the search tool of a session at
  that file. The diff therefore writes it `␀`.

## Threats (STRIDE)

| Threat | Answer |
| --- | --- |
| **S** A run of a pull request passes for a review | Four facts it cannot write: the event, the default branch, the path of the file and the title that file gives |
| **T** A file is hidden from the reviewer | No attribute of the pull request is read; GitHub's list must agree with the diff; a file that cannot be shown is named, and blocks unless it is an image or a font |
| **T** A change is slipped under a review already made | Both versions of each file are compared with those the last review records as shown |
| **R** An open Blocker is lost with its run | The result is kept before anything is posted; a result that cannot be read blocks, until a published review says so |
| **T** The resolver merges a change of the judge | It compares what judges on both sides of the merge, and leaves a change of it to the owner |
| **T** An answer of another input is published | The name of an answer holds the number of the input it answers for |
| **R** A part was not reviewed | No verdict without an answer for every part; each part is named in the comment |
| **I** The diff makes the model leak a credential | No shell, no web, no read outside the checkout; an answer with the shape of a credential is withheld |
| **D** A pull request uses up the subscription | Only the owner's collaborators start a review, once for a head, three times for a branch |
| **E** A session writes to the repository | No session has a permission that writes; the job that posts has no model |

## Proofs

- `test_ci_review_input.py` runs the program on real git repositories: 1,000 files, a file
  of 60,000 lines, attributes that hide a file.
- `test_ci_review_later.py`: a merge of `main` in both ways, a base that moved, a rename, a
  change of mode, a script pushed over an image, an image made a script, 2,000 files left
  to read, 1,000 reviews without a result, a record that says something else than the
  scripts of today would show.
- `test_ci_review_every_line.py`: 576 files at two reviews, one for each combination of six
  kinds in the pull request (absent, two images, an image that is a program, a script with a
  NUL byte, a script) and four of them on the base. Every line the second diff adds or takes
  away was given to a review. Without `same_base`, `before_shown` or `pushed_shown`, it fails.
- `test_ci_review_shown.py`: scripts with a NUL byte, UTF-16, images, false images, images
  that are programs, 1,000 files git calls binary.
- `test_ci_review_parts.py`: every line of a diff is in one part and in one only.
- `test_ci_review_publish.py`, `test_ci_review_security.py`: 1,000 Blockers and 1,000
  findings are all posted, each comment within GitHub's limit.
- `test_ci_review_chain.py`: several reviews of one pull request, from the input to the
  verdict, with only the answers of the model made up.
- `test_ci_review_decisions.py`: every row of the ten tables of the scripts.
  `test_ci_review_dictates_merge.py`: every row of `_review_hold`, forged runs, and a
  review found behind 2,500 others.
- `test_ci_review_judges.py`: every row of `_judge_hold`; ten ways to change a judge, on real git repositories; one
  among 3,001 other files, with as many requests as for one file; a branch that takes back a
  change of `main`; and the search for the files that judge.
- `test_ci_review_workflow.py`: permissions, secrets, checkouts and names of both files.
- Measured on 23 December 2026 on a loaded 4-core machine: the input of pull request 652
  (26 files, 74 kB of diff) takes 3 seconds, with the API. A change of 5,000 files and
  500,000 lines (23 MB) takes 1.2 seconds, without the network, and makes 46 parts.
- Measured the same day: GitHub answers page 11 of a search of runs with an empty list, so
  the search ends cleanly at its 1,000 results.

## Not proven

- **No such review has run on GitHub in this repository yet.** The files take effect once
  they are on `main`. The first pull request after the merge shows it.
- The twelve decisions are tested on every row and not proved in Rattle. That proof comes
  before the delivery of this change.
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
- The merge that GitHub made of a head may be older than `main`. If `main` took a part of the
  branch since, by hand, and that part changed a judge that the branch then put back, the
  resolver does not see it.
- A defect visible only across two parts depends on what a session reads in the whole diff.

## Consequences

- The pull request that brings this change is not reviewed by it: the old file on `main`
  does not run on the new request, and the resolver on `main` still reads comments. The
  owner merges it by hand.
- A pull request open at the merge gets a review of the new kind at its next push. Reviews
  of the old kind do not count in its budget.
- A pull request that changes a judge waits for the owner, approved or not. So does one in
  conflict with `main`, of which GitHub makes no merge: its merge was refused before too.
- `scripts/ci_review_actions.py`, its tests and its note are removed. It was the first part of
  a review of Dependabot's pull requests (#642), called by nothing, and it read the runs of
  the old review. Such a pull request still gets no review here, as before; the low-risk
  ones still merge without one.
- The two pipeline files are rendered by zetetic-team-subagents. Its template must take the
  same change, or the next rendering brings the old resolver back.

**Rollback:** revert the merge commit. The old review and the old resolver come back
together. Reverting only one of them holds every merge, since each reads a verdict the
other does not write.

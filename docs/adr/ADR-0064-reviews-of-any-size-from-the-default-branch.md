# ADR-0064: the Claude reviews run from the default branch, on a pull request of any size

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
   the diff with GitHub's list.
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
   label `claude-rereview`; a later review reads what was pushed since the last one, and
   answers for the Blockers it left open; the same models, effort and false-positive rules.

### Decisions, each a function of named facts

`scripts/ci_review_decisions.py` holds the first four and asks nothing of anybody.
The fifth is in the resolver, which runs without a checkout. The facts are booleans, so
each function is a finite table that a proved program can print, as in ADR-0059.

| Decision | Facts | Says |
| --- | --- | --- |
| `admission` | `pull_found`, `budget_left`, `asked_again`, `head_reviewed` | `review`, or why no model is called |
| `scope` | `result_whole`, `pushed_known`, `head_moved` | `since` (what was pushed) or `whole` |
| `complete` | `lists_agree`, `controls_found` | whether the sessions have the whole pull request |
| `verdict` | `input_complete`, `all_answered`, `all_approve`, `blocker_open` | `approve`, `block` or `none` |
| `_review_hold` | `running`, `given`, `approves` | empty, or why the merge waits |

What follows from them:

- An input that is not whole gives `block`, whatever the sessions answer.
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
| 3,000 files (list of a pull request) | B | Past it, every listed file must be in the diff; the list no longer confirms the rest |
| 256 jobs for a matrix | B | Past it, a part holds twice as much, and again |
| 65,536 characters for a comment | B | The text goes on in another comment, cut between two lines |
| 128 KiB for one environment variable | B | An answer goes by a file |
| 1,000 runs for one search | B | The search goes on from the oldest run it gave |
| 512 KiB for a part | C | Divides the work and refuses nothing; the size architect-os measured for one session |
| 21 findings, 60,000 characters (security review) | D | Removed |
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
  repository. Without it, the next review reads the whole pull request again.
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

## Threats (STRIDE)

| Threat | Answer |
| --- | --- |
| **S** A run of a pull request passes for a review | Four facts it cannot write: the event, the default branch, the path of the file and the title that file gives |
| **T** A file is hidden from the reviewer | No attribute of the pull request is read, and GitHub's list must agree with the diff |
| **T** An answer of another input is published | The name of an answer holds the number of the input it answers for |
| **R** A part was not reviewed | No verdict without an answer for every part; each part is named in the comment |
| **I** The diff makes the model leak a credential | No shell, no web, no read outside the checkout; an answer with the shape of a credential is withheld |
| **D** A pull request uses up the subscription | Only the owner's collaborators start a review, once for a head, three times for a branch |
| **E** A session writes to the repository | No session has a permission that writes; the job that posts has no model |

## Proofs

- `test_ci_review_input.py` runs the program on real git repositories: 1,000 files, a file
  of 60,000 lines, attributes that hide a file, a merge of `main` between two reviews.
- `test_ci_review_parts.py`: every line of a diff is in one part and in one only.
- `test_ci_review_publish.py`, `test_ci_review_security.py`: 1,000 Blockers and 1,000
  findings are all posted, each comment within GitHub's limit.
- `test_ci_review_chain.py`: two reviews of one pull request, from the input to the
  verdict, with only the answers of the model made up.
- `test_ci_review_decisions.py`: every row of the four tables.
  `test_ci_review_dictates_merge.py`: every row of the fifth, forged runs, and a review
  found behind 2,500 others.
- `test_ci_review_workflow.py`: permissions, secrets, checkouts and names of both files.
- Measured on 23 December 2026 on a loaded 4-core machine: the input of pull request 652
  (26 files, 74 kB of diff) takes 3 seconds, with the API. A change of 5,000 files and
  500,000 lines (23 MB) takes 1.2 seconds, without the network, and makes 46 parts.
- Measured the same day: GitHub answers page 11 of a search of runs with an empty list, so
  the search ends cleanly at its 1,000 results.

## Not proven

- **No such review has run on GitHub in this repository yet.** The files take effect once
  they are on `main`. The first pull request after the merge shows it.
- The five decisions are tested on every row and not proved in Rattle. That proof comes
  before the delivery of this change.
- That a session reads its part to the end is asked of it, not proved.
- A defect visible only across two parts depends on what a session reads in the whole diff.

## Consequences

- The pull request that brings this change is not reviewed by it: the old file on `main`
  does not run on the new request, and the resolver on `main` still reads comments. The
  owner merges it by hand.
- A pull request open at the merge gets a review of the new kind at its next push. Reviews
  of the old kind do not count in its budget.
- `scripts/ci_review_actions.py`, its tests and its note are removed. It was the first part of
  a review of Dependabot's pull requests (#642), called by nothing, and it read the runs of
  the old review. Such a pull request still gets no review here, as before; the low-risk
  ones still merge without one.
- The two pipeline files are rendered by zetetic-team-subagents. Its template must take the
  same change, or the next rendering brings the old resolver back.

**Rollback:** revert the merge commit. The old review and the old resolver come back
together. Reverting only one of them holds every merge, since each reads a verdict the
other does not write.

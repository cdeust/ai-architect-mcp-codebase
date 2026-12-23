# ADR-0063: the review of a Dependabot pull request is made in the run that follows its Pipeline

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** issue #635; `.github/workflows/claude-dependabot-review.yml`; `.github/claude-dependabot-review/`;
`scripts/ci_dependabot_review.py`; `scripts/ci_resolver.py`; `scripts/ci_merge_policy.py`; ADR-0058 (a low-risk update
merges without a review).

## Context

- The resolver merges a pull request when the Claude review of its head approves. One case differs: a minor or patch
  update of `Cargo.lock` and `Cargo.toml` by Dependabot. Any other Dependabot pull request needs the review: an update of
  the pinned actions, since it changes `.github/`, and a major update of a crate.
- `claude-review.yml` skips the runs that Dependabot starts. GitHub gives them the secrets of Dependabot and not those of
  the repository, on a re-run too, so the review would have no credential.
- So these pull requests could not merge. #629 waited until the owner merged it by hand on 19 December. The pinned
  actions are what a frozen security fix hides in, and their updates were the ones that waited for a person.
- A first part of an answer was in the repository since #642, not installed: a separate workflow started by the Pipeline,
  whose evidence the resolver would look for among all the runs of both review workflows.

## Decision

1. **The review is a part of the run that follows the Pipeline.** `Pipeline after merge` starts by `workflow_run`: GitHub
   reads it from the default branch and gives it the repository's secrets, whoever started the Pipeline. Before the
   resolver, that run calls `claude-dependabot-review.yml` when the actor of the Pipeline is Dependabot, which is the
   actor that `claude-review.yml` skips. The two conditions are complements, so a head has one review or the other.
2. **The review is asked for only when it is all that the merge lacks.** The job `admit` asks the resolver's own
   functions: the Pipeline passed on this head, the pull request is open, by Dependabot, not a low-risk update, without
   a hold, a draft or an open thread. One review is made for each head, without a count: a count would leave a pull
   request that Dependabot rebased as stuck as before.
3. **Nothing of the pull request is checked out, built or run.** The checkout is the default branch. A trusted step writes
   the whole diff as a file. It also asks GitHub which commit each newly pinned version is, since the reviewer has no
   network: a pin that is another commit than the version it names is a blocker. A diff that GitHub refuses to give whole
   (above its own limit) fails that step and the merge is held: a review of a part would approve the rest unread.
4. **The secret reaches one job.** The caller passes it, and only the job `review` names it. That job reads: no shell, no
   network, no write scope, the managed settings of the security review.
5. **The verdict is an output of the same run.** The job `verdict` has no model and no secret. It checks the JSON of the
   reviewer against a schema, posts it as one comment, and gives `approve` or `block`. A blocker makes it `block`
   whatever the field says. The resolver takes that output, for the head that this run tested, and repeats all its own
   checks before the merge. It reads no comment and searches no history. The rule for the other pull requests,
   `_review_approves`, is unchanged.
6. **The resolver is a script.** The admission and the resolver ask the same questions, so the resolver moved from
   `pipeline-post-merge.yml` to `scripts/`, function by function. The job reads it from the default branch, at the commit
   the workflow itself comes from, as before.

A review that fails leaves the run red and the merge held; "Re-run failed jobs" makes the review and the resolver again.

## Alternatives rejected

- **A copy of the credential in the secrets of Dependabot.** The run that would receive it takes its workflow from the pull
  request, and the pull request changes the actions that this workflow runs: a compromised release of an action would
  receive the credential before anybody had reviewed it.
- **Low risk for an update of the pins.** It would merge unread the one kind of dependency that runs with the
  repository's tokens.
- **`workflow_dispatch` on the branch of the pull request.** It runs the workflow of that branch, with the secrets.
- **A separate workflow started by the Pipeline (#642).** Its run has the head of `main`, so the resolver could not find it
  by the head of the pull request. It would have to believe the title of a run, read the history of every run, which
  grows, and be started once more by the end of the review. A verdict in the same run needs none of that. Its code,
  which nothing called, is removed.

## Result

- The Dependabot pull requests that no review could reach have one, by the same model, effort and definition of a
  blocker as the others, and merge without a person when it approves.
- A pull request of a person costs nothing more: the new job is skipped.
- `scripts/tests/test_ci_review_dependabot.py` runs the admission and the resolver on one simulated GitHub, from the event
  to the merge. `scripts/tests/test_ci_review_dependabot_workflow.py` holds who names the secret, what is checked out,
  what may write, and what the publisher lets through.
- The admission was asked about two real pull requests, reading GitHub with its own code. For the Pipeline of #629 (run
  50289600481, actor Dependabot) it asks for a review once the pull request is taken as still open, and it finds the
  three versions that its diff pins. For #639, a low-risk update, it asks for none.

What only a hosted run can prove: the model step on a run whose actor is Dependabot. What it rests on was seen on 20
December: run 50619822219, started by Dependabot's #639, received `RELEASE_TAG_SSH_KEY` and published the tags.

# ADR-0063: an update of the pinned actions merges on its review

**Status:** Accepted
**Date:** 2026-12-23
**Decision-makers:** cdeust
**Related:** issue #635; `scripts/ci_action_pins.py`; `scripts/ci_merge_result.py`; `scripts/ci_judges.py`;
`scripts/ci_review_runs.py`; `scripts/ci_review_budget.py`; `scripts/ci_review_input.py`; `rattle/action_update`;
`rattle/merge_gate`; `.github/dependabot.yml`; ADR-0058 (a low-risk update merges without a review); ADR-0062, point 22
(what judges pull requests, which the owner merges); ADR-0065 (the reviews).

## Context

- The resolver merges a pull request when the Claude review of its head approves. One case differs: a minor or patch
  update of `Cargo.lock` and `Cargo.toml` by Dependabot. Any other pull request of Dependabot needs the review: an
  update of the pinned actions, since it changes `.github/`, and a major update of a crate.
- No review reached them. GitHub gives the runs that Dependabot starts no secret of the repository, on a re-run too,
  and `claude-review.yml` ran on such a run. #629 waited until the owner merged it by hand on 19 December. A pinned
  action never updates itself, so the updates that waited for a person were the ones that carry the fixes of the
  actions.
- ADR-0065 removes that cause. The reviews run on `workflow_run`, from the files of `main`. Such a run has the secrets
  of the repository whoever opened the pull request: run 50619822219, which followed Dependabot's #639, received
  `RELEASE_TAG_SSH_KEY` and published the tags.
- ADR-0062, point 22, adds another one. The resolver holds for the owner a merge that changes what judges pull
  requests. Those workflows pin actions, so each update of the actions would wait for a person again, approved or not.

## Decision

1. **There is one review.** `pull_of` in `scripts/ci_review_runs.py` finds a pull request of Dependabot as it finds
   one of an author that the repository trusts. Dependabot is known by the login and the type of its account, which
   GitHub gives. The branch has to be in this repository, as for the others. The actor of a run says nothing of whose
   pull request it is.
2. **What merges unread is not read.** The budget asks the resolver's own rule (`_is_low_risk`), so the two cannot
   disagree. It asks it of the same files: those that the merge would change in `main`, which git makes there as the
   resolver does. It is a fact of `admission` in `rattle/pull_review`. The label `claude-rereview` asks for a review all
   the same.
3. **No number bounds the reviews of Dependabot's pull requests.** The three of ADR-1119 bound the rounds between a
   review and the author who answers it. Dependabot answers none. It writes a new head by itself, when `main`
   conflicts with its branch or when a newer version is out, and that head needs an approval of its own: with a bound,
   the pull request would wait for a person again. A head is reviewed once, as for the others, and only an account
   that can write here can push one to that branch. The security review runs once.
4. **An update of the actions does not wait for the owner.** The resolver compares each file that judges with that of
   `main`, in the merge that it makes itself (ADR-0062, point 16). It goes on when each line that differs is an update
   of an action:
   - the line before and the line after are both a pin, `uses: owner/name[/path]@COMMIT # VERSION`, and nothing else;
   - they name the same action;
   - the version after is later than the one before (<https://semver.org/#spec-item-11>);
   - the commit after is the one that GitHub gives for the tag of that version.

   Everything else waits for the owner as before: another action, a line more or less, a comment, a mode, an older or
   an equal version, a version that GitHub does not know. The notice names the file and says why.

   The run of the pull request had the update already: it judged with its own copy of these files. The resolver asks
   the same of that copy, against the commit of `main` that the run started from. So the decision takes two facts,
   `updates_alone` and `by_updated_judges` of `merge_gate/together`. One alone would let a run count that other judges
   made, or hold every update for a copy that only had the update. GitHub knows no such version when it answers 404 or
   422 about its tag. When it does not answer, or refuses the question itself, nothing is known of the change: the job of
   the resolver ends in red, as for any other question without an answer.
5. **GitHub is asked by the resolver, about a tag.** It asks for `commits/refs/tags/VERSION` of the repository of the
   action, with its own client, and takes nothing from the answer of the review. A branch or a commit that has the
   name of a version gives nothing in that form. It asks only about an action that `main` pins already, once for each
   version.
6. **The rule is about the change and not about its author.** The pull request of a person with the same lines gets
   the same answer. Whoever writes them, the four facts say what the workflows will run.
7. **The reviewer is told what GitHub says of each pin.** It has no network. `review-input/pins.txt` has a line for
   each pin that the pull request adds under `.github/`: `same`, `different` or `unknown`, and the commit that GitHub
   gives. The rule is the resolver's. A pin that is `different` is a Blocker, and so is an update after which a
   workflow passes an input, reads an output or needs a permission that the new version no longer has.
8. **An action without a release has a pull request of its own.** `anthropics/claude-code-action` is pinned to a
   commit of its `main`: no version names it, so the owner moves it. `.github/dependabot.yml` leaves it out of the
   group, where it would hold every other update. The composite action of `.github/actions/` is now among the files
   that Dependabot reads.
9. **A pin names its exact version.** Fourteen pins of `actions/checkout` said `v7` and thirty-four `v7.0.1`, for the
   same commit; eight of `actions/cache` said nothing and one said `v6`. They now say `v7.0.1` and `v6.1.0`. `v7` is a
   tag that moves with each release, so the commit beside it stops being its commit. A test holds one version for each
   commit.

The decisions are proved for any number of differences (`rattle/action_update`: `pin`, `difference`, `differences`).
`each_is_an_update` says that differences that are updates alone have no other among them, `rewritten_has_a_rewrite`
that the owner is never asked for less, and `no_rewrite_is_enough` that nothing else is asked of them. They are a
program of their own, since they speak of the lines of a workflow and not of the merge. What holds the merge asks
`updates_alone` of `scripts/ci_action_pins.py` twice, once for each of its two facts, and `rattle/merge_gate` proves
what follows from them: `update_of_an_action_is_enough`, that such an update goes on when the rest passes, and
`other_judges_wait`, that a run judged by anything else does not count.

## What was built first, and why it is gone

A review of its own, made for Dependabot in the run that follows the Pipeline: a workflow, a prompt, a schema, a
publisher, an admission, and an input of its own. It gave its verdict to the resolver as an output of the same run. It
was right while `claude-review.yml` ran on the runs of the pull request. It never was on `main`. With ADR-0065 it was
a second answer to a question that has one: two prompts, two publishers and two rules for a verdict, to be kept alike
by hand. What it had and the other lacked is kept: the question about each pin (point 7), and the admission that asks
the resolver's rule (point 2).

## What this does not protect from

- **A release of an action that is itself hostile.** Someone who can publish in the repository of the action gives a
  new version a commit of their own. GitHub gives that commit for that version, and the four facts are true. The
  reviewer is shown the two lines, what Dependabot copies of the release notes in its description, and `pins.txt`. It
  is not shown the code of the action, and says so. The owner's hand would see no more: the page of the pull request
  has the same two lines and the same notes. What protects is around it. Dependabot proposes a version three days
  after its release at the earliest, which is its default
  (<https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference>). Each job
  has the permissions that it needs. The Pipeline of the pull request ran the new version of the actions that it uses,
  without a secret, before the merge. The actions of the reviews and of the merge chain have no such run before they
  are on `main`.
- **What an action loads when it runs**: another action by a tag, or a program that it downloads. A pin says nothing
  of it.
- **GitHub itself.** Its answer about a tag is an input, as every other thing that it says.

A tag that is moved later changes nothing here: a workflow runs the commit, and the next question is about the next
version.

## Alternatives rejected

- **The credential copied in the secrets of Dependabot.** The run that would receive it takes its workflow from the
  pull request, and the pull request changes the actions that this workflow runs: a hostile release would receive the
  credential before anybody had reviewed it.
- **Low risk for an update of the pins.** It would merge unread the one kind of dependency that runs with the
  repository's tokens.
- **The pins left out of what judges.** A pin that names another action, or another commit than its version says,
  would change every later verdict.
- **The verdict of the review as the proof of a pin.** The reviewer reads texts that the pull request wrote. The
  resolver asks GitHub.
- **The author as a fact.** A second commit on a branch of Dependabot has another author and the same pull request,
  and a person may write the same update. Neither changes what the workflows will run.
- **The version left out of the rule, so that any commit of the action passes.** Any fork of a public repository can
  put a commit in its network, and GitHub serves it under the name of the first repository
  (<https://docs.github.com/en/pull-requests/reference/forks>). A tag of the repository is written only by those who
  can push there.
- **An older version allowed, for a step back.** It brings back what a later version corrected. The owner makes it.

## Result

- Dependabot's pull requests get the review of every other one, by the same model and against the same bar, and merge
  without a person when it approves.
- `scripts/tests/test_ci_review_action_updates.py` plays the resolver on real merges: the update of several actions in
  several files goes on, and each other form of a change, listed there one by one, waits. It reads the pins of this
  repository too: each one that judges run has the form that the rule reads, but for the action of point 8.
- GitHub was asked about tags of this repository: a tag of a commit and a tag with a message each give their commit,
  and a branch or a commit named as a tag is refused (`scripts/ci_action_pins.py`).

What only a hosted run can show: the model step on a run that follows Dependabot's, where the action checks who acted;
the token of this repository that reads the tags of another public one; and the merge of an update of the actions. A
merge that changes workflows by the resolver's token is not new: it made those of #625, #628, #652 and #653.

**Rollback:** revert the commit. An update of the actions then waits for the owner.

#!/usr/bin/env python3
"""Merge the pull requests that a run which completed can let in, each on a Pipeline of its own.

The PR's required merge job validates eligibility. This workflow_run merges
synchronously after that check completes, without polling or rule bypass.
A commit can be the head of several pull requests, and GitHub keeps the runs of
all of them with it: which run is that of a pull request is proved in
rattle/tested_run (ADR-0064).
The job `resolve` of .github/workflows/pipeline-post-merge.yml runs it from the
files of the default branch, never from those of a pull request.
Sources:
https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_run
https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request
"""

from __future__ import annotations

from collections.abc import Callable
import json
import os
from pathlib import Path
import re
import sys
import tempfile
from typing import NamedTuple

from ci_decisions import decide
from ci_git import Git
from ci_github import BLAMES, SILENCE, GitHub, PostMergeError, Unanswered, full_sha, require
from ci_merge_policy import COUNTS, _documentation_only, _is_low_risk, _no_open_thread
from ci_merge_result import MergeResult, is_proved, ran_on
from ci_pipeline_run import PIPELINE, pipeline_of
from ci_review_gate import head_now, review_approves, reviewed
from ci_steps import PASS, Held, step


# The job that runs this file, as GitHub names it: that of pipeline-after-merge.yml which calls, and that of
# pipeline-post-merge.yml. No other one merges beside it.
# source: runs 50939088719 and 50288336701 of this repository. The first merged pull request 648 while it ran.
JOB = "pipeline / resolve"
# Who merges with the token of a job, as GitHub names it. source: `merged_by` of pull request 648, merged by that run.
MERGER = "github-actions[bot]"
# The statuses that GitHub gives a merge that cannot be made as the pull request is, and one of a head that is not the
# one that was sent.
# source: https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request
NOT_AS_IT_IS = (405, 409)
# What ends the judgement of a pull request without an answer of the tables.
FAILURES = (PostMergeError, OSError, ValueError, LookupError, TypeError, AttributeError)


class Attempt(NamedTuple):
    """This run, and how many times it was started: 1, then one more each time that it is started again.

    source: https://docs.github.com/en/actions/reference/workflows-and-actions/variables, `GITHUB_RUN_ATTEMPT`"""

    run: str
    number: int


class Woken(NamedTuple):
    """What the run that completed asks for: the pull requests of its commit, its own first."""

    head: str
    is_own: Callable[[dict], bool]
    by_review: bool


def _identity(pr, repository, head):
    """The facts of the pull request that a tested commit is to be the head of."""
    base = pr.get("base", {})
    return {
        "from_here": pr.get("head", {}).get("repo", {}).get("full_name") == repository,
        "to_here": base.get("repo", {}).get("full_name") == repository,
        "to_main": base.get("ref") == "main",
        "same_head": pr.get("head", {}).get("sha") == head,
    }


def _pr_identity(pr, repository, head):
    step("tested_run", "identity", **_identity(pr, repository, head))


def _woken_by(event, repository, api):
    """What the run that woke the resolver asks for. It judges nothing.

    The review and the Pipeline of a head finish in either order, so each wakes the resolver (ADR-1127). A review names
    its branch and its commit, and a Pipeline has the number of its pull request, by what GitHub says of it."""
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository), "invalid repository")
    require(event.get("repository", {}).get("full_name") == repository, "event repository differs")
    source = event.get("workflow_run")
    require(isinstance(source, dict), "missing workflow_run")
    # A run with a title has it as its name too, so the review is not known by the name of its workflow.
    bound = reviewed(source)
    step(
        "tested_run",
        "wake",
        of_a_pull_request=bound is not None
        or (source.get("event") == "pull_request" and source.get("path") == PIPELINE),
        completed=source.get("status") == "completed",
        succeeded=source.get("conclusion") == "success",
    )
    if bound is not None:
        head = full_sha(head_now(bound, repository, api))
        return Woken(head, lambda pr: pr["head"]["ref"] == bound[0], by_review=True)
    require(type(source.get("id")) is int and source["id"] > 0, "invalid source run ID")
    # Nothing says that an event holds the workflows that its run called.
    told = ran_on(api.request("GET", f"/repos/{repository}/actions/runs/{source['id']}"), repository)
    head = full_sha(source.get("head_sha"))
    return Woken(head, lambda pr: told is not None and pr["number"] == told[0], by_review=False)


def _merged_before(attempt, repository, api):
    """The pull requests that this run merged in an attempt before this one, by what main got while its job that merges
    ran. The run that woke it does not say which: its branch moves on, and a new pull request is opened from it.

    That job is alone in its group from the moment when a machine takes it, so what a job merged since then it merged
    itself. One that no machine took merged nothing, and GitHub gives it the time of its wait, in which another run can
    have merged. What a person merged meanwhile has that person's name. The commit of a merge has the time of the merge,
    or the second before it.
    source: https://docs.github.com/en/rest/commits/commits#list-commits, `since`; the 92 last merges of this
    repository and the 87 last ones of ai-architect-mcp-spec; the job 159279558118 (`runner_id` 0, `started_at` the time
    at which it was created), read on 24 December 2026"""
    if attempt.number == 1:
        return []
    jobs = api.records(f"/repos/{repository}/actions/runs/{attempt.run}/jobs?filter=all", "jobs")
    earlier = [job for job in jobs if job["name"] == JOB and job["runner_id"] and job["run_attempt"] < attempt.number]
    spans, found = sorted((job["started_at"], job["completed_at"]) for job in earlier), []

    def meanwhile(time):
        return any(start <= time <= end for start, end in spans)

    for commit in api.records(f"/repos/{repository}/commits?sha=main&since={spans[0][0]}") if spans else ():
        if meanwhile(commit["commit"]["committer"]["date"]):
            for listed in api.records(f"/repos/{repository}/commits/{commit['sha']}/pulls"):
                pr = api.request("GET", f"/repos/{repository}/pulls/{listed['number']}")
                by = (pr["merged_by"] or {}).get("login")
                if by == MERGER and pr["merge_commit_sha"] == commit["sha"] and meanwhile(pr["merged_at"]):
                    found.append(pr)
    return found


def _pull_requests(woken, attempt, repository, api):
    """The pull requests that a run which completed can let in: its own, then each other one that is open on the same
    commit. Of one that is started again, that which it merged before it stopped, and no other.

    GitHub keeps a check with the commit, whatever pull request it ran for, so one that was pending can have held them
    all. One that is merged is there for its own run alone, which may have to test the commit of the merge.
    source: https://docs.github.com/en/rest/commits/commits#list-pull-requests-associated-with-a-commit: those that are
    open and those that were merged, one whose branch is deleted too."""
    ours = [
        pr
        for pr in api.records(f"/repos/{repository}/commits/{woken.head}/pulls")
        if pr["head"]["sha"] == woken.head
        and (pr["head"].get("repo") or {}).get("full_name") == repository
        and pr["base"]["ref"] == "main"
    ]
    # A branch can have one that was merged and one that is open now. sorted() keeps the order of equals.
    own = [pr["number"] for pr in sorted(filter(woken.is_own, ours), key=lambda pr: pr["state"] != "open")][:1]
    made = {pr["number"]: pr for pr in _merged_before(attempt, repository, api)}
    turns = {"alone": [], "first": [], "later": [], "left_out": []}
    for number, pr in {**{pr["number"]: pr for pr in ours}, **made}.items():
        turn = decide(
            "after_merge",
            "turn",
            merged_here=number in made,
            is_own=number in own,
            is_open=pr["state"] == "open",
        )
        turns[turn].append(pr)
    looked_at = turns["alone"] or turns["first"] + turns["later"]
    require(all(type(pr["number"]) is int and pr["number"] > 0 for pr in looked_at), "invalid PR number")
    if not looked_at:
        # A new head has a Pipeline and a review of its own, and one that is opened again has a new Pipeline.
        raise Held(
            "merge held: no pull request of this repository into main has this head now. It is that of a fork, it goes "
            "into another branch, its branch moved on, or it was closed"
        )
    return looked_at


# source: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow, `status`
TO_COME = ("queued", "in_progress", "waiting", "pending", "requested")


def _push_covers_commit(push, sha):
    weight = decide(
        "after_merge",
        "push",
        by_push=push.get("event") == "push",
        this_commit=push.get("head_sha") == sha,
        of_pipeline=push.get("path") == ".github/workflows/pipeline.yml",
        on_main=push.get("head_branch") == "main",
        to_come=push.get("status") in TO_COME,
        completed=push.get("status") == "completed",
        said=push.get("conclusion") in ("success", "failure"),
    )
    return weight == COUNTS


def _has_push_pipeline(repository, sha, api):
    # Human merges normally have a push run already. Observe once; a
    # not-yet-visible push can cause duplicate tests, never skipped tests.
    pushes = api.records(
        f"/repos/{repository}/actions/workflows/pipeline.yml/runs?event=push&head_sha={sha}",
        "workflow_runs",
    )
    return any(_push_covers_commit(push, sha) for push in pushes)


def _readiness(pr):
    """Whether the state of the pull request, or a person's word on it, holds the merge."""
    labels = {label.get("name", "").lower() for label in pr.get("labels", [])}
    return {
        "is_open": pr.get("state") == "open",
        "ready": pr.get("draft") is False,
        "title_holds": "do not merge" in pr.get("title", "").lower(),
        "label_holds": not labels.isdisjoint(("hold", "do-not-merge")),
    }


def _open_for_merge(pr):
    step("merge_gate", "readiness", **_readiness(pr))


def _needs_no_review(pr, merge, api, repository):
    """Whether the files that the merge made last gives main are those of a low-risk update."""
    needs = decide("merge_gate", "needs", low_risk=lambda: _is_low_risk(pr, repository, api, merge.gives_main))
    return needs == "nothing"


def _let_in(pr, merge, api, repository):
    """Refuses the merge that something holds, and says what. The pull request as it was read last: one that someone
    merged meanwhile has nothing left to be asked, and its commit is there to be tested."""
    head = merge.run["head_sha"]
    _open_for_merge(pr)
    is_proved(merge, api)
    without_review = _needs_no_review(pr, merge, api, repository)
    if without_review:
        print("post-merge: low-risk dependency update, no review required")
    else:
        review_approves(pr, head, api, merge.git())
    _no_open_thread(pr["number"], repository, api)
    # GitHub binds a merge to the head alone. The base, the title and the labels are read again after these.
    pr = api.request("GET", f"/repos/{repository}/pulls/{pr['number']}")
    _pr_identity(pr, repository, head)
    if pr.get("merged") is True:
        return pr
    _open_for_merge(pr)
    # Main can have moved meanwhile, and the merge does not pin it either.
    is_proved(merge, api)
    # What a review read is a change of the head. What needs none is what this merge gives main.
    if without_review and not _needs_no_review(pr, merge, api, repository):
        review_approves(pr, head, api, merge.git())
    return pr


def _merge(pr, api, repository):
    """Asks GitHub for the merge. Whether someone else had made it by then, and its commit."""
    path = f"/repos/{repository}/pulls/{pr['number']}/merge"
    try:
        result = api.request("PUT", path, {"sha": pr["head"]["sha"], "merge_method": "squash"})
    except PostMergeError as exc:
        if getattr(exc, "status", None) in NOT_AS_IT_IS:
            return True, _merged_meanwhile(exc, pr, api, repository)
        raise
    require(result.get("merged") is True, "GitHub did not confirm a completed merge")
    return False, full_sha(result.get("sha"))


def _merged_meanwhile(refusal, pr, api, repository):
    """The commit of a merge that someone made since the pull request was read, which GitHub refuses to make again.

    Without one, some of what changed since is no failure: a new head waits for its own Pipeline, and one that is closed
    or a draft for the one of its return. One that is of another branch than main by now leaves the refusal as it is.
    When nothing says whether it was merged, or by which commit, the run stops, as after a request without an answer: an
    error without a status says so."""
    try:
        now = api.request("GET", f"/repos/{repository}/pulls/{pr['number']}")
    except FAILURES as fault:
        kind = Unanswered if isinstance(fault, Unanswered) else PostMergeError
        raise kind(f"{refusal}, and then: {fault}") from fault
    try:
        _pr_identity(now, repository, pr["head"]["sha"])
    except Held:
        raise
    except PostMergeError as other:
        raise type(refusal)(f"{refusal}, and then: {other}", refusal.status) from other
    if now.get("merged") is True:
        return full_sha(now.get("merge_commit_sha"))
    _open_for_merge(now)
    raise refusal


def _confirm_pr_merge(pr_path, original_pr, sha, api):
    # REST merge constrains only head SHA, not base ref. Re-read after PUT:
    # the PR must report this exact merge commit and the head that was tested.
    # https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request
    repository = original_pr["base"]["repo"]["full_name"]
    pr = api.request("GET", pr_path)
    # The merge is made: another head is no reason to wait for its run, as _pr_identity says of one that is open.
    identity = decide("tested_run", "identity", **_identity(pr, repository, original_pr["head"]["sha"]))
    require(identity == PASS, "PR after the merge is not the one that was tested")
    receipt = decide(
        "after_merge",
        "confirmation",
        merged=pr.get("merged") is True,
        this_commit=pr.get("merge_commit_sha") == sha,
    )
    require(receipt == "confirmed", "PR does not confirm the returned merge commit")


# What the run tests once the merge is confirmed, by what the table says: whether, and why.
AFTER = {
    "tests": ("true", "Test the confirmed protected merge commit"),
    "covered": ("false", "An exact-SHA main push Pipeline already exists"),
    # Another run merged this PR, woken by the Pipeline or by an earlier review, and tests the merge commit.
    "tested_at_merge": ("false", "Already merged when this run began"),
}


class Tried(NamedTuple):
    """What became of a pull request that was judged: the facts of the section `tried`, then what they are of."""

    was_merged: bool
    let_in: bool = False
    answered: bool = False
    merged: bool = False
    pr: dict | None = None
    sha: str = ""
    error: Exception | None = None


def _try(listed, repository, api):
    """Judges a pull request, and asks for its merge once everything lets it in."""
    was_merged = listed["merged_at"] is not None
    try:
        pr = _judge(listed["number"], listed["head"]["sha"], repository, api)
        was_merged = pr.get("merged") is True
        if was_merged:
            return Tried(was_merged, let_in=True, pr=pr, sha=full_sha(pr.get("merge_commit_sha")))
    except FAILURES as exc:
        return Tried(was_merged, error=exc)
    try:
        was_merged, sha = _merge(pr, api, repository)
        return Tried(was_merged, let_in=True, answered=True, merged=True, pr=pr, sha=sha)
    except FAILURES as exc:
        # An answer that blames the request says that no merge was made. Any other failure says nothing of it.
        refused = isinstance(exc, Held) or getattr(exc, "status", None) in BLAMES
        return Tried(was_merged, let_in=True, answered=refused, error=exc)


def resolve(event, repository: str, api: GitHub, attempt: Attempt):
    """Merges a pull request that the run which woke this one can let in, unless something holds each of them, and says
    who tests it. One merge: they have one commit, so main lacks nothing of the others after it.

    What is wrong with one says nothing of the others, so they are judged too. From the merge on nothing else is: one
    that may have been made has to be tested, so what fails there ends the run."""
    woken, refused = _woken_by(event, repository, api), []
    for listed in _pull_requests(woken, attempt, repository, api):
        one = _try(listed, repository, api)
        comes = decide(
            "after_merge",
            "tried",
            was_merged=one.was_merged,
            let_in=one.let_in,
            answered=one.answered,
            merged=one.merged,
        )
        if comes == "stop":
            raise one.error
        if comes == "go_on":
            refused.append((listed["number"], one.error))
            continue
        if refused:
            print(f"::notice title=Not merged::{_one_line(_together(refused))}")
        # What this run finds merged after it listed the pull requests is not known to be tested by who merged it.
        by_review = woken.by_review and listed["merged_at"] is not None
        return _next(one.pr, one.sha, Wake(one.was_merged, by_review, attempt.number > 1), repository, api)
    raise _together(refused)


def _together(refused):
    """What was said of each pull request, as one error: a wait if each of them waits, and an answer that is missing if
    one is."""
    if len(refused) == 1:
        return refused[0][1]
    errors = [exc for _, exc in refused]
    kind = PostMergeError
    if all(isinstance(exc, Held) for exc in errors):
        kind = Held
    elif any(isinstance(exc, Unanswered) for exc in errors):
        kind = Unanswered
    return kind("; ".join(f"#{number}: {exc}" for number, exc in refused))


def _judge(number, head, repository, api):
    """The pull request as it was read last, once everything lets it in. One that is merged already is asked nothing: a
    Pipeline that runs again would leave the commit of its merge without a test."""
    pr = api.request("GET", f"/repos/{repository}/pulls/{number}")
    _pr_identity(pr, repository, head)
    if pr.get("merged") is True:
        return pr
    run, all_systems = pipeline_of(pr, repository, api)
    with tempfile.TemporaryDirectory() as folder:
        merge = MergeResult(run, repository, lambda: Git(folder, repository, api.token))
        step(
            "tested_run",
            "coverage",
            all_systems=all_systems,
            documentation_only=lambda: _documentation_only(merge.was_tested(), repository, api),
        )
        return _let_in(pr, merge, api, repository)


class Wake(NamedTuple):
    """How this run found the merge that it confirms."""

    merged_before: bool
    # The end of a review woke it, and the pull request was merged when it listed them: by a run of this job before it,
    # which tests the commit, or by a person, whose push does.
    by_review: bool
    started_again: bool


def _next(pr, sha, wake, repository, api):
    """What the next jobs are told, once GitHub confirms the merge."""
    _confirm_pr_merge(f"/repos/{repository}/pulls/{pr['number']}", pr, sha, api)
    after = decide(
        "after_merge",
        "after",
        merged_before=wake.merged_before,
        push_covers=lambda: _has_push_pipeline(repository, sha, api),
        woken_by_review=wake.by_review,
        started_again=wake.started_again,
    )
    run_tests, reason = AFTER[after]
    return {"tested_sha": sha, "run_tests": run_tests, "pr_number": str(pr["number"]), "reason": reason}


def _one_line(message):
    """A message on one line of the log: a line that a path begins with `::` would be a command, on either stream.

    source: https://github.com/actions/toolkit/blob/main/packages/core/src/command.ts (escapeData)
    """
    return str(message).replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def main():
    """Exit code of `resolve` on the event of this run; what it returns is written for the next jobs."""
    try:
        require(
            os.environ.get("GITHUB_EVENT_NAME") == "workflow_run",
            "resolver requires workflow_run",
        )
        event = json.loads(
            Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8")
        )
        result = resolve(
            event,
            os.environ["GITHUB_REPOSITORY"],
            GitHub(os.environ.get("GH_TOKEN", "")),
            Attempt(os.environ["GITHUB_RUN_ID"], int(os.environ["GITHUB_RUN_ATTEMPT"])),
        )
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            for key, value in result.items():
                output.write(f"{key}={value}\n")
                print(f"{key}: {value}")
        return 0
    except Held as exc:
        # No output is written: no downstream job runs, the run is green.
        print(f"::notice title=Merge not made::{_one_line(exc)}")
        return 0
    except FAILURES as exc:
        print(f"post-merge: {_one_line(exc)}", file=sys.stderr)
        if isinstance(exc, Unanswered):
            print(SILENCE)
        return 1


if __name__ == "__main__":
    sys.exit(main())

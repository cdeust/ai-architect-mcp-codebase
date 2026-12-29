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
from functools import cache
import json
import os
from pathlib import Path
import re
import sys
import tempfile
from typing import NamedTuple

from ci_decisions import decide
from ci_earlier_attempts import (
    MERGER,
    Attempt,
    asks_for,
    merged_before,
    names_its_merge,
    nothing_says,
    was_refused,
)
from ci_git import Git
from ci_github import BLAMES, SILENCE, AfterItsEnd, GitHub, PostMergeError, Unanswered, full_sha, require, runs_of
from ci_merge_policy import _documentation_only, _identity, _is_low_risk, _no_open_thread, _open_for_merge
from ci_merge_result import MergeResult, is_proved, ran_on
from ci_pipeline_run import PIPELINE, _has_push_pipeline, pipeline_of
from ci_review_gate import head_now, review_approves, reviewed
from ci_steps import PASS, Held, step


# The statuses that GitHub gives a merge that cannot be made as the pull request is, and one of a head that is not the
# one that was sent.
# source: https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request
NOT_AS_IT_IS = (405, 409)
# What ends the judgement of a pull request without an answer of the tables.
FAILURES = (PostMergeError, OSError, ValueError, LookupError, TypeError, AttributeError)
# How often a run judges a pull request: twice, and once more for each of three moves of main. The job has ten minutes.
# source: the last 300 commits of main on 25 December 2026, of which at most three came within ten minutes.
JUDGEMENTS = 5


class Woken(NamedTuple):
    """What the run that completed asks for: the pull requests that have one of these heads, its own first. A review has
    two of them once its branch moved on: the one of now, and the one that it read."""

    heads: tuple[str, ...]
    is_own: Callable[[dict], bool]
    by_review: bool
    # GitHub, asked from then on: it can still give that run as it was before its end.
    api: AfterItsEnd


def _pr_identity(pr, repository, head):
    step("tested_run", "identity", **_identity(pr, repository, head))


def _woken_by(event, repository, api):
    """What the run that woke the resolver asks for. It judges nothing.

    The review and the Pipeline of a head finish in either order, so each wakes the resolver (ADR-1127). A review names
    its branch and its commit, and a Pipeline has the number of its pull request, by what GitHub says of it. One that
    failed lets nothing in, but for a Pipeline without that number: a merge can wait for its end (pipeline_of)."""
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository), "invalid repository")
    require(event.get("repository", {}).get("full_name") == repository, "event repository differs")
    source = event.get("workflow_run")
    require(isinstance(source, dict), "missing workflow_run")
    run, attempt, head = source.get("id"), source.get("run_attempt"), full_sha(source.get("head_sha"))
    require(type(run) is int and run > 0, "invalid source run ID")
    require(type(attempt) is int and attempt > 0, "invalid source run attempt")
    path = f"/repos/{repository}/actions/runs/{run}"
    # A run with a title has it as its name too, so the review is not known by the name of its workflow.
    bound = reviewed(source)
    api = AfterItsEnd(api, path, attempt, "" if bound else runs_of(repository, "pipeline.yml", head))
    # Nothing says that an event holds the workflows that its run called.
    told = cache(lambda: ran_on(api.request("GET", path), repository))
    step(
        "tested_run",
        "wake",
        of_a_pull_request=bound is not None
        or (source.get("event") == "pull_request" and source.get("path") == PIPELINE),
        completed=source.get("status") == "completed",
        succeeded=source.get("conclusion") == "success",
        names_one=lambda: bound is not None or told() is not None,
    )
    if bound is not None:
        heads = tuple(dict.fromkeys(map(full_sha, (head_now(bound, repository, api), bound[1]))))
        return Woken(heads, lambda pr: pr["head"]["ref"] == bound[0], by_review=True, api=api)
    own = told()
    return Woken((head,), lambda pr: own is not None and pr["number"] == own[0], by_review=False, api=api)


def _pull_requests(woken, attempt, repository):
    """The pull requests that a run which completed can let in: its own, then each other one that is open on the same
    commit. Of one that is started again, that which it merged before it stopped, and no other; none, and an error,
    when nothing says whether it merged one while another is still open.

    GitHub keeps a check with the commit, whatever pull request it ran for, so one that was pending can have held them
    all. One that is merged is there for its own run alone, which may have to test the commit of the merge.
    source: https://docs.github.com/en/rest/commits/commits#list-pull-requests-associated-with-a-commit: those that are
    open and those that were merged, one whose branch is deleted too."""
    ours = {
        pr["number"]: pr
        for head in woken.heads
        for pr in woken.api.records(f"/repos/{repository}/commits/{head}/pulls")
        if pr["head"]["sha"] == head
        and (pr["head"].get("repo") or {}).get("full_name") == repository
        and pr["base"]["ref"] == "main"
    }
    turns = _turns(woken, ours, merged_before(attempt, repository, woken.api))
    if turns["unsure"]:
        raise PostMergeError(_which_one(turns["unsure"], [pr for pr in ours.values() if pr["state"] == "open"]))
    looked_at = turns["alone"] or turns["first"] + turns["later"]
    require(all(type(pr["number"]) is int and pr["number"] > 0 for pr in looked_at), "invalid PR number")
    if not looked_at:
        # A new head has a Pipeline and a review of its own, and one that is opened again has a new Pipeline.
        raise Held(
            "merge held: no pull request of this repository into main has this head now. It is that of a fork, it goes "
            "into another branch, its branch moved on, or it was closed"
        )
    return looked_at


def _turns(woken, ours, before):
    """The pull requests of the run, by their number, and those that main got by its earlier attempts, by the turn that
    each has. When none was named, one that is known by its time is this run's own if the run came for it: for its head,
    or, of a review, for its branch, which can have moved on since. The review then has a second head, and while one is
    open at the other of the two, the run was as likely merging that one."""
    # A branch can have one that was merged and one that is open now. sorted() keeps the order of equals.
    own = [pr["number"] for pr in sorted(filter(woken.is_own, ours.values()), key=lambda pr: pr["state"] != "open")][:1]
    open_at = {pr["head"]["sha"] for pr in ours.values() if pr["state"] == "open"}
    came_for = {
        number for number, pr in before.meanwhile.items()
        if (woken.by_review and woken.is_own(pr))
        or (pr["head"]["sha"] in woken.heads and open_at <= {pr["head"]["sha"]})
    }  # fmt: skip
    merged_here = before.named.keys() or came_for
    turns = {"alone": [], "unsure": [], "first": [], "later": [], "left_out": []}
    for number, pr in {**ours, **before.meanwhile, **before.named}.items():
        turn = decide(
            "after_merge",
            "turn",
            merged_here=number in merged_here,
            merged_meanwhile=number in before.meanwhile,
            one_is_here=bool(merged_here),
            one_is_open=bool(open_at),
            is_own=number in own,
            is_open=pr["state"] == "open",
        )
        turns[turn].append(pr)
    return turns


def _which_one(merged, still_open):
    """What a person reads when nothing says which of these the run merged, and does then."""
    made, left = (", ".join(f"#{pr['number']}" for pr in some) for some in (merged, still_open))
    return (
        f"nothing says what an attempt of this run merged, for it was cut or wrote more than GitHub keeps: a job "
        f"merged {made} meanwhile, for this run or, late, for another one. Still open: {left}. Start the last Pipeline "
        f"of {left} again: its end judges it anew. The merge commit of {made} is tested by the run that asked for that "
        f"merge; where there is none, start the last Pipeline of {made} again too"
    )


def _needs_no_review(pr, merge, api, repository):
    """Whether the files that the merge made last gives main are those of a low-risk update."""
    needs = decide("merge_gate", "needs", low_risk=lambda: _is_low_risk(pr, repository, api, merge.gives_main))
    return needs == "nothing"


def _let_in(pr, merge, api, repository):
    """Refuses the merge that something holds, and says what."""
    _open_for_merge(pr)
    is_proved(merge, api)
    # What a review read is a change of the head. What needs none is what this merge gives main.
    if _needs_no_review(pr, merge, api, repository):
        print("post-merge: low-risk dependency update, no review required")
    else:
        review_approves(pr, merge.run["head_sha"], api, merge.git())
    _no_open_thread(pr["number"], repository, api)


def _merge(pr, api, repository):
    """Asks GitHub for the merge. Whether someone else had made it by then, and its commit."""
    path = f"/repos/{repository}/pulls/{pr['number']}/merge"
    # Out of Python's hands before GitHub is asked: this process can be killed while the merge is made, and then a later
    # attempt finds it by this line.
    print(asks_for(pr["number"]), flush=True)
    try:
        result = api.request("PUT", path, {"sha": pr["head"]["sha"], "merge_method": "squash"})
    except PostMergeError as exc:
        if getattr(exc, "status", None) in NOT_AS_IT_IS:
            return True, _merged_meanwhile(exc, pr, api, repository)
        raise
    require(result.get("merged") is True, "GitHub did not confirm a completed merge")
    print(names_its_merge(pr["number"]), flush=True)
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
    "tested_at_merge": ("false", "Another run merged it, and tests the merge commit"),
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
        if refused:
            print(was_refused(pr["number"]), flush=True)
        return Tried(was_merged, let_in=True, answered=refused, error=exc)


def resolve(event, repository: str, api: GitHub, attempt: Attempt):
    """Merges a pull request that the run which woke this one can let in, unless something holds each of them, and says
    who tests it. One merge: main lacks nothing of another one with the same commit after it.

    What is wrong with one says nothing of the others, so they are judged too. From the merge on nothing else is: one
    that may have been made has to be tested, so what fails there ends the run."""
    woken, refused = _woken_by(event, repository, api), []
    api = woken.api
    for listed in _pull_requests(woken, attempt, repository):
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
            print(nothing_says(listed["number"]))
            raise one.error
        if comes == "go_on":
            refused.append((listed["number"], one.error))
            continue
        if refused:
            print(f"::notice title=Not merged::{_one_line(_together(refused))}")
        # One that somebody merged while GitHub was asked for its merge is here as it was before, merged by nobody.
        by_a_job = listed["merged_at"] is not None and (one.pr.get("merged_by") or {}).get("login") == MERGER
        wake = Wake(one.was_merged, woken.by_review, by_a_job, attempt.number > 1)
        return _next(one.pr, one.sha, wake, repository, api)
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


def _as_it_is(number, head, repository, api):
    """The pull request as GitHub has it now, with the head that was tested."""
    pr = api.request("GET", f"/repos/{repository}/pulls/{number}")
    _pr_identity(pr, repository, head)
    return pr


class Judgement(NamedTuple):
    """What a judgement was made with, and GitHub holds no merge to: the last Pipeline, by its run and its attempt, the
    commit of main, and the pull request as it was then."""

    pipeline: tuple[int, int]
    main: str
    pr: dict


def _its_own(pr):
    """What a judgement takes from the pull request, can change, and no table asks of its last answer: its branch, by
    which its runs are found, and the commit of main that GitHub gives it for its base. That one is main as it was when
    the branch was pushed last: it does not say where main is. Who opened it stays the same."""
    return pr["head"]["ref"], pr["base"].get("sha")


def _judgement(pr, clone, repository, api):
    """Each fact is asked for anew, main too: git brings it for the merge of this judgement."""
    run, all_systems = pipeline_of(pr, repository, api)
    merge = MergeResult(run, repository, clone)
    step(
        "tested_run",
        "coverage",
        all_systems=all_systems,
        documentation_only=lambda: _documentation_only(merge.was_tested(), repository, api),
    )
    _let_in(pr, merge, api, repository)
    return Judgement((run["id"], run["run_attempt"]), merge.main, pr)


def _last_look(made, clone, repository, api):
    """The pull request, read last of all, if the last judgement still holds, and None if another one has to be made."""
    _, main, pr = made[-1]

    def pipeline():
        run, _ = pipeline_of(pr, repository, api)
        return run["id"], run["run_attempt"]

    @cache
    def last():
        _no_open_thread(pr["number"], repository, api)
        return clone().fetch(pr["head"]["sha"]), _as_it_is(pr["number"], pr["head"]["sha"], repository, api)

    comes = decide(
        "merge_gate",
        "last_look",
        one_more=len(made) < JUDGEMENTS,
        read_twice=lambda: len(made) > 1 and made[-2].pipeline == made[-1].pipeline == pipeline(),
        same_main=lambda: last()[0] == main,
        same_pull=lambda: _its_own(last()[1]) == _its_own(pr),
    )
    if comes == "stop":
        raise Unanswered(f"main, the Pipeline and the pull request stayed the same in none of {len(made)} judgements")
    return last()[1] if comes == "merge" else None


def _judge(number, head, repository, api):
    """The pull request as it was read last, once everything lets it in. One that is merged already is asked nothing: a
    Pipeline that runs again would leave the commit of its merge without a test.

    GitHub binds a merge to the head alone, and the rest can change while it is read. So all of it is read a second
    time, by requests of its own, and no model is asked for more. What was judged with another Pipeline, main or pull
    request than the last ones is judged again, whole (rattle/merge_gate, `last_look`). A run that never finds them as
    they were ends without an answer, and is started again later."""
    made, last = [], None
    with tempfile.TemporaryDirectory() as folder:
        clone = cache(lambda: Git(folder, repository, api.token))
        while last is None:
            pr = _as_it_is(number, head, repository, api)
            if pr.get("merged") is True:
                return pr
            made.append(_judgement(pr, clone, repository, api))
            last = _last_look(made, clone, repository, api)
    if last.get("merged") is not True:
        _open_for_merge(last)
    return last


class Wake(NamedTuple):
    """How this run found the merge that it confirms."""

    merged_before: bool
    # The end of a review woke it, which starts beside the one that a Pipeline woke.
    by_review: bool
    # A job had merged it when this run listed it: another run of this one, which tests the commit. The push of a
    # person's merge can have been cancelled, or its message can turn the run off: that one is not taken for tested.
    by_a_job: bool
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
        by_a_job=wake.by_a_job,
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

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
from ci_github import SILENCE, GitHub, PostMergeError, Unanswered, full_sha, require
from ci_merge_policy import COUNTS, _documentation_only, _is_low_risk, _no_open_thread
from ci_merge_result import MergeResult, is_proved, ran_on
from ci_review_gate import head_now, review_approves, reviewed
from ci_steps import PASS, Held, step


PIPELINE = ".github/workflows/pipeline.yml"


class Woken(NamedTuple):
    """What the run that completed asks for: the pull requests of its commit, its own first."""

    head: str
    is_own: Callable[[dict], bool]
    by_review: bool


def _whose(run, pr, repository):
    """Which pull request this run of the Pipeline tested, by the tables: "this" one, "another", or "unnamed" when
    GitHub does not say. What GitHub was asked for is read again: a filter that it dropped would let another run in."""
    told = ran_on(run, repository)
    answer = decide(
        "tested_run",
        "run",
        by_pull_request=run.get("event") == "pull_request",
        completed=run.get("status") == "completed",
        succeeded=run.get("conclusion") == "success",
        of_this_repository=(run.get("head_repository") or {}).get("full_name") == repository,
        of_pipeline=run.get("path") == PIPELINE and run.get("name") == "Pipeline",
        outside_main=run.get("head_branch") not in (None, "", "main"),
    )
    return decide(
        "tested_run",
        "whose",
        ran_well=answer == PASS,
        same_branch=run.get("head_branch") == pr["head"]["ref"],
        same_head=run.get("head_sha") == pr["head"]["sha"],
        names_one=told is not None,
        same_number=told is not None and told[0] == pr["number"],
    )


# source: the matrix of the environment and install jobs of pipeline.yml.
RUNNERS = ("ubuntu-latest", "macos-latest", "windows-latest")
# Whether the run tested the three systems, by what the table says of its two matrices.
SYSTEMS = {"all": True, "linux_alone": False}
INEXACT = {
    "environment_inexact": "source merge gate requires the exact environment matrix",
    "install_inexact": "source merge gate requires the exact install matrix",
    "unlike": "source merge gate requires the same environment and install matrices",
}


def _validate_jobs(jobs):
    # Owner rule 2026-10-29: the required jobs are the tests, the proof of the
    # decisions (ADR-0062), which its own workflow makes, and their
    # aggregate `merge`; the Claude verdict is read by
    # review_approves. Overall success alone accepts skipped jobs.
    # ADR-1133: environment and install ran on the three systems, or both on
    # Linux alone. False is returned for Linux alone: resolve() then requires a
    # documentation-only pull request.
    required = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"]
    facts = {}
    for category in ("environment", "install"):
        actual = sorted(job.get("name", "") for job in jobs if job.get("name", "").startswith(category + " ("))
        full = sorted(f"{category} ({runner})" for runner in RUNNERS)
        facts[f"{category}_full"] = actual == full
        facts[f"{category}_linux"] = actual == [f"{category} ({RUNNERS[0]})"]
        required.extend(actual)
    systems = decide("tested_run", "matrices", **facts)
    require(systems in SYSTEMS, INEXACT.get(systems))
    for name in required:
        matching = [job for job in jobs if job.get("name") == name]
        step(
            "tested_run",
            "job",
            about=name,
            once=len(matching) == 1,
            completed=lambda: matching[0].get("status") == "completed",
            succeeded=lambda: matching[0].get("conclusion") == "success",
        )
    return SYSTEMS[systems]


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


def _effective_jobs(rows, run):
    # GitHub list-jobs filter=all includes jobs retained from earlier attempts.
    # source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run
    indexed, identities = {}, set()
    for job in rows:
        attempt, identity, name = job.get("run_attempt"), job.get("id"), job.get("name")
        require(type(attempt) is int and 0 < attempt <= run["run_attempt"],
                "invalid job attempt")
        require(type(identity) is int and identity > 0 and identity not in identities,
                "invalid or duplicate job identity")
        require(job.get("run_id") == run["id"] and job.get("head_sha") == run["head_sha"],
                "job source identity differs")
        require(isinstance(name, str), "invalid job name")
        identities.add(identity)
        previous = indexed.get(name)
        require(previous is None or previous["run_attempt"] != attempt,
                "duplicate job name in one attempt")
        if previous is None or attempt > previous["run_attempt"]:
            indexed[name] = job
    return list(indexed.values())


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


def _pull_requests(woken, repository, api):
    """The numbers of the pull requests that a run which completed can let in: its own, then each other one that is open
    on the same commit.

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
    own = sorted(filter(woken.is_own, ours), key=lambda pr: pr["state"] != "open")[:1]
    numbers = [pr["number"] for pr in own + [pr for pr in ours if pr not in own and pr["state"] == "open"]]
    require(all(type(number) is int and number > 0 for number in numbers), "invalid PR number")
    if not numbers:
        # A new head has a Pipeline and a review of its own, and one that is opened again has a new Pipeline.
        raise Held(
            "merge held: no pull request of this repository into main has this head now. It is that of a fork, it goes "
            "into another branch, its branch moved on, or it was closed"
        )
    return numbers


def _pipeline_of(pr, repository, api):
    """The newest successful Pipeline of this pull request, and whether it tested the three systems.

    Without one the merge is held, and its own completion wakes the resolver. Another pull request can have the same
    commit: that of another branch, of a stranger, or of this branch into another base. Its Pipeline tested another
    merge."""
    path = f"/repos/{repository}/actions/workflows/pipeline.yml/runs"
    listed = api.records(f"{path}?head_sha={pr['head']['sha']}&event=pull_request&status=success", "workflow_runs")
    runs = [(run, _whose(run, pr, repository)) for run in listed]
    whose = [word for _, word in runs]
    step("tested_run", "pipeline", some_this="this" in whose, some_unnamed="unnamed" in whose)
    run = max((run for run, word in runs if word == "this"), key=lambda one: one["id"])
    require(type(run.get("run_attempt")) is int and run["run_attempt"] > 0, "invalid source run attempt")
    jobs = api.records(f"/repos/{repository}/actions/runs/{run['id']}/jobs?filter=all", "jobs")
    return run, _validate_jobs(_effective_jobs(jobs, run))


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


def _merge_open_pr(pr, merge, api, repository):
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
    _open_for_merge(pr)
    # Main can have moved meanwhile, and the merge does not pin it either.
    is_proved(merge, api)
    # What a review read is a change of the head. What needs none is what this merge gives main.
    if without_review and not _needs_no_review(pr, merge, api, repository):
        review_approves(pr, head, api, merge.git())
    result = api.request(
        "PUT",
        f"/repos/{repository}/pulls/{pr['number']}/merge",
        {"sha": head, "merge_method": "squash"},
    )
    require(result.get("merged") is True, "GitHub did not confirm a completed merge")
    return full_sha(result.get("sha"))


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
    "tested_at_merge": ("false", "Already merged when the review completed"),
}


def resolve(event, repository: str, api: GitHub, started_again: bool):
    """Merges a pull request that the run which woke this one can let in, unless something holds each of them, and says
    who tests it. One merge, for main is another one after it: whatever else has the commit is then judged anew."""
    woken, held = _woken_by(event, repository, api), []
    for number in _pull_requests(woken, repository, api):
        try:
            return _resolve_one(number, woken, repository, api, started_again)
        except Held as exc:
            held.append((number, exc))
    raise held[0][1] if len(held) == 1 else Held("; ".join(f"#{number}: {exc}" for number, exc in held))


def _resolve_one(number, woken, repository, api, started_again):
    path = f"/repos/{repository}/pulls/{number}"
    pr = api.request("GET", path)
    _pr_identity(pr, repository, woken.head)
    run, all_systems = _pipeline_of(pr, repository, api)
    already_merged = pr.get("merged") is True
    with tempfile.TemporaryDirectory() as folder:
        merge = MergeResult(run, repository, lambda: Git(folder, repository, api.token))
        step(
            "tested_run",
            "coverage",
            all_systems=all_systems,
            documentation_only=lambda: _documentation_only(merge.was_tested(), repository, api),
        )
        if already_merged:
            sha = full_sha(pr.get("merge_commit_sha"))
        else:
            sha = _merge_open_pr(pr, merge, api, repository)
    _confirm_pr_merge(path, pr, sha, api)
    after = decide(
        "after_merge",
        "after",
        merged_before=already_merged,
        push_covers=lambda: _has_push_pipeline(repository, sha, api),
        woken_by_review=woken.by_review,
        started_again=started_again,
    )
    run_tests, reason = AFTER[after]
    return {"tested_sha": sha, "run_tests": run_tests, "pr_number": str(number), "reason": reason}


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
            os.environ["GITHUB_RUN_ATTEMPT"] != "1",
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
    except (
        PostMergeError,
        OSError,
        ValueError,
        LookupError,
        TypeError,
        AttributeError,
    ) as exc:
        print(f"post-merge: {_one_line(exc)}", file=sys.stderr)
        if isinstance(exc, Unanswered):
            print(SILENCE)
        return 1


if __name__ == "__main__":
    sys.exit(main())

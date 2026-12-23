#!/usr/bin/env python3
"""Resolve a completed PR Pipeline to its protected merge commit.

The PR's required merge job validates eligibility. This workflow_run merges
synchronously after that check completes, without polling or rule bypass.
The job `resolve` of .github/workflows/pipeline-post-merge.yml runs it from the
files of the default branch, never from those of a pull request.
Sources:
https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_run
https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import sys

from ci_github import GitHub, PostMergeError, full_sha, require
from ci_merge_policy import (
    Reviewed,
    _documentation_only,
    _is_low_risk,
    _no_open_thread,
    _own_review_approves,
    _review_approves,
)


def _validate_run(run, repository):
    require(isinstance(run, dict), "missing workflow_run")
    require(run.get("event") == "pull_request", "source event is not pull_request")
    require(
        run.get("status") == "completed" and run.get("conclusion") == "success",
        "source Pipeline did not complete successfully",
    )
    require(
        run.get("head_repository", {}).get("full_name") == repository,
        "source head repository differs",
    )
    require(
        run.get("path") == ".github/workflows/pipeline.yml"
        and run.get("name") == "Pipeline",
        "source workflow differs",
    )
    require(
        run.get("head_branch") not in (None, "", "main"),
        "source must be a PR branch outside main",
    )
    require(type(run.get("id")) is int and run["id"] > 0, "invalid source run ID")
    require(
        type(run.get("run_attempt")) is int and run["run_attempt"] > 0,
        "invalid source run attempt",
    )
    full_sha(run.get("head_sha"))


# source: the matrix of the environment and install jobs of pipeline.yml.
RUNNERS = ("ubuntu-latest", "macos-latest", "windows-latest")


def _validate_jobs(jobs):
    # Owner rule 2026-10-29: the required jobs are the tests and their
    # aggregate `merge`; the Claude verdict is read by
    # _review_approves. Overall success alone accepts skipped jobs.
    # ADR-1133: environment and install ran on the three systems, or both on
    # Linux alone. True is returned for Linux alone: resolve() then requires a
    # documentation-only pull request.
    required = ["contract", "unit", "regression", "e2e", "merge"]
    shapes = set()
    for category in ("environment", "install"):
        full = {f"{category} ({runner})" for runner in RUNNERS}
        linux = {f"{category} ({RUNNERS[0]})"}
        actual = [
            job.get("name", "")
            for job in jobs
            if job.get("name", "").startswith(category + " (")
        ]
        require(
            len(actual) == len(set(actual)) and set(actual) in (full, linux),
            f"source merge gate requires the exact {category} matrix",
        )
        shapes.add(len(actual))
        required.extend(sorted(actual))
    require(
        len(shapes) == 1,
        "source merge gate requires the same environment and install matrices",
    )
    for name in required:
        matching = [job for job in jobs if job.get("name") == name]
        require(
            len(matching) == 1, f"source merge gate requires exactly one {name} job"
        )
        job = matching[0]
        allowed = job.get("conclusion") == "success"
        require(
            job.get("status") == "completed" and allowed,
            f"source merge gate requires completed {name}",
        )
    return shapes == {1}


def _pr_identity(pr, repository, head):
    require(
        pr.get("head", {}).get("repo", {}).get("full_name") == repository,
        "PR head repository differs",
    )
    require(
        pr.get("base", {}).get("repo", {}).get("full_name") == repository
        and pr.get("base", {}).get("ref") == "main",
        "PR base is not this main",
    )
    require(pr.get("head", {}).get("sha") == head, "PR head advanced after testing")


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


# source: .github/workflows/claude-review.yml, `name: PR Review`.
REVIEW_WORKFLOW_NAME = "PR Review"


def _pipeline_of_review(review, repository, api):
    """The successful Pipeline run of the head a completed review ran on.

    The review and the Pipeline finish in either order (ADR-1127). When the
    review ends last, its completion wakes the resolver, which then needs the
    Pipeline run of the same head: the newest one that succeeded. Without one
    the merge is held, and the Pipeline's own completion will wake the resolver.
    """
    require(
        review.get("path") == ".github/workflows/claude-review.yml"
        and review.get("event") == "pull_request"
        and review.get("status") == "completed"
        and review.get("conclusion") == "success",
        "source review did not complete successfully",
    )
    require(
        review.get("head_repository", {}).get("full_name") == repository,
        "source head repository differs",
    )
    head = full_sha(review.get("head_sha"))
    path = f"/repos/{repository}/actions/workflows/pipeline.yml/runs"
    runs = [
        run
        for run in api.records(
            f"{path}?head_sha={head}&event=pull_request&status=success",
            "workflow_runs",
        )
        if run.get("head_sha") == head and type(run.get("id")) is int
    ]
    require(runs, "merge held: Pipeline has not succeeded on this head")
    return max(runs, key=lambda run: run["id"])


def _source_run(event, repository, api):
    require(
        re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository),
        "invalid repository",
    )
    require(
        event.get("repository", {}).get("full_name") == repository,
        "event repository differs",
    )
    source = event.get("workflow_run")
    require(isinstance(source, dict), "missing workflow_run")
    prefix = f"/repos/{repository}"
    woken_by_review = source.get("name") == REVIEW_WORKFLOW_NAME
    if woken_by_review:
        source = _pipeline_of_review(source, repository, api)
    _validate_run(source, repository)
    run = api.request("GET", f"{prefix}/actions/runs/{source['id']}")
    _validate_run(run, repository)
    require(
        run["id"] == source["id"] and run["head_sha"] == source["head_sha"],
        "source run identity changed",
    )
    require(
        run.get("run_attempt") == source.get("run_attempt"),
        "source run has a newer attempt",
    )
    run["woken_by_review"] = woken_by_review
    jobs = _effective_jobs(
        api.records(f"{prefix}/actions/runs/{run['id']}/jobs?filter=all", "jobs"), run
    )
    run["reduced_matrix"] = _validate_jobs(jobs)
    return run


def _pull_request(run, repository, api):
    prefix = f"/repos/{repository}"
    # PR association can be empty; accept only one exact same-repository head.
    associations = run.get("pull_requests") or []
    if not associations:
        associations = [
            pr
            for pr in api.records(f"{prefix}/commits/{run['head_sha']}/pulls")
            if pr.get("head", {}).get("sha") == run["head_sha"]
            and pr.get("head", {}).get("repo", {}).get("full_name") == repository
            and pr.get("base", {}).get("ref") == "main"
            and pr.get("base", {}).get("repo", {}).get("full_name") == repository
        ]
    require(len(associations) == 1, "source run must identify exactly one PR")
    number = associations[0].get("number")
    require(type(number) is int and number > 0, "invalid PR number")
    pr = api.request("GET", f"{prefix}/pulls/{number}")
    _pr_identity(pr, repository, run["head_sha"])
    return number, pr


def _push_covers_commit(push, sha):
    if not (
        push.get("event") == "push"
        and push.get("head_sha") == sha
        and push.get("path") == ".github/workflows/pipeline.yml"
        and push.get("head_branch") == "main"
    ):
        return False
    return push.get("status") in (
        "queued",
        "in_progress",
        "waiting",
        "pending",
        "requested",
    ) or (
        push.get("status") == "completed"
        and push.get("conclusion") in ("success", "failure")
    )


def _has_push_pipeline(repository, sha, api):
    # Human merges normally have a push run already. Observe once; a
    # not-yet-visible push can cause duplicate tests, never skipped tests.
    pushes = api.records(
        f"/repos/{repository}/actions/workflows/pipeline.yml/runs?event=push&head_sha={sha}",
        "workflow_runs",
    )
    return any(_push_covers_commit(push, sha) for push in pushes)


def _open_for_merge(pr):
    """Neither the state of the pull request nor a person's word on it holds the merge."""
    require(
        pr.get("state") == "open" and pr.get("draft") is False,
        "PR is closed or draft",
    )
    require("do not merge" not in pr.get("title", "").lower(), "PR title holds merge")
    require(
        not any(
            label.get("name", "").lower() in ("hold", "do-not-merge")
            for label in pr.get("labels", [])
        ),
        "PR label holds merge",
    )


def _merge_open_pr(pr, merge_path, head, api, repository, reviewed=Reviewed()):
    _open_for_merge(pr)
    if _is_low_risk(pr, repository, api):
        print("post-merge: low-risk dependency update, no review required")
    elif reviewed.head:
        _own_review_approves(reviewed, head)
    else:
        _review_approves(pr["number"], head, repository, api)
    _no_open_thread(pr["number"], repository, api)
    result = api.request(
        "PUT",
        merge_path,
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
    _pr_identity(pr, repository, original_pr["head"]["sha"])
    require(
        pr.get("merged") is True and pr.get("merge_commit_sha") == sha,
        "PR does not confirm the returned merge commit",
    )


def resolve(event, repository: str, api: GitHub, reviewed=Reviewed()):
    run = _source_run(event, repository, api)
    number, pr = _pull_request(run, repository, api)
    if run.get("reduced_matrix"):
        require(
            _documentation_only(pr, repository, api),
            "source merge gate requires the three systems: "
            "the pull request is not documentation only",
        )
    pr_path = f"/repos/{repository}/pulls/{number}"
    already_merged = pr.get("merged") is True
    if already_merged:
        sha = full_sha(pr.get("merge_commit_sha"))
    else:
        sha = _merge_open_pr(pr, pr_path + "/merge", run["head_sha"], api, repository, reviewed)
    _confirm_pr_merge(pr_path, pr, sha, api)
    if already_merged and _has_push_pipeline(repository, sha, api):
        return {
            "tested_sha": sha,
            "run_tests": "false",
            "pr_number": str(number),
            "reason": "An exact-SHA main push Pipeline already exists",
        }
    if already_merged and run.get("woken_by_review"):
        # The Pipeline's completion merged this PR and tests the merge commit.
        return {
            "tested_sha": sha,
            "run_tests": "false",
            "pr_number": str(number),
            "reason": "Already merged when the review completed",
        }
    return {
        "tested_sha": sha,
        "run_tests": "true",
        "pr_number": str(number),
        "reason": "Test the confirmed protected merge commit",
    }


# A merge that waits is not a failure of main: the review or the Pipeline of
# this head is not there yet, or a newer head has its own run. The run that
# brings the missing part wakes the resolver again (ADR-1127), so these end
# green with a notice instead of a red run on the default branch (ADR-1128).
WAITING = ("merge held:", "PR head advanced after testing")


def _notice(title, message):
    """A workflow command on one line: a path in the message can hold a line break.

    source: https://github.com/actions/toolkit/blob/main/packages/core/src/command.ts (escapeData)
    """
    data = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    print(f"::notice title={title}::{data}")


def run(decide):
    """Exit code of `decide` on the event of this run; what it returns is written for the next jobs."""
    try:
        require(
            os.environ.get("GITHUB_EVENT_NAME") == "workflow_run",
            "resolver requires workflow_run",
        )
        event = json.loads(
            Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8")
        )
        result = decide(
            event,
            os.environ["GITHUB_REPOSITORY"],
            GitHub(os.environ.get("GH_TOKEN", "")),
        )
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            for key, value in result.items():
                output.write(f"{key}={value}\n")
                print(f"{key}: {value}")
        return 0
    except PostMergeError as exc:
        if str(exc).startswith(WAITING):
            # No output is written: no downstream job runs, the run is green.
            _notice("Merge not made", str(exc))
            return 0
        print(f"post-merge: {exc}", file=sys.stderr)
        return 1
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
    ) as exc:
        print(f"post-merge: {exc}", file=sys.stderr)
        return 1


def main():
    reviewed = Reviewed(os.environ.get("REVIEWED_HEAD", ""), os.environ.get("REVIEW_VERDICT", ""))
    return run(lambda event, repository, api: resolve(event, repository, api, reviewed))


if __name__ == "__main__":
    sys.exit(main())

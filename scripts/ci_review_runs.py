#!/usr/bin/env python3
"""What a run of a Claude review is, and which pull request it reviewed: the one reader (ADR-0065).

The reviews run on `workflow_run`, from the files of the default branch. Such a run carries the default branch and its
commit as `head_branch` and `head_sha`, whatever pull request it reviews, so nothing GitHub files it under names the
pull request. What binds it is its title: the workflow file of the default branch writes it (`run-name`) from the head
branch and the head commit of the request that started it, two values GitHub gives in the event. A run counts as a
review only when GitHub says four things of it that no pull request writes: the path of its workflow file, the event
`workflow_run`, the branch `main`, and that title.

The budget (ci_review_budget.py) imports this file by its path. The resolver embedded in pipeline-post-merge.yml reads
the same four things; scripts/tests/test_ci_review_dictates_merge.py holds the two together.

Taken from cdeust/architect-os scripts/ci_review_runs.py. What differs: the budget per pull request of ADR-1119, and no
delivery App, since no App opens a pull request here.

Sources: https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_run
https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow
https://docs.github.com/en/rest/commits/commits#list-pull-requests-associated-with-a-commit
"""

from __future__ import annotations

import json
import os
import re
import subprocess
from collections.abc import Callable
from typing import Any

Record = dict[str, Any]
Gh = Callable[[list[str]], str]

# The default branch, whose files a `workflow_run` run takes and to which a reviewed pull request goes.
MAIN = "main"
EVENT = "workflow_run"
# What each review writes, by the name of its workflow file: the first words of its title, the job and the step that
# run the model, how many reviews a pull request may have, and the label that allows one more. The tests pin the names
# against the workflows.
REVIEWS: dict[str, Record] = {
    "claude-review.yml": {
        "title": "PR Review",
        "job": "Claude review",
        "step": "PR Review",
        # source: owner decision 2026-11-04 after Cortex PR 856: 20 automatic Claude reviews, 22 comments saying
        # "nothing blocks merge", Codex converged in 3 (ADR-1119).
        "cap": 3,
        "label": "claude-rereview",
    },
    "claude-security-review.yml": {
        "title": "Claude security review",
        "job": "Claude security review",
        "step": "Security review",
        # source: one review per pull request, as the upstream action does (anthropics/claude-code-security-review).
        "cap": 1,
        "label": None,
    },
}
# Who the repository trusts to start a model call by opening a pull request: the relation GitHub computes between the
# author and the repository, which no text of the pull request writes. Any other value starts no review.
# source: https://docs.github.com/en/graphql/reference/enums#commentauthorassociation
TRUSTED = frozenset({"OWNER", "MEMBER", "COLLABORATOR"})
SHA = re.compile(r"[0-9a-f]{40}")
# A branch name holds no space (git check-ref-format), so the two values of a title are read back without doubt.
BOUND = re.compile(r"(?P<branch>\S+) (?P<head>[0-9a-f]{40})")
# source: GitHub REST per_page maximum.
PER_PAGE = 100
# "This endpoint will return up to 1,000 results for each search" with the parameters used here.
# source: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow
SEARCH_MAX = 1000
# source: operational bound on one `gh api` call, far above its usual second.
GH_TIMEOUT_SECONDS = 60


class RunsError(ValueError):
    """An answer of GitHub does not have the documented shape."""


def gh_api(args: list[str]) -> str:
    done = subprocess.run(
        ["gh", "api", *args],
        capture_output=True,
        text=True,
        check=True,
        timeout=GH_TIMEOUT_SECONDS,
    )
    return done.stdout


def rows(text: str) -> list[Record]:
    found = [json.loads(line) for line in text.splitlines() if line.strip()]
    if any(not isinstance(row, dict) for row in found):
        raise RunsError("protocol")
    return found


def bound_to(file: str, title: Any) -> tuple[str, str] | None:
    """The head branch and the head commit a title of this review names, or None for any other title."""
    prefix = REVIEWS[file]["title"] + " "
    if not isinstance(title, str) or not title.startswith(prefix):
        return None
    match = BOUND.fullmatch(title[len(prefix) :])
    return (match["branch"], match["head"]) if match else None


def is_review(file: str, run: Record) -> bool:
    """The four facts that make a run a review of this file: its event, its branch, its path, its title."""
    return (
        run.get("event") == EVENT
        and run.get("head_branch") == MAIN
        and run.get("path") == f".github/workflows/{file}"
        and bound_to(file, run.get("display_title")) is not None
    )


def listed(gh: Gh, repo: str, file: str, since: str, until: str) -> list[Record]:
    """The runs of a review file created between two dates that GitHub gives for one search, the newest first."""
    shown = "{id, status, conclusion, run_attempt, created_at, event, path, head_branch, display_title}"
    asked = [f"event={EVENT}", f"branch={MAIN}", f"created={since}..{until}", f"per_page={PER_PAGE}"]
    text = gh(
        [
            f"repos/{repo}/actions/workflows/{file}/runs",
            "--method",
            "GET",
            "--paginate",
            "--jq",
            f".workflow_runs[] | {shown}",
            *(word for field in asked for word in ("-f", field)),
        ]
    )
    found = rows(text)
    if any(type(run.get("id")) is not int or not isinstance(run.get("created_at"), str) for run in found):
        raise RunsError("protocol")
    return found


def review_runs(gh: Gh, repo: str, file: str, since: str) -> list[Record]:
    """The runs of this review that the default branch's file ran, created since `since`, each with what it reviewed.

    `since` is the creation of the pull request asked about: no review of it is older. GitHub gives a thousand runs
    for one search, the newest first, so a full answer is followed by a search that ends where it stopped. What is
    asked of GitHub is read again here: a filter the API dropped would let a pull request's own run in.
    """
    seen: dict[int, Record] = {}
    until = "*"
    while True:
        answer = listed(gh, repo, file, since, until)
        known = len(seen)
        seen.update((run["id"], run) for run in answer)
        if len(answer) < SEARCH_MAX or len(seen) == known:
            break
        until = min(run["created_at"] for run in answer)
    found = []
    for run in seen.values():
        if is_review(file, run):
            branch, head = bound_to(file, run["display_title"])
            found.append({**run, "branch": branch, "head": head})
    return found


def reviewable(pull: Record, repo: str, head: str) -> bool:
    """Whether this pull request may start a review: open, into the default branch, its head in this repository (never
    a fork), by an author the repository trusts."""
    return (
        pull.get("state") == "open"
        and pull.get("head") == head
        and pull.get("repo") == repo
        and pull.get("base") == MAIN
        and pull.get("base_repo") == repo
        and pull.get("association") in TRUSTED
    )


def pull_of(gh: Gh, repo: str, head: str) -> Record | None:
    """The one reviewable pull request whose head is this commit, or None; None too for a draft or for Dependabot's.

    A pull request of another author on the same head is not counted, so it can neither get a review nor take one from
    a trusted pull request. None too when two reviewable pull requests share the head: the review would not know which
    one it speaks of.
    """
    if not isinstance(head, str) or not SHA.fullmatch(head):
        raise RunsError("protocol")
    jq = (
        ".[] | {number, state, draft, created_at, head: .head.sha, branch: .head.ref, "
        "repo: .head.repo.full_name, base: .base.ref, base_repo: .base.repo.full_name, "
        "author: .user.login, association: .author_association, labels: [.labels[].name]}"
    )
    text = gh([f"repos/{repo}/commits/{head}/pulls?per_page={PER_PAGE}", "--paginate", "--jq", jq])
    pulls = [pull for pull in rows(text) if reviewable(pull, repo, head)]
    if len(pulls) != 1:
        return None
    pull = pulls[0]
    if pull.get("draft") is not False or pull.get("author") == "dependabot[bot]":
        return None
    named = isinstance(pull.get("created_at"), str) and isinstance(pull.get("branch"), str)
    if type(pull.get("number")) is not int or not named or not isinstance(pull.get("labels"), list):
        raise RunsError("protocol")
    return pull


def of_job(file: str) -> str:
    """The condition, for jq, on a job that runs the model of this review: one for each part of the pull request, whose
    name says which part of how many ("Claude review (2 of 5)")."""
    return f'.name | startswith("{REVIEWS[file]["job"]} (")'


def reviews_made(gh: Gh, repo: str, file: str, run: Record) -> list[int]:
    """The attempts of this run that made a review: the model step of each part of the pull request had ended in
    success, and one of them, at least, ran in that attempt.

    `filter=all` gives the jobs of every attempt: a model call paid in a first attempt is paid, whatever a later
    attempt of the same run did. A model step that failed (a rate limit, an error of the action) paid for no review,
    and a part without its review leaves the pull request without one. An attempt lists the jobs it did not run again
    too, with the times of the attempt that did: one whose sessions are all older gives no other answer.
    source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run; run 51194495549 of
    cdeust/architect-os, whose three attempts list twenty jobs each.
    """
    success = f'any(.steps[]?; .name == "{REVIEWS[file]["step"]}" and .conclusion == "success")'
    jq = f".jobs[] | select({of_job(file)}) | {{name, run_attempt, started_at, ran: {success}}}"
    text = gh([f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=all&per_page={PER_PAGE}", "--paginate", "--jq", jq])
    jobs = rows(text)
    if any(type(job.get("run_attempt")) is not int or type(job.get("ran")) is not bool for job in jobs):
        raise RunsError("protocol")
    if any(job["ran"] and not isinstance(job.get("started_at"), str) for job in jobs):
        raise RunsError("protocol")
    made, last = [], ""
    for attempt in sorted({job["run_attempt"] for job in jobs}):
        listed = [job for job in jobs if job["run_attempt"] == attempt]
        if all(job["ran"] for job in listed) and max(job["started_at"] for job in listed) > last:
            last = max(job["started_at"] for job in listed)
            made.append(attempt)
    return made


def output_file(env) -> str:
    """$GITHUB_OUTPUT, accepted only inside the runner's temporary directory.

    The runner creates the file under $RUNNER_TEMP/_runner_file_commands; a path
    anywhere else is not the runner's and is refused (CodeQL py/path-injection).
    source: https://docs.github.com/en/actions/reference/workflows-and-actions/variables
    """
    base = os.path.realpath(env["RUNNER_TEMP"])
    path = os.path.realpath(env["GITHUB_OUTPUT"])
    if not path.startswith(base + os.sep):
        raise SystemExit("GITHUB_OUTPUT is outside RUNNER_TEMP")
    return path

"""Issue #635. Admission and evidence for the shared CI renderer's Actions review.

This is a candidate for the renderer, not an installed workflow. See
docs/verification/dependabot-actions-635.md for the required caller protocol.
Only GitHub REST metadata enters here. No checkout, secret, comment or merge.

Sources: pipeline-post-merge.yml (_source_run, _pr_identity, _declared_updates),
architect-os scripts/ci_review_runs.py (default-branch run names and verdict jobs),
https://docs.github.com/en/rest/actions/workflow-jobs
https://docs.github.com/en/rest/commits/commits#get-a-commit
"""

from __future__ import annotations

import re
from typing import NamedTuple


class Refused(ValueError):
    """Missing or inconsistent evidence. Never retry as an ordinary review."""


def require(condition, reason):
    if not condition:
        raise Refused(reason)


def positive(value):
    return type(value) is int and value > 0


def bot(account):
    return account.get("login") == "dependabot[bot]" and account.get("type") == "Bot"


class Request(NamedTuple):
    repository: str
    number: int
    head: str
    pipeline: int
    attempt: int

    @property
    def title(self):
        return f"Actions review #{self.number} {self.head} {self.pipeline}.{self.attempt}"


def _check_commit(detail, pr, head):
    require(detail["sha"] == head and len(detail["parents"]) == 1, "wrong commit")
    require(bot(detail["author"]) and detail["committer"]["login"] == "web-flow",
            "expected Dependabot via GitHub")
    require(detail["commit"]["verification"]["verified"] is True, "unsigned commit")
    # Read files from the exact object, never from a mutable branch. A partial
    # first page, rename or second path outside workflows must hold the review.
    files = detail["files"]
    require(positive(pr["changed_files"]) and len(files) == pr["changed_files"],
            "incomplete change list")
    names = set()
    for row in files:
        name = row["filename"]
        require(row["status"] == "modified" and "previous_filename" not in row
                and re.fullmatch(r"\.github/workflows/[A-Za-z0-9._-]+\.ya?ml", name),
                "only existing workflow files are eligible")
        names.add(name)
    require(len(names) == len(files), "duplicate path")


def admit(repository, source, api):
    """After _source_run has checked Pipeline jobs, bind the latest open PR."""
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository), "repository")
    require(source["name"] == "Pipeline" and source["path"] == ".github/workflows/pipeline.yml"
            and source["event"] == "pull_request" and source["status"] == "completed"
            and source["conclusion"] == "success" and source["reduced_matrix"] is False,
            "full Pipeline required")
    require(source["repository"]["full_name"] == source["head_repository"]["full_name"]
            == repository, "foreign Pipeline")
    require(positive(source["id"]) and positive(source["run_attempt"]), "Pipeline identity")
    head = source["head_sha"]
    require(re.fullmatch("[0-9a-f]{40}", head), "head SHA")
    links = source["pull_requests"]
    require(len(links) == 1 and positive(links[0]["number"]) and links[0]["head"]["sha"] == head,
            "ambiguous Pipeline association")
    number = links[0]["number"]
    prefix = f"/repos/{repository}"
    detail = api.request("GET", f"{prefix}/commits/{head}")
    pr = api.request("GET", f"{prefix}/pulls/{number}")
    require(positive(pr["number"]) and pr["number"] == number and pr["state"] == "open"
            and pr["draft"] is False and bot(pr["user"]), "ineligible PR")
    require(pr["head"]["repo"]["full_name"] == pr["base"]["repo"]["full_name"] == repository
            and pr["base"]["ref"] == "main" and pr["head"]["sha"] == head
            and pr["head"]["ref"] == source["head_branch"] != "main", "PR changed")
    require(positive(pr["commits"]) and pr["commits"] == 1, "not a single update")
    require(not any(label["name"] in ("hold", "do-not-merge") for label in pr["labels"])
            and "do not merge" not in pr["title"].lower(), "held")
    _check_commit(detail, pr, head)
    return Request(repository, number, head, source["id"], source["run_attempt"])


def _successful_job(jobs, name):
    found = [job for job in jobs if job["name"] == name]
    require(len(found) == 1 and found[0]["status"] == "completed"
            and found[0]["conclusion"] == "success", f"missing successful {name}")
    return found[0]


def receipt(request, review_id, api):
    """Read the exact trusted attempt. Returns evidence, never a merge decision."""
    require(positive(review_id), "review id")
    prefix = f"/repos/{request.repository}/actions/runs/{review_id}"
    run = api.request("GET", prefix)
    require(positive(run["id"]) and run["id"] == review_id and positive(run["run_attempt"])
            and run["run_attempt"] == 1, "stale or replayed review")
    require(run["event"] == "workflow_run" and run["head_branch"] == "main"
            and run["path"] == ".github/workflows/claude-actions-review.yml"
            and run["repository"]["full_name"] == run["head_repository"]["full_name"]
            == request.repository, "untrusted workflow")
    require(run["display_title"] == request.title and re.fullmatch("[0-9a-f]{40}", run["head_sha"])
            and run["status"] == "completed" and run["conclusion"] == "success", "wrong review")
    jobs = list(api.records(f"{prefix}/attempts/1/jobs", "jobs"))
    for job in jobs:
        require(positive(job["run_id"]) and job["run_id"] == review_id
                and positive(job["run_attempt"]) and job["run_attempt"] == 1
                and job["head_sha"] == run["head_sha"], "wrong job origin")
    _successful_job(jobs, "Claude review budget")
    model = _successful_job(jobs, "Claude review")
    _successful_job(model["steps"], "PR Review")
    publisher = _successful_job(jobs, "Claude review verdict")
    outcomes = [step["name"] for step in publisher["steps"]
                if step["status"] == "completed" and step["conclusion"] == "success"
                and step["name"] in ("Verdict approve", "Verdict block")]
    require(len(outcomes) == 1, "ambiguous verdict")
    return {"id": review_id, "head_sha": request.head, "created_at": run["created_at"],
            "verdict": outcomes[0].split()[1]}

"""Issue #635. Admission and evidence for the shared CI renderer's Actions review.

This is a candidate for the renderer, not an installed workflow. See
docs/verification/dependabot-actions-635.md for the required caller protocol.
Only GitHub REST metadata enters here. No checkout, secret, comment or merge.

Sources: ci_resolver.py (_source_run, _pr_identity), ci_merge_policy.py (_declared_updates),
architect-os scripts/ci_review_runs.py (default-branch run names and verdict jobs),
https://docs.github.com/en/rest/actions/workflow-jobs
https://docs.github.com/en/rest/commits/commits#get-a-commit
"""

from __future__ import annotations

import re
from typing import NamedTuple

from scripts import ci_review_budget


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
            and source["conclusion"] == "success" and source["all_systems"] is True,
            "full Pipeline required")
    require(source["repository"]["full_name"] == source["head_repository"]["full_name"]
            == repository, "foreign Pipeline")
    require(positive(source["id"]) and positive(source["run_attempt"]), "Pipeline identity")
    head = source["head_sha"]
    require(re.fullmatch("[0-9a-f]{40}", head), "head SHA")
    links = source["pull_requests"]
    require(len(links) == 1 and positive(links[0]["number"]) and links[0]["head"]["sha"] == head,
            "ambiguous Pipeline association")
    request = Request(repository, links[0]["number"], head, source["id"], source["run_attempt"])
    _labels(request, source, api)
    return request


def _labels(request, source, api):
    prefix = f"/repos/{request.repository}"
    detail = api.request("GET", f"{prefix}/commits/{request.head}")
    pr = api.request("GET", f"{prefix}/pulls/{request.number}")
    require(positive(pr["number"]) and pr["number"] == request.number and pr["state"] == "open"
            and pr["draft"] is False and bot(pr["user"]), "ineligible PR")
    require(pr["head"]["repo"]["full_name"] == pr["base"]["repo"]["full_name"] == request.repository
            and pr["base"]["ref"] == "main" and pr["head"]["sha"] == request.head
            and pr["head"]["ref"] == source["head_branch"] != "main", "PR changed")
    require(positive(pr["commits"]) and pr["commits"] == 1, "not a single update")
    require(not any(label["name"].lower() in ("hold", "do-not-merge") for label in pr["labels"])
            and "do not merge" not in pr["title"].lower(), "held")
    _check_commit(detail, pr, request.head)
    return [label["name"] for label in pr["labels"]]


def _completed_job(jobs, name):
    found = [job for job in jobs if job["name"] == name]
    require(len(found) == 1 and found[0]["status"] == "completed", f"missing completed {name}")
    return found[0]


def _successful_job(jobs, name):
    job = _completed_job(jobs, name)
    require(job["conclusion"] == "success", f"missing successful {name}")
    return job


def _check_review(request, review_id, run):
    require(positive(review_id), "review id")
    require(positive(run["id"]) and run["id"] == review_id and positive(run["run_attempt"])
            and run["run_attempt"] == 1, "stale or replayed review")
    require(run["event"] == "workflow_run" and run["head_branch"] == "main"
            and run["path"] == ".github/workflows/claude-actions-review.yml"
            and run["repository"]["full_name"] == run["head_repository"]["full_name"]
            == request.repository, "untrusted workflow")
    require(run["display_title"] == request.title and re.fullmatch("[0-9a-f]{40}", run["head_sha"]),
            "wrong review")


def receipt(request, review_id, api):
    """Read the exact trusted attempt. Returns evidence, never a merge decision."""
    require(positive(review_id), "review id")
    prefix = f"/repos/{request.repository}/actions/runs/{review_id}"
    run = api.request("GET", prefix)
    _check_review(request, review_id, run)
    require(run["status"] == "completed" and run["conclusion"] == "success", "wrong review")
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


def _request_from_title(repository, run):
    """Parse only the canonical run-name assembled from the Pipeline event."""
    match = re.fullmatch(r"Actions review #([1-9][0-9]*) ([0-9a-f]{40}) ([1-9][0-9]*)\.([1-9][0-9]*)",
                         run["display_title"])
    require(match, "missing Actions review identity")
    number, head, pipeline, attempt = match.groups()
    return Request(repository, int(number), head, int(pipeline), int(attempt))


def _history(repository, workflow, api):
    # GitHub limits filtered searches to 1,000 results. Do not silently drop older
    # rounds. Reject a partial or changing inventory across pages.
    # https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow
    path = f"/repos/{repository}/actions/workflows/{workflow}.yml/runs"
    seen = set()
    total = None
    page = 1
    while True:
        size = ci_review_budget.PER_PAGE
        data = api.request("GET", f"{path}?per_page={size}&page={page}")
        if total is None:
            total = data["total_count"]
        rows = data["workflow_runs"]
        require(type(data["total_count"]) is int and data["total_count"] == total
                and isinstance(rows, list) and len(rows) == min(size, total - len(seen)),
                "incomplete review history")
        for row in rows:
            require(positive(row["id"]) and row["id"] not in seen, "duplicate review run")
            seen.add(row["id"])
            yield row
        if len(seen) == total:
            return
        page += 1


def _ordinary_record(request, branch, row, api):
    # The ordinary route skips Dependabot by construction. A skipped run
    # cannot contain a successful review, even if GitHub omits its PR link.
    if row["status"] == "completed" and row["conclusion"] == "skipped":
        return None
    links = row["pull_requests"]
    # Validate identity before filtering. A malformed number cannot establish
    # that the review belongs to another PR.
    require(isinstance(links, list)
            and all(isinstance(link, dict) and positive(link.get("number")) for link in links),
            "invalid ordinary PR association")
    if not links:
        require(row["head_branch"] != branch and row["head_sha"] != request.head,
                "missing ordinary PR association")
    if not any(link["number"] == request.number for link in links):
        return None
    require(len(links) == 1 and links[0]["head"]["sha"] == row["head_sha"]
            and ci_review_budget.SHA.fullmatch(row["head_sha"])
            and row["event"] == "pull_request" and row["path"] == ".github/workflows/claude-review.yml"
            and row["repository"]["full_name"] == row["head_repository"]["full_name"]
            == request.repository, "ambiguous ordinary review")
    require(row["status"] == "completed", "ordinary review pending")
    if row["conclusion"] != "success":
        require(row["head_sha"] != request.head, "ordinary review failed on this head")
        return None
    require(positive(row["run_attempt"]) and row["run_attempt"] == 1, "replayed ordinary review")
    path = f"/repos/{request.repository}/actions/runs/{row['id']}/attempts/1/jobs"
    jobs = list(api.records(path, "jobs"))
    require(all(positive(job["run_id"]) and job["run_id"] == row["id"]
                and job["head_sha"] == row["head_sha"] and positive(job["run_attempt"])
                and job["run_attempt"] == 1 for job in jobs), "mixed ordinary review jobs")
    model = _completed_job(jobs, "Claude review")
    budget = _completed_job(jobs, ci_review_budget.BUDGET_JOB)
    # claude-review.yml skips both jobs for Dependabot. A successful budget
    # can also skip the model at the cap. Neither case ran the action.
    if model["conclusion"] == "skipped":
        require(budget["conclusion"] in ("skipped", "success"), "invalid skipped review budget")
        return None
    require(budget["conclusion"] == model["conclusion"] == "success", "unsuccessful ordinary review")
    _successful_job(model["steps"], ci_review_budget.ACTION_STEP)
    return row


def _previous(request, current, branch, api):
    records = {}
    found = False
    for row in _history(request.repository, "claude-actions-review", api):
        if row["id"] == current["id"]:
            _check_review(request, current["id"], row)
            require(all(row[key] == current[key] for key in
                        ("head_sha", "created_at", "status", "conclusion")),
                    "current review changed during inventory")
            found = True
            continue
        # A main push can wake and immediately skip the new route. A skipped
        # review *of this head* is competing evidence and must hold instead.
        if (row["status"] == "completed" and row["conclusion"] == "skipped"
                and not row["display_title"].startswith(f"Actions review #{request.number} ")):
            continue
        previous = _request_from_title(request.repository, row)
        if previous.number != request.number:
            continue
        require(row["status"] == "completed", "Actions review pending")
        require(previous.head != request.head, "another Actions review on this head")
        if row["conclusion"] == "success":
            records[row["id"]] = receipt(previous, row["id"], api)
    require(found, "current review missing from inventory")
    for row in _history(request.repository, "claude-review", api):
        record = _ordinary_record(request, branch, row, api)
        if record:
            require(record["head_sha"] != request.head, "head already reviewed")
            require(record["id"] not in records and record["id"] != current["id"],
                    "conflicting review routes")
            records[record["id"]] = record
    return sorted(records.values(), key=lambda item: (item["created_at"], item["id"]))


def _budget(request, current, source, api):
    previous = _previous(request, current, source["head_branch"], api)
    # Re-bind the open PR and owner labels after reading both histories.
    return ci_review_budget.decide(previous, _labels(request, source, api))


def review_budget(event, repository, api, source_run, review_id):
    """Before dispatch, run the shared cap against the trusted Pipeline and both histories."""
    require(event["workflow_run"]["name"] == "Pipeline", "expected a Pipeline completion")
    source = source_run(event, repository, api)
    request = admit(repository, source, api)
    require(positive(review_id), "review id")
    current = api.request("GET", f"/repos/{repository}/actions/runs/{review_id}")
    _check_review(request, review_id, current)
    require(current["status"] == "in_progress" and current["conclusion"] is None,
            "inactive Actions review")
    return _budget(request, current, source, api)


def resolve_review(event, repository, api, source_run):
    """Read-only handoff. The host still owns its protected merge and confirmation."""
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository), "repository")
    require(event["repository"]["full_name"] == repository, "foreign review event")
    current = event["workflow_run"]
    request = _request_from_title(repository, current)
    _check_review(request, current["id"], current)
    require(current["status"] == "completed" and current["conclusion"] == "success",
            "unsuccessful review event")
    # A workflow_run review's head is main. Re-enter the actual Pipeline
    # verifier at the trigger's id and attempt, never at the review's head.
    pipeline = api.request("GET", f"/repos/{repository}/actions/runs/{request.pipeline}")
    source = source_run({"repository": event["repository"], "workflow_run": pipeline},
                        repository, api)
    require(admit(repository, source, api) == request, "review refers to a different Pipeline")
    require(_budget(request, current, source, api)["skip"] == "false", "over budget")
    require(receipt(request, current["id"], api)["verdict"] == "approve", "review blocked")
    return request

"""What the Claude reviews of a pull request say of its merge (ADR-0065).

The reviews run on `workflow_run`, from the files of the default branch, so no pull request changes the review it gets.
What a run is, and which pull request it speaks of, is read in one place (ci_review_runs.py). No comment is read here: a
verdict is the step that GitHub marks in success, which only the workflow file of the default branch names.

What the reviews say is found here, and what it amounts to is in the proved table `review_hold` (rattle/review_hold).
"""

from __future__ import annotations

import re
from urllib.parse import quote

from ci_decisions import decide
from ci_github import require
from ci_review_runs import answers as left_for_request, bound_to, filed, is_review
from ci_steps import step

REVIEW = "claude-review.yml"


def reviewed(run):
    """The head branch and commit a run of the review speaks of, or None when the
    run is no review of the default branch's file."""
    return bound_to(REVIEW, run["display_title"]) if is_review(REVIEW, run) else None


def head_now(bound, repository, api):
    """The head of the open pull request a completed review speaks of; the head it read when none
    is open. They differ when a run of an older head is started again. The merge of the present
    head may have waited for that review (`_reviews_left`), and nothing else would wake it."""
    branch, head = bound
    owner = repository.split("/")[0]
    asked = f"/repos/{repository}/pulls?state=open&base=main&head={owner}:{quote(branch, safe='')}"
    heads = [
        pr["head"]["sha"]
        for pr in api.records(asked)
        if pr["head"]["ref"] == branch
        and (pr["head"].get("repo") or {}).get("full_name") == repository
        and pr["base"]["ref"] == "main"
    ]
    return heads[0] if len(heads) == 1 else head


def _left_by(name, prefix, api):
    """The runs that left an artifact of this name, by their number. Any run can leave one: the
    name says where to look, and `reviewed` what a run is.
    source: https://docs.github.com/en/rest/actions/artifacts#list-artifacts-for-a-repository"""
    left = api.records(f"{prefix}/artifacts?name={name}", "artifacts")
    ids = [(one.get("workflow_run") or {}).get("id") for one in left]
    require(all(type(run_id) is int for run_id in ids), "an artifact of a review names no run")
    return {run_id: api.request("GET", f"{prefix}/runs/{run_id}") for run_id in ids}


def _reviews_of(pr, head, repository, api):
    """The runs of the review that may speak of a pull request, and whether the last request for a
    review of this head still waits for its run.

    A run names itself by the artifacts it leaves before any model: one for the request that
    started it, one for the pull request it goes on to review (ci_review_runs.py). So
    what is read does not grow with the reviews of the others. A request without its artifact
    has a review that waits for a machine, got none, or failed before it could say anything.
    Of a run that left both artifacts the later answer counts: it can have been started again since the first.
    source: .github/workflows/claude-review-request.yml, the one file that asks."""
    prefix = f"/repos/{repository}/actions"
    asked = [
        run
        for run in api.records(
            f"{prefix}/workflows/claude-review-request.yml/runs?event=pull_request&head_sha={head}", "workflow_runs"
        )
        # Another pull request, a stranger's too, can have the same head.
        if run.get("head_branch") == pr["head"]["ref"]
        and (run.get("head_repository") or {}).get("full_name") == repository
    ]
    runs, awaited = {}, False
    if asked:
        last = max(asked, key=lambda run: run["run_started_at"])
        runs = _left_by(left_for_request(REVIEW, last["id"], last["run_attempt"]), prefix, api)
        # Any run can leave an artifact of this name: only a review of this head answers the request.
        awaited = not any(reviewed(run) == (pr["head"]["ref"], head) for run in runs.values())
    return [*{**runs, **_left_by(filed(REVIEW, pr["number"]), prefix, api)}.values()], awaited


# The jobs of claude-review.yml read here. The last one says in its name the commit the diff it judged starts at,
# which the writer of the input found, with no model.
# source: https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#context-availability,
# `jobs.<job_id>.name` reads `needs`; runs 50871197048 and 50840033500 of cdeust/architect-os: GitHub gives the
# name filled in for a job that ran, and as it is written for one that was skipped.
BUDGET_JOB = "Claude review budget"
INPUT_JOB = "Claude review input"
VERDICT_JOB = "Claude review verdict"
VERDICT_BASE = re.compile(VERDICT_JOB + " of the diff from ([0-9a-f]{40})")


def _verdict_said(job):
    """What the job of the verdict says: `approve`, `block`, or None when it gave none, and the
    commit its diff starts at. The verdict is the step GitHub marks in success, which only
    the workflow file of the default branch names; no comment is read."""
    said = {step.get("name") for step in job.get("steps") or [] if step.get("conclusion") == "success"}
    found = [word for word in ("approve", "block") if f"Verdict {word}" in said]
    base = VERDICT_BASE.fullmatch(job.get("name", ""))
    return (found[0] if len(found) == 1 else None), (base[1] if base else None)


def _answer_of(run, prefix, api):
    """The last review a run made of its head: when it started, when its budget listed the
    reviews before it, its verdict and the commit its diff starts at; None when it made none.
    A run started again is one more attempt of the same run. One that was passed over says
    nothing, so the review before it still stands. An attempt that runs one session again
    lists the other jobs as they were, the budget with the time it had."""
    attempts = {}
    for job in api.records(f"{prefix}/actions/runs/{run['id']}/jobs?filter=all", "jobs"):
        name = VERDICT_JOB if job["name"].startswith(VERDICT_JOB) else job["name"]
        attempts.setdefault(job["run_attempt"], {})[name] = job
    for number in range(max([run["run_attempt"], *attempts]), 0, -1):
        jobs = attempts.get(number, {})
        ended = {name: job.get("conclusion") for name, job in jobs.items()}
        passed_over = decide(
            "review_hold",
            "passed_over",
            budget_skipped=ended.get(BUDGET_JOB) == "skipped",
            budget_ended_well=ended.get(BUDGET_JOB) == "success",
            input_skipped=ended.get(INPUT_JOB) == "skipped",
        )
        if passed_over == "no":
            started = _started(run, number, prefix, api)
            listed = jobs.get(BUDGET_JOB, {}).get("started_at") or started
            return started, listed, *_verdict_said(jobs.get(VERDICT_JOB, {}))
    return None


def _started(run, number, prefix, api):
    """When this attempt of the run started. GitHub gives a run the start of its newest one.
    source: https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run-attempt"""
    if number == run["run_attempt"]:
        return run["run_started_at"]
    return api.request("GET", f"{prefix}/actions/runs/{run['id']}/attempts/{number}")["run_started_at"]


def _reviews_left(runs, bound, prefix, api):
    """What the reviews of a pull request say that decide for the head `bound`: those of this head,
    then those of others, none of either when no review of this head was made.

    They are the last review of the last run created for this head, and every review no other
    one was given: a budget lists the reviews made before it, and the review it admits answers
    for their Blockers (scripts/ci_review_later.py). One made after the last budget, by a run
    started again, is known to no review."""
    known = {}

    def answer(run):
        if run["id"] not in known:
            known[run["id"]] = _answer_of(run, prefix, api)
        return known[run["id"]]

    own = sorted((run for run in runs if reviewed(run) == bound), key=lambda run: run["id"], reverse=True)
    created = next(filter(answer, own), None)
    if created is None:
        return [], []
    made = {created["id"]: created}
    for run in sorted(runs, key=lambda run: run["run_started_at"], reverse=True):
        # No review of a run started after its newest attempt: from here on a budget listed them all.
        if run["run_started_at"] < max(answer(one)[1] for one in made.values()):
            break
        if answer(run):
            made[run["id"]] = run
    left = [
        run
        for run in made.values()
        if run is created
        or not any(answer(other)[1] > answer(run)[0] for other in made.values() if other is not run)
    ]
    said = {True: [], False: []}
    for run in left:
        said[reviewed(run) == bound].append(answer(run)[2:])
    return said[True], said[False]


def review_approves(pr, head, api, git):
    """The Claude review of this exact head decides the merge (ADR-1121).

    Only a run of the default branch's review file, bound by its title to the
    branch and the head of this pull request, approves it. A review of an older head
    has another title, so it cannot approve a newer head; it holds it when it blocks
    and no review was given what it found. The last review of the head decides: when it gave
    no verdict, an older one does not stand in for it.
    """
    repository = pr["base"]["repo"]["full_name"]
    prefix = f"/repos/{repository}"
    bound = (pr["head"]["ref"], head)
    found, awaited = _reviews_of(pr, head, repository, api)
    runs = [run for run in found if (reviewed(run) or [None])[0] == bound[0]]
    running = any(run.get("status") != "completed" for run in runs if reviewed(run) == bound)
    answers, others = ([], []) if awaited or running else _reviews_left(runs, bound, prefix, api)
    start = git.start(head) if answers else None
    step(
        "review_hold",
        "review_hold",
        awaited=awaited,
        running=running,
        made=bool(answers),
        answered=all(verdict is not None for verdict, _ in answers),
        same_base=all(base == start for _, base in answers),
        approves=all(verdict == "approve" for verdict, _ in answers),
        others_approve=all(verdict == "approve" for verdict, _ in others),
    )

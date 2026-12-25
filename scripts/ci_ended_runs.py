"""The runs that ended since the last sweep of ci_job_retry.py, and what that one left for this one (ADR-0061).

What a sweep reads stays small whatever the history: a run is looked into when it ended, and when its wait ends, each
once, between the last sweep that succeeded and this one. One that is held, until another run has ended or until GitHub
lists its jobs as they ended, is looked into by every sweep until then: each sweep writes on its own job from when the
next one looks (LOOKS_BACK).

The run whose end started the sweep is read by its number. A list of GitHub can lack it for some seconds more: the run
51703929510 of this repository ended at 02:08:20 on 25 December 2026, its own endpoint gave it as ended at 02:08:21, and
the list had it at 02:08:25, not yet at 02:08:23. A sweep that read such a list succeeded without that run, and each
later one would pass it over, so no sweep before stands for that run.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
"""

from __future__ import annotations

from datetime import datetime, timedelta
from typing import Any

import ci_review_runs as reviews
from ci_review_runs import Gh, Record, rows
from ci_run_awaited import MAIN, of_main

SELF = "job-retry.yml"
# The title of the annotation by which a sweep tells the next one from when to look at what ended.
LOOKS_BACK = "Next sweep looks back to"
# What starts this program on the default branch. A pull request can add an event of its own to the file, from a branch
# it names `main`: its run has the name and the branch of a sweep, and says what its author wants.
OWN_EVENTS = ("schedule", "workflow_run")
# "This endpoint will return up to 1,000 results for each search": a longer period is read in halves.
# source: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
SEARCH = 1000
# source: GitHub REST per_page maximum.
PER_PAGE = 100
# What a sweep reads of a run, in a list and by its number.
FIELDS = (
    "id, path, event, conclusion, run_attempt, created_at, updated_at, display_title, head_branch, head_sha"
    ", head_repository: .head_repository.full_name, referenced_workflows"
)


def moment(text: Any) -> datetime:
    if not isinstance(text, str):
        raise reviews.RunsError("not a date")
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def written(time: datetime) -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ")


def runs_of(gh: Gh, asked: str, since: datetime, until: datetime) -> list[Record]:
    """Every run created in the period that GitHub gives for this question. One may be there twice."""
    query = f"{asked}&created={written(since)}..{written(until)}"
    count = int(gh([f"{query}&per_page=1", "--jq", ".total_count"]))
    if count > SEARCH and until - since > timedelta(seconds=1):
        middle = since + (until - since) // 2
        # The two halves share a second.
        return [*runs_of(gh, asked, since, middle), *runs_of(gh, asked, middle, until)]
    found = rows(gh([f"{query}&per_page={PER_PAGE}", "--paginate", "--jq", f".workflow_runs[] | {{{FIELDS}}}"]))
    if any(type(run.get("id")) is not int or type(run.get("run_attempt")) is not int for run in found):
        raise reviews.RunsError("a run without its number")
    return found


def ended_badly(run: Record) -> bool:
    """True for a run that failed, and for one that ended cancelled when it was started again. A first attempt copies no
    job: it ends so because one of its own was cancelled, and starts nothing."""
    end = run.get("conclusion")
    return end == "failure" or (end == "cancelled" and run["run_attempt"] > 1)


def failed_runs(gh: Gh, repo: str, since: datetime, until: datetime) -> list[Record]:
    """Every run created in the period that ended badly. One with a job that had no machine is a failed one."""
    asked = [f"repos/{repo}/actions/runs?status={end}" for end in ("failure", "cancelled")]
    found = {run["id"]: run for one in asked for run in runs_of(gh, one, since, until)}
    # Read again: a filter the API dropped would let a run in that did not fail. The older one comes first: where nobody
    # knows whether two have one group, the newer one, started after it, stops it, and never the other way round.
    return sorted((run for run in found.values() if ended_badly(run)), key=lambda run: run["id"])


def as_it_ended(gh: Gh, repo: str, number: int, attempt: int) -> Record:
    """The run whose end started this program, by its number.

    GitHub can still give it as it was before: under way, or at an attempt before that one. Such an answer is older than
    the event, so it is none, and the sweep does not succeed."""
    [run] = rows(gh([f"repos/{repo}/actions/runs/{number}", "--jq", f"{{status, {FIELDS}}}"]))
    if (run["run_attempt"], run["status"] == "completed") < (attempt, True):
        raise reviews.RunsError("GitHub still gives it as it was before its end")
    return run


def is_a_sweep(repo: str, run: Record) -> bool:
    """True for a run of this program on the default branch that succeeded. What GitHub gives is read again: a filter
    that it dropped would let another one in."""
    return of_main(repo, run) and run["event"] in OWN_EVENTS and run["conclusion"] == "success"


def last_sweep(gh: Gh, repo: str) -> datetime | None:
    """From when this sweep looks at what ended: the beginning of the last one that succeeded, or the first end of the
    runs that it held, when that is before. None when it did not say: it may have held one, so all is read, once."""
    fields = "id, created_at, event, conclusion, head_branch, head_repository: .head_repository.full_name"
    asked = [f"{SELF}/runs?branch={MAIN}&event={event}&status=success&per_page=1" for event in OWN_EVENTS]
    given = [[f"repos/{repo}/actions/workflows/{one}", "--jq", f".workflow_runs[] | {{{fields}}}"] for one in asked]
    found = [run for one in given for run in rows(gh(one)) if is_a_sweep(repo, run)]
    if not found:
        return None
    run = max(found, key=lambda one: one["id"])
    jobs = f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page={PER_PAGE}"
    notes = [note for job in rows(gh([jobs, "--jq", ".jobs[] | {id}"])) for note in notes_of(gh, repo, job)]
    told = [note["message"] for note in notes if note["title"] == LOOKS_BACK]
    return min(map(moment, [run["created_at"], *told])) if told else None


def notes_of(gh: Gh, repo: str, job: Record) -> list[Record]:
    fields = "{title, message, path, start_line}"
    return rows(gh([f"repos/{repo}/check-runs/{job['id']}/annotations", "--jq", f".[] | {fields}"]))

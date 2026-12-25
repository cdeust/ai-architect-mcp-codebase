"""The runs that ended since the last sweep of ci_job_retry.py, and those that this one left to the next (ADR-0061).

What a sweep reads stays small whatever the history: a run is looked into when it ended, and when its wait ends, each
once, between the last sweep and this one. One that is held, until another run has ended or until GitHub gives it and
its jobs as they ended, is looked into by every sweep until then, and so is one that a sweep could not deal with: each
sweep writes on its own job which runs it leaves (READS_AGAIN), and the next one reads each of them by its number.

So it does with the run whose end started it. A list of GitHub can lack a run for some seconds after its end: the run
51703929510 of this repository ended at 02:08:20 on 25 December 2026, its own endpoint gave it as ended at 02:08:21, and
the list had it at 02:08:25, not yet at 02:08:23. A sweep that read such a list ended without that run, and each later
one would pass it over. The lists are of the runs that were made up to 30 days before the last sweep, too, and a run
can be held until it is older. The theorems of rattle/job_retry/proofs/Sweeps.antt say that no run which is held is
lost, whatever the number of runs and of sweeps, when each sweep reads what the one before it left (`last_sweep`).

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
"""

from __future__ import annotations

import itertools
import re
import subprocess
from datetime import datetime, timedelta
from typing import Any, NamedTuple

import ci_review_runs as reviews
from ci_review_runs import Gh, Record, rows
from ci_run_awaited import MAIN, of_main

SELF = "job-retry.yml"
# The title of the annotation by which a sweep leaves runs to the next one, and its word when it leaves none. It names
# each by its number and by its attempt that ended.
READS_AGAIN = "Next sweep reads again"
NOTHING = "none"
HELD = re.compile(r"(\d+)/(\d+)")
# The runner cuts a longer message of a workflow command.
# source: https://github.com/actions/runner/blob/main/src/Runner.Worker/ExecutionContext.cs, `_maxIssueMessageLength`,
# read on 25 December 2026
MESSAGE = 4096
# What starts this program on the default branch. A pull request can add an event of its own to the file, from a branch
# it names `main`: its run has the name and the branch of a sweep, and says what its author wants.
OWN_EVENTS = ("schedule", "workflow_run")
# How a run of it ends once it began to sweep. GitHub skips it for the end of a run that starts nothing.
SWEPT = ("success", "failure", "cancelled")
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


class LastSweep(NamedTuple):
    """When the last sweep began, and the runs that it left: the attempt that ended, by the number of the run."""

    began: datetime
    left: dict[int, int]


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


def numbered(gh: Gh, repo: str, number: int) -> Record | None:
    """The run that has this number, by a request of its own; None when GitHub has it no more."""
    try:
        [run] = rows(gh([f"repos/{repo}/actions/runs/{number}", "--jq", f"{{status, {FIELDS}}}"]))
    except subprocess.CalledProcessError as error:
        if b"(HTTP 404)" not in error.stderr:
            raise
        return None
    return run


def is_a_sweep(repo: str, run: Record) -> bool:
    """True for a run of this program on the default branch that has ended, well or not. What GitHub gives is read
    again: a filter that it dropped would let another one in."""
    return of_main(repo, run) and run["event"] in OWN_EVENTS and run["conclusion"] in SWEPT


def last_sweep(gh: Gh, repo: str) -> LastSweep | None:
    """The last sweep: the one that ended last, for one that a person starts again keeps the time at which it was made.
    None when it did not say which runs it left: it may have left one, so all is read, once.

    Sweeps go one at a time, and the list of them can be late too: it can still give the one before this as under way.
    So each that it gives so is read by its number. This one is among them, and has not ended."""
    fields = "id, created_at, updated_at, event, conclusion, head_branch"
    fields += ", head_repository: .head_repository.full_name"
    found = []
    for event, state in itertools.product(OWN_EVENTS, (*SWEPT, "in_progress")):
        asked = f"repos/{repo}/actions/workflows/{SELF}/runs?branch={MAIN}&event={event}&status={state}"
        given = rows(gh([f"{asked}&per_page={PER_PAGE}", "--jq", f".workflow_runs[] | {{{fields}}}"]))
        found += given if state in SWEPT else [numbered(gh, repo, run["id"]) for run in given]
    found = [run for run in found if run is not None and is_a_sweep(repo, run)]
    if not found:
        return None
    run = max(found, key=lambda one: (moment(one["updated_at"]), one["id"]))
    jobs = f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page={PER_PAGE}"
    notes = [note for job in rows(gh([jobs, "--jq", ".jobs[] | {id}"])) for note in notes_of(gh, repo, job)]
    left = runs_left([note["message"] for note in notes if note["title"] == READS_AGAIN])
    return None if left is None else LastSweep(moment(run["created_at"]), left)


def runs_left(told: list[str]) -> dict[int, int] | None:
    """The runs that a sweep left, by what it wrote with this title; None when that is not one list of them."""
    if told == [NOTHING]:
        return {}
    named = [HELD.fullmatch(one) for text in told for one in text.split(" ")]
    if len(told) != 1 or None in named:
        return None
    return {int(one[1]): int(one[2]) for one in named}


def leaves(left: dict[int, int]) -> str | None:
    """What a sweep writes of the runs that it leaves to the next one; None when one line cannot name them all."""
    named = " ".join(f"{number}/{attempt}" for number, attempt in left.items()) or NOTHING
    return f"::notice title={READS_AGAIN}::{named}" if len(named) <= MESSAGE else None


def notes_of(gh: Gh, repo: str, job: Record) -> list[Record]:
    """What GitHub wrote on this job, and what the job wrote with a workflow command."""
    asked = f"repos/{repo}/check-runs/{job['id']}/annotations?per_page={PER_PAGE}"
    return rows(gh([asked, "--jq", ".[] | {title, message, path, start_line, annotation_level}"]))

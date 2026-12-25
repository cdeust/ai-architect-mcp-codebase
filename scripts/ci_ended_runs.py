"""The runs of a repository that ended badly, as GitHub lists them and as it gives each by its number (ADR-0061).

A list of GitHub can lack a run for some seconds after its end: the run 51703929510 of this repository ended at 02:08:20
on 25 December 2026, its own endpoint gave it as ended at 02:08:21, and the list had it at 02:08:25, not yet at
02:08:23. So a sweep of ci_job_retry.py reads by its number each run that it knows of, and asks the lists for the time
in which they can have lacked one too (scripts/ci_past_sweeps.py).

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
"""

from __future__ import annotations

import subprocess
from datetime import datetime, timedelta
from typing import Any

import ci_review_runs as reviews
from ci_review_runs import Gh, Record, rows

# What GitHub calls a run that ended.
ENDED = "completed"
# "You can re-run a workflow run [...] up to 30 days after its initial run."
# source: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
REOPENED = timedelta(days=30)
# How long GitHub lets a run go on: one that ended since a moment was made at most so long before it.
# source: https://docs.github.com/en/actions/reference/limits, "35 days"
LASTS = timedelta(days=35)
# How long GitHub has to list a run, the jobs of one as they ended and what a job wrote, once they are. An hour is far
# more than it takes: what is done after it costs more, or asks a person.
# source: five seconds at most for each of the six runs of ai-architect-mcp-spec that were watched as they ended on 25
# December 2026 (ADR-0061, point 8)
LISTED = timedelta(hours=1)
# "This endpoint will return up to 1,000 results for each search": a longer period is read in halves.
# source: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
SEARCH = 1000
# source: GitHub REST per_page maximum.
PER_PAGE = 100
# What a sweep reads of a run, in a list and by its number.
FIELDS = (
    "id, status, path, event, conclusion, run_attempt, created_at, run_started_at, updated_at, display_title"
    ", head_branch, head_sha, head_repository: .head_repository.full_name, referenced_workflows"
)

# The number of a run, and that of one of its attempts.
Attempt = tuple[int, int]


def moment(text: Any) -> datetime:
    if not isinstance(text, str):
        raise reviews.RunsError("not a date")
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def written(time: datetime) -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ")


def too_old(run: Record, at: datetime) -> bool:
    """True when GitHub runs it again no more at that moment, for its age."""
    return at >= moment(run.get("created_at")) + REOPENED


def cause_of(error: Exception) -> str:
    """What the log says of an error. The words of a RunsError are this program's own. Those of another can be GitHub's,
    and a line of the log can be a command."""
    return str(error) if isinstance(error, reviews.RunsError) else type(error).__name__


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
    """Every run that ended badly in the period, among others. One with a job that had no machine is a failed one."""
    asked = [f"repos/{repo}/actions/runs?status={end}" for end in ("failure", "cancelled")]
    found = {run["id"]: run for one in asked for run in runs_of(gh, one, since - LASTS, until)}
    # Read again: a filter the API dropped would let a run in that did not fail.
    return [run for run in found.values() if ended_badly(run)]


def numbered(gh: Gh, repo: str, number: int, attempt: int | None = None) -> Record | None:
    """The run that has this number, or this attempt of it, by a request of its own; None when GitHub has it no more."""
    asked = f"repos/{repo}/actions/runs/{number}" + (f"/attempts/{attempt}" if attempt else "")
    try:
        [run] = rows(gh([asked, "--jq", f"{{{FIELDS}}}"]))
    except subprocess.CalledProcessError as error:
        if b"(HTTP 404)" not in error.stderr:
            raise
        return None
    return run


def notes_of(gh: Gh, repo: str, job: Record) -> list[Record]:
    """What GitHub wrote on this job, and what the job wrote with a workflow command."""
    asked = f"repos/{repo}/check-runs/{job['id']}/annotations?per_page={PER_PAGE}"
    return rows(gh([asked, "--jq", ".[] | {title, message, path, start_line, annotation_level}"]))

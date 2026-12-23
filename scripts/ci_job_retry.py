#!/usr/bin/env python3
"""Run again the jobs that GitHub cancelled because it had no machine for them (ADR-0061).

GitHub looks for a hosted machine for a quarter of an hour or more; when it finds none, it cancels the job, and the run
is red though nothing is wrong with the work. From 16 to 23 December 2026 that was the only cause of 16 red runs here,
and each waited for a person.

A job no machine ran is one GitHub says so of, in an annotation (NO_MACHINE). It is started again at once, with the jobs
that depend on it and no other: it waited already, and a place in the queue costs nothing. This holds for every run of
this repository's own commits (main, a release tag) and for those of a pull request that is open on that head, a fork's
too: nothing of its author decides here. This program sets no end to it: GitHub does, after 30 days (REOPENED) or 50
attempts (RERUNS), then a person decides.

Who starts it (job-retry.yml): the completion of each run it may start again, and a schedule for an event that got lost.
The schedule alone is not enough: asked for every two hours, GitHub gave one every 7.7 hours in the median.

What it reads stays small whatever the history: a run is looked into once, by the first sweep that follows its end.

Ported from architect-os (docs/design/journal/426.md there), without the part about a model that did not answer.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
https://docs.github.com/en/rest/actions/workflow-runs#re-run-failed-jobs-from-a-workflow-run
https://docs.github.com/en/rest/actions/workflow-runs#re-run-a-job-from-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
https://docs.github.com/en/rest/commits/commits#list-pull-requests-associated-with-a-commit
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from collections.abc import Callable, Iterator
from datetime import datetime, timedelta, timezone
from typing import Any

Record = dict[str, Any]
Gh = Callable[[list[str]], str]

SELF = "job-retry.yml"
MAIN = "main"
PULL_REQUEST = "pull_request"
# How the annotation of a job that GitHub gave no machine begins, read on the runs 51252698831 of architect-os and
# 51260595767 of this repository, 23 December 2026.
NO_MACHINE = "The job was not acquired by Runner"
# "You can re-run a workflow run [...] up to 30 days after its initial run." "A workflow run can be re-run a maximum of
# 50 times. This limit includes both full re-runs and re-runs of a subset of jobs."
# source: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
REOPENED = timedelta(days=30)
RERUNS = 50
# "This endpoint will return up to 1,000 results for each search": a longer period is read in halves.
# source: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
SEARCH = 1000
# source: GitHub REST per_page maximum.
PER_PAGE = 100
# source: one page of the API takes under two seconds (sweep of 23 December 2026); this finds a call that hangs.
CALL_SECONDS = 60


class ProtocolError(Exception):
    """GitHub answered something this program does not read."""


def gh_api(arguments: list[str]) -> str:
    command = ["gh", "api", *arguments]
    return subprocess.run(command, capture_output=True, text=True, check=True, timeout=CALL_SECONDS).stdout


def rows(text: str) -> list[Record]:
    found = [json.loads(line) for line in text.splitlines() if line.strip()]
    if any(not isinstance(row, dict) for row in found):
        raise ProtocolError("not a list of objects")
    return found


def moment(text: Any) -> datetime:
    if not isinstance(text, str):
        raise ProtocolError("not a date")
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def written(time: datetime) -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ")


def failed_runs(gh: Gh, repo: str, since: datetime, until: datetime) -> list[Record]:
    """Every failed run created in the period. GitHub counts a run with a job it had no machine for as failed."""
    query = f"repos/{repo}/actions/runs?status=failure&created={written(since)}..{written(until)}"
    count = int(gh([f"{query}&per_page=1", "--jq", ".total_count"]))
    if count > SEARCH and until - since > timedelta(seconds=1):
        middle = since + (until - since) // 2
        # The two halves share a second, so a run may be read twice: it is kept once.
        halves = [(since, middle), (middle, until)]
        found = [run for half in halves for run in failed_runs(gh, repo, *half)]
        return list({run["id"]: run for run in found}.values())
    fields = "id, event, conclusion, run_attempt, created_at, updated_at, head_sha"
    fields += ", head_repository: .head_repository.full_name"
    found = rows(gh([f"{query}&per_page={PER_PAGE}", "--paginate", "--jq", f".workflow_runs[] | {{{fields}}}"]))
    if any(type(run.get("id")) is not int or type(run.get("run_attempt")) is not int for run in found):
        raise ProtocolError("a run without its number")
    # Read again: a filter the API dropped would let a run in that did not fail.
    return [run for run in found if run.get("conclusion") == "failure"]


def last_sweep(gh: Gh, repo: str) -> datetime | None:
    query = f"branch={MAIN}&status=success&per_page=1"
    found = rows(gh([f"repos/{repo}/actions/workflows/{SELF}/runs?{query}", "--jq", ".workflow_runs[] | {created_at}"]))
    return moment(found[0].get("created_at")) if found else None


def without_machine(gh: Gh, repo: str, run: Record) -> list[int]:
    """The jobs of the last attempt that no machine ran."""
    found: list[int] = []
    jq = ".jobs[] | {id, conclusion, runner_id, steps: (.steps | length)}"
    for job in rows(gh([f"repos/{repo}/actions/runs/{run['id']}/jobs?per_page={PER_PAGE}", "--paginate", "--jq", jq])):
        if type(job.get("id")) is not int:
            raise ProtocolError("a job without its number")
        if not {"conclusion": "cancelled", "runner_id": 0, "steps": 0}.items() <= job.items():
            continue
        # A job a person or a newer commit cancelled in the queue ran on no machine either: the annotation tells them.
        notes = rows(gh([f"repos/{repo}/check-runs/{job['id']}/annotations", "--jq", ".[] | {message}"]))
        if any(str(note.get("message")).startswith(NO_MACHINE) for note in notes):
            found.append(job["id"])
    return found


def awaited(gh: Gh, repo: str, run: Record) -> bool:
    """True when someone waits for this run: it is of this repository's own commits, or of an open pull request's head."""
    if run.get("event") != PULL_REQUEST:
        return run.get("head_repository") == repo
    head = run.get("head_sha")
    if not isinstance(head, str) or not head:
        raise ProtocolError("a run without its commit")
    jq = ".[] | {state, head: .head.sha}"
    pulls = rows(gh([f"repos/{repo}/commits/{head}/pulls?per_page={PER_PAGE}", "--paginate", "--jq", jq]))
    return any({"state": "open", "head": head}.items() <= pull.items() for pull in pulls)


def queue_again(gh: Gh, repo: str, run: Record, jobs: list[int], now: datetime) -> str:
    """Ask for a machine again. GitHub starts one job again with those that depend on it, or every job that failed."""
    if now >= moment(run.get("created_at")) + REOPENED or run["run_attempt"] > RERUNS:
        return f"run {run['id']}: no machine, GitHub runs it again no more, a person starts a new run"
    again = f"jobs/{jobs[0]}/rerun" if len(jobs) == 1 else f"runs/{run['id']}/rerun-failed-jobs"
    gh([f"repos/{repo}/actions/{again}", "--method", "POST"])
    return f"run {run['id']}: attempt {run['run_attempt'] + 1} started, GitHub gave a job no machine"


def retry(gh: Gh, repo: str, run: Record, now: datetime) -> str | None:
    jobs = without_machine(gh, repo, run)
    return queue_again(gh, repo, run, jobs, now) if jobs and awaited(gh, repo, run) else None


def sweep(gh: Gh, repo: str, now: datetime) -> Iterator[tuple[bool, str]]:
    """What was done for each run, and whether it could be: a run GitHub refuses to answer for stops no other one."""
    since = now - REOPENED
    last = last_sweep(gh, repo) or since
    for run in failed_runs(gh, repo, since, now):
        try:
            done = retry(gh, repo, run, now) if moment(run.get("updated_at")) > last else None
        except (ProtocolError, subprocess.SubprocessError) as error:
            yield False, f"::error title=Job retry::run {run['id']}: {type(error).__name__}"
        else:
            if done:
                yield True, done


def main() -> int:
    """0 when every run was dealt with. After a 1, the next sweep looks again at everything since the last 0."""
    dealt = True
    for done, line in sweep(gh_api, os.environ["GH_REPO"], datetime.now(timezone.utc)):
        print(line, flush=True)
        dealt = dealt and done
    return 0 if dealt else 1


if __name__ == "__main__":
    sys.exit(main())

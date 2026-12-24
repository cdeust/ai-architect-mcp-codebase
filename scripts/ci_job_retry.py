#!/usr/bin/env python3
"""Run again the jobs that GitHub cancelled because it had no machine for them (ADR-0061).

GitHub looks for a hosted machine for a quarter of an hour or more; when it finds none, it cancels the job, and the run
is red though nothing is wrong with the work. From 16 to 23 December 2026 that was the only cause of 16 red runs here,
and each waited for a person.

A job no machine ran is one GitHub says so of, in an annotation (NO_MACHINE). It is started again at once, with the jobs
that depend on it and no other: it waited already, and a place in the queue costs nothing. This holds for every run of
this repository's own commits (main, a release tag) and for those of a pull request that is open on that head, a fork's
too: nothing of its author decides here.

A job that failed on its machine is not started again, unless it depends on one that is: GitHub starts those with it. It
takes one request for a run that has ended, for one job or for every failed one. So when each bad job of the run is one
no machine ran, or one of the jobs that wait for the others and refuse to go on without them (AGGREGATES), they start
together; beside any other, they start one at a time, the one that has waited longest first, and the end of each attempt
wakes this program for the next. This program sets no end to it: GitHub does, after 30 days (REOPENED) or 50 attempts
(RERUNS), then a person decides.

Who starts it (job-retry.yml): the completion of each run it may start again, and a schedule for an event that got lost.
The schedule alone is not enough: asked for every two hours, GitHub gave one every 7.7 hours in the median.

What it reads stays small whatever the history: a run is looked into when it ended between the last sweep that
succeeded and this one, so once for each attempt.

What a job is, whether somebody waits for a run and what is asked for it are proved decisions (rattle/job_retry,
ADR-0064): this program reads the facts, and the answers from their table.

Ported from architect-os (docs/design/journal/426.md there), without the part about a model that did not answer, and
from the same program of ai-architect-mcp-spec (docs/design/work-follows-its-input.md there), which keeps such a job
apart from one that failed.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
https://docs.github.com/en/rest/actions/workflow-runs#re-run-failed-jobs-from-a-workflow-run
https://docs.github.com/en/rest/actions/workflow-runs#re-run-a-job-from-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
https://docs.github.com/en/rest/commits/commits#list-pull-requests-associated-with-a-commit
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from collections.abc import Callable, Iterator
from datetime import datetime, timedelta, timezone
from functools import cache
from typing import Any

from ci_decisions import decide

Record = dict[str, Any]
Gh = Callable[[list[str]], str]

SELF = "job-retry.yml"
MAIN = "main"
PULL_REQUEST = "pull_request"
# How the annotation of a job that GitHub gave no machine begins, read on the runs 51252698831 of architect-os and
# 51260595767 of this repository, 23 December 2026.
NO_MACHINE = "The job was not acquired by Runner"
# The jobs that wait for others, whatever became of them, by workflow and by name, and the step with which each refuses
# to go on without one. Failed there and nowhere else, it failed for the others and not for the commit.
# test_ci_job_retry.py holds this table to the workflows.
ADMITTED = "Require the jobs of this run, and the proof of this commit"
AGGREGATES = {
    ("Pipeline", "merge"): "Require the test jobs of this run",
    ("Pipeline", "admission"): ADMITTED,
    ("Pipeline after merge", "pipeline / admission"): ADMITTED,
}
# How a job ends that is not to be done again.
# source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run, `conclusion`
PASSED = ("success", "neutral", "skipped")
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
SHA = re.compile(r"[0-9a-f]{40}")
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


def jobs_of(gh: Gh, repo: str, run: Record, attempts: str) -> list[Record]:
    """The jobs of the run: of its last attempt ("latest"), or of every one ("all")."""
    # `steps` is optional in the answer of GitHub: a job without them has none that failed.
    # source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run, response schema
    fields = "id, workflow_name, name, conclusion, runner_id, completed_at, steps: (.steps | length)"
    fields += ', failed: [.steps[]? | select(.conclusion == "failure") | .name]'
    endpoint = f"repos/{repo}/actions/runs/{run['id']}/jobs?filter={attempts}&per_page={PER_PAGE}"
    found = rows(gh([endpoint, "--paginate", "--jq", f".jobs[] | {{{fields}}}"]))
    if any(type(job.get("id")) is not int for job in found):
        raise ProtocolError("a job without its number")
    return found


def found_none(gh: Gh, repo: str, job: Record) -> bool:
    """True when GitHub says of this job that it found no machine for it."""
    notes = rows(gh([f"repos/{repo}/check-runs/{job['id']}/annotations", "--jq", ".[] | {message}"]))
    return any(str(note.get("message")).startswith(NO_MACHINE) for note in notes)


def copied_from(job: Record, earlier: list[Record]) -> Iterator[Record]:
    """The originals of a job in earlier attempts.

    An attempt lists the jobs it did not run too, each a copy with another id, the times of the original and none of its
    annotations (run 51194495549 of architect-os, attempts 1 and 2, read on 23 December 2026).
    """
    for one in earlier:
        if one["id"] != job["id"] and all(one[key] == job[key] for key in ("name", "completed_at")):
            yield one


def kind_of(job: Record, no_machine: Callable[[], bool]) -> str:
    """What the table says one job of the last attempt is: done, waited, stopped or broken."""
    asks = AGGREGATES.get((job["workflow_name"], job["name"]))
    return decide(
        "job_retry",
        "job",
        succeeded=job["conclusion"] in PASSED,
        failed=job["conclusion"] == "failure",
        only_waited=job["failed"] == [asks],
        cancelled=job["conclusion"] == "cancelled",
        has_no_runner=job["runner_id"] == 0,
        has_no_step=job["steps"] == 0,
        # A job that a person or a newer commit cancelled in the queue ran on no machine either: the annotation tells.
        no_machine=no_machine,
    )


def sorted_out(gh: Gh, repo: str, run: Record) -> tuple[list[Record], bool]:
    """The jobs of the last attempt that no machine ran, the one that has waited longest first; and whether another one
    is wrong by itself."""
    earlier = cache(lambda: jobs_of(gh, repo, run, "all"))

    def original(job: Record) -> str:
        return kind_of(job, lambda: found_none(gh, repo, job))

    def no_machine(job: Record) -> bool:
        if found_none(gh, repo, job):
            return True
        return run["run_attempt"] > 1 and any(original(one) == "stopped" for one in copied_from(job, earlier()))

    kinds = [(kind_of(job, lambda job=job: no_machine(job)), job) for job in jobs_of(gh, repo, run, "latest")]
    stopped = sorted((job for kind, job in kinds if kind == "stopped"), key=lambda job: moment(job["completed_at"]))
    return stopped, any(kind == "broken" for kind, _ in kinds)


def on_open_pull(gh: Gh, repo: str, run: Record) -> bool:
    head = run.get("head_sha")
    if not isinstance(head, str) or not SHA.fullmatch(head):
        raise ProtocolError("a run without its commit")
    jq = ".[] | {state, head: .head.sha}"
    pulls = rows(gh([f"repos/{repo}/commits/{head}/pulls?per_page={PER_PAGE}", "--paginate", "--jq", jq]))
    return any({"state": "open", "head": head}.items() <= pull.items() for pull in pulls)


def retry(gh: Gh, repo: str, run: Record, last: datetime, now: datetime) -> str | None:
    """Ask for a machine again when somebody waits for this run. None when nothing is to do."""
    # GitHub gives its times to the second: a run that ended in the second the last sweep began may have been too late
    # for it. One it started again has no conclusion now, so nothing is started twice.
    interest = decide(
        "job_retry",
        "run",
        swept_before=moment(run.get("updated_at")) < last,
        of_pull_request=run.get("event") == PULL_REQUEST,
        on_open_pull=lambda: on_open_pull(gh, repo, run),
        of_this_repository=run.get("head_repository") == repo,
    )
    if interest == "unwanted":
        return None
    jobs, some_broken = sorted_out(gh, repo, run)
    asked = decide(
        "job_retry",
        "again",
        some_stopped=bool(jobs),
        several_stopped=len(jobs) > 1,
        some_broken=some_broken,
        too_old=now >= moment(run.get("created_at")) + REOPENED,
        no_attempt_left=run["run_attempt"] > RERUNS,
    )
    if asked == "nothing":
        return None
    if asked == "person":
        return f"run {run['id']}: no machine, GitHub runs it again no more, a person starts a new run"
    # The request for the failed jobs starts every one, that for a job those that depend on it too.
    together = asked == "all_failed"
    again = f"runs/{run['id']}/rerun-failed-jobs" if together else f"jobs/{jobs[0]['id']}/rerun"
    gh([f"repos/{repo}/actions/{again}", "--method", "POST"])
    left = 0 if together else len(jobs) - 1
    after = f", {left} more after it" if left else ""
    return f"run {run['id']}: attempt {run['run_attempt'] + 1} started, GitHub gave a job no machine{after}"


def sweep(gh: Gh, repo: str, now: datetime) -> Iterator[tuple[bool, str]]:
    """What was done for each run, and whether it could be: a run GitHub refuses to answer for, or answers in a form this
    program cannot read, stops no other one. It is named, and the sweep fails, so the next one reads it again."""
    since = now - REOPENED
    last = last_sweep(gh, repo) or since
    for run in failed_runs(gh, repo, since, now):
        try:
            done = retry(gh, repo, run, last, now)
        except Exception as error:  # any: one kind left out would stop every later sweep at the same run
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

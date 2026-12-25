#!/usr/bin/env python3
"""Run again the jobs that stopped for want of a machine or of an answer, and not for what they judge (ADR-0061).

A job that failed for what it judged is never started again. Three others are, and each waited for a person before:

- GitHub had no machine for it. It looks for a hosted one for a quarter of an hour or more, finds none, cancels the job,
  and says so in an annotation (NO_MACHINE). From 16 to 23 December 2026 that alone made 16 runs red here. It starts
  again at once: it waited already, and a place in the queue costs nothing.
- GitHub lost it: its machine in the middle of a step, said in an annotation (LOST), or its first step that failed is
  one that only asks for something, a checkout, an artifact, a signature, an image (asking_steps), and wrote at its last
  attempt that no service answered (`no_service`, scripts/ci_job_log.py). Of the 87 runs that failed from 24 November to
  24 December 2026 one was, of 478 of cdeust/architect-os four, of 376 of cdeust/ai-architect-mcp-spec two. It starts
  again at once the first time. In a run that was started again already it waits: a service that is down is not asked
  without an end. A step that asked for what is not there, a version of an action or a file to send, failed for the
  commit.
- What it asked did not answer: the model, when the account has reached its limit or the API is overloaded, or GitHub
  itself. The job says it in one fixed word (scripts/ci_session_failure.py, scripts/ci_no_answer.py, UNREACHED). In the
  same month 22 reviews of ai-architect-mcp-spec ended so, and 8 here at the same hours, for the model; one merge there
  and one in architect-os, for GitHub (HTTP 502). It waits.

Nothing is done twice. A job writes the same at each attempt, and takes what is there already or stops at it. One is
apart: its session may write in the repository as it sees fit (ACTS). It starts again only when that session did not
begin. One that failed at its first request had begun: its action writes to the issue before it, and the person who
asked may have asked again since.

A run that waits starts again once it has waited as long as it already lasts, from its creation to its last end. The
wait doubles, so a limit of any length is met without a number for it. This program sets no end to it: GitHub does,
after 30 days (REOPENED) or 50 attempts (RERUNS), then a person decides.

A run starts again only when somebody waits for it (scripts/ci_run_awaited.py). What a job writes is the word of the
author of its branch: it starts something on main alone. So is the name of a step: it says that a job was lost only in a
run of this repository's own files, whose author may start the run again without this program. A person agrees to the
runs of a stranger, one by one, and GitHub asks for no other agreement when a run starts again: there, only what GitHub
itself says counts.

GitHub takes one request for a run that has ended, for one job with those that depend on it, or for every failed one. So
the jobs that start again start together when each other one passed, or is one of the jobs that wait for the others and
refuse to go on without them (AGGREGATES). Beside any other failure they start one at a time, the one that has waited
longest first, and the end of each attempt wakes this program for the next. GitHub calls an attempt cancelled, and not
failed, when it copied a job without a machine that still waits for its turn (attempt 2 of the run 51537229102 of this
repository). It says the same of one that a person or a newer run cancelled. That one is left as it is: a job of it was
cancelled, and GitHub does not say that it had no machine for that job or lost it.

GitHub gives the end of a run, its jobs and what it says of a job in three answers, and each can be older than the one
before: a run that goes on, no job, one without an end or of the attempt before, one that did not pass and no word of
why. Nothing is decided on such an answer. The run is held, and the next sweep reads it again. A few runs never have
another list, so GitHub has an hour for it (LISTED). Then the jobs that it lists as they ended are judged, and each that
starts again starts alone: the request for every failed one could start one of which nothing is known. When none does,
the log says that a person looks at the run.

Who starts it (job-retry.yml): the completion of each run, and a schedule for the waits that end while nothing runs. The
schedule alone is not enough: asked for every two hours, GitHub gave one every 7.7 hours in the median. Which runs a
sweep looks into is in scripts/ci_ended_runs.py.

What a job came to, why a run starts again, whether somebody waits for it, whether it and its jobs are given as they
ended, when it starts, and what is asked for it are proved decisions (rattle/job_retry, ADR-0064): this program reads
the facts, and the answers from their table. scripts/ci_ended_jobs.py reads what GitHub says of each job.

Ported from architect-os (docs/design/journal/426.md and 445.md there), and from the same program of
ai-architect-mcp-spec (docs/design/work-follows-its-input.md there), which keeps a job that failed for the others apart
from one that failed.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#re-run-failed-jobs-from-a-workflow-run
https://docs.github.com/en/rest/actions/workflow-runs#re-run-a-job-from-a-workflow-run
"""

from __future__ import annotations

import os
import subprocess
import sys
from collections.abc import Callable, Iterator
from datetime import datetime, timedelta, timezone
from functools import cache
from typing import NamedTuple

import ci_review_runs as reviews
from ci_decisions import Fact, decide
from ci_ended_jobs import Notes, asks, listed_jobs
from ci_ended_runs import LastSweep, ended_badly, failed_runs, last_sweep, leaves, moment, numbered, written
from ci_review_runs import Gh, Record
from ci_run_awaited import interest_in, of_main, of_this

# How the annotation of a job that GitHub gave no machine begins, read on the runs 51252698831 of architect-os and
# 51260595767 of this repository, 23 December 2026.
NO_MACHINE = "The job was not acquired by Runner"
# And of a job whose machine it lost: "The hosted runner lost communication with the server.", read on the run
# 51539066578 of architect-os, 24 December 2026; what the runner says when its machine is shut down
# (https://github.com/actions/runner, src/Runner.Worker/JobRunner.cs); and what GitHub says of a job that it cancels
# itself, read on five jobs of the runs 30151389714 and 30157313780 of this repository, 25 July 2026.
LOST = (
    "The hosted runner ",
    "The runner has received a shutdown signal",
    "GitHub Actions has encountered an internal error when running your job",
)
# The titles and the words by which a job says that it got no answer: a session, a limit of the account and an overload
# or an error of the model's API (scripts/ci_session_failure.py); a program, that GitHub was silent (SILENCE of
# scripts/ci_no_answer.py). Every other word needs a person.
UNREACHED = (
    ("Claude session failure", "RATE_LIMIT"),
    ("Claude session failure", "PROVIDER"),
    ("No answer", "GITHUB"),
)
# The jobs that wait for others, whatever became of them, by the file of their workflow (`file_of`) and by name, and the
# step with which each refuses to go on without one. Failed there and nowhere else, it failed for the others and not for
# the commit.
# test_ci_job_retry.py holds this table to the workflows.
ADMITTED = "Require the jobs of this run, and the proof of this commit"
AGGREGATES = {
    ("pipeline.yml", "merge"): "Require the test jobs of this run",
    ("pipeline.yml", "admission"): ADMITTED,
    ("pipeline-after-merge.yml", "pipeline / admission"): ADMITTED,
}
# The jobs whose session may write in the repository, by file and by name, and the step of that session. The same test
# holds it to the workflows.
ACTS = {("claude.yml", "claude"): "Answer the request"}
# What is said of a run, by the cause for which it starts again, and the jobs that have this cause.
CAUSES = {
    "machine": ("GitHub gave a job no machine", "queued"),
    "loss": ("GitHub lost a job", "lost"),
    "outage": ("GitHub lost a job again", "lost"),
    "silence": ("a job got no answer", "unanswered"),
}
# The causes that may last: the run waits before it starts again.
WAITS = ("outage", "silence")
NO_MORE = "GitHub runs it again no more, a person starts a new run"
# How a job ends that is not to be done again.
# source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run, `conclusion`
PASSED = ("success", "neutral", "skipped")
# "You can re-run a workflow run [...] up to 30 days after its initial run." "A workflow run can be re-run a maximum of
# 50 times. This limit includes both full re-runs and re-runs of a subset of jobs."
# source: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
REOPENED = timedelta(days=30)
RERUNS = 50
# How long GitHub has to list the jobs of a run as they ended, from the end of the run and once more from that of its
# wait. An hour is far more than it takes: a job is started without the others, or a person asked, only when the list is
# not to come.
# source: five seconds at most for each of the six runs of ai-architect-mcp-spec that were watched as they ended on 25
# December 2026 (ADR-0061, point 8)
LISTED = timedelta(hours=1)
# What is said of a run that GitHub does not give as it ended, by what is done for it, with the attempt that ended.
OLDER = {
    "leave": "GitHub has it no more",
    "hold": "GitHub still gives it as it was before the end of attempt {}: the next sweep reads it again",
    "person": "GitHub never gave the end of attempt {}: a person looks at it",
}
# What is said of a run whose jobs GitHub does not list so, with the number of its attempt: while it has time to, and
# when that is over and none of those that it lists starts again.
NOT_YET = "GitHub does not list the jobs of attempt {} as they ended yet: the next sweep looks at it again"
NEVER = f"GitHub did not list the jobs of attempt {{}} as they ended within {LISTED}: a person looks at it"
# source: one page of the API takes under two seconds (sweep of 23 December 2026); this finds a call that hangs.
CALL_SECONDS = 60
# The jobs of the last attempt of a run, each with what is written on it, asked for when they are needed.
Jobs = Callable[[], list[tuple[Record, Notes]]]


def gh_api(arguments: list[str]) -> str:
    command = ["gh", "api", *arguments]
    # Bytes: a log holds a CR alone, which Python takes for the end of a line of a text.
    done = subprocess.run(command, capture_output=True, check=True, timeout=CALL_SECONDS)
    return done.stdout.decode("utf-8", errors="replace")


def entry_of(run: Record, job: Record, notes: Notes) -> str:
    """Whether GitHub lists the job as it ended and says why it ended so: "judge" then, for what it came to is asked
    next, and "unsettled" when it does not."""
    return decide(
        "job_retry",
        "entry",
        of_another=job["run_attempt"] != run["run_attempt"],
        without_end=None in (job["conclusion"], job["completed_at"]),
        passed=job["conclusion"] in PASSED,
        # One that never came to the queue has no such number.
        was_queued=job["runner_id"] is not None,
        without_word=lambda: not notes.tell_why(),
    )


def listing_of(run: Record, jobs: Jobs) -> dict[str, Fact]:
    """What the table asks of the jobs together: whether each is listed as it ended, and one that did not pass is among
    them."""
    return {
        "some_unpassed": lambda: any(job["conclusion"] not in PASSED for job, _ in jobs()),
        "some_unsettled": lambda: any(entry_of(run, job, notes) == "unsettled" for job, notes in jobs()),
    }


def lost(job: Record, notes: Notes, ours: bool) -> bool:
    """True when the failure of the job is that of its machine, or of a service that did not answer."""
    failed = job["failed"]
    fault = decide(
        "job_retry",
        "fault",
        has_failed_step=bool(failed),
        of_this_repository=ours,
        first_asked=bool(failed) and asks(failed[0]),
        service_silent=notes.no_service,
        machine_lost=lambda: notes.begin(LOST),
    )
    return fault == "theirs"


def begun(job: Record) -> bool:
    """True when the job may have done what a second attempt would do again."""
    session = ACTS.get((job["file"], job["name"]))
    # GitHub can say nothing of the steps of a job that it lost: then nobody knows where it stopped.
    reached = not job["reached"] or session in job["reached"]
    return decide("job_retry", "work", may_write=session is not None, was_reached=reached) == "begun"


def kind_of(job: Record, notes: Notes, ours: bool) -> str:
    """What the table says one job of the last attempt came to, which is listed as it ended."""
    return decide(
        "job_retry",
        "job",
        passed=job["conclusion"] in PASSED,
        failed=job["conclusion"] == "failure",
        only_waited=job["failed"] == [AGGREGATES.get((job["file"], job["name"]))],
        cancelled=job["conclusion"] == "cancelled",
        has_no_runner=not job["runner_id"],
        has_no_step=job["steps"] == 0,
        # A job that a person or a newer commit cancelled in the queue ran on no machine either: the annotation tells.
        no_machine=lambda: notes.begin(NO_MACHINE),
        was_lost=lambda: lost(job, notes, ours),
        says_unreached=lambda: notes.says(*UNREACHED),
        work_begun=begun(job),
    )


class Again(NamedTuple):
    """Why a run starts again, and what is asked for it."""

    cause: str
    # The jobs that have this cause, the one that has waited longest first.
    jobs: list[Record]
    # Whether one request starts them all, and no other job.
    together: bool


def again_of(repo: str, run: Record, jobs: Jobs) -> Again:
    """Why this run starts again, whose jobs ended so."""
    ours = of_this(repo, run)
    entries = [(entry_of(run, job, notes), job, notes) for job, notes in jobs()]
    kinds = [(kind_of(job, notes, ours) if entry == "judge" else entry, job) for entry, job, notes in entries]
    some = {kind for kind, _ in kinds}
    cause = decide(
        "job_retry",
        "cause",
        of_main=of_main(repo, run),
        ran_again=run["run_attempt"] > 1,
        ended_cancelled=run["conclusion"] == "cancelled",
        some_halted="halted" in some,
        some_queued="queued" in some,
        some_lost="lost" in some,
        some_unanswered="unanswered" in some,
        **listing_of(run, jobs),
    )
    wanted = CAUSES[cause][1] if cause in CAUSES else None
    first = sorted((job for kind, job in kinds if kind == wanted), key=lambda job: moment(job["completed_at"]))
    others = some - {"done", "waited", wanted}
    asked = decide("job_retry", "request", several=len(first) > 1, some_other=bool(others))
    return Again(cause, first, asked == "all_failed")


def start(gh: Gh, repo: str, run: Record, again: Again) -> str:
    """Start these jobs again. The request for the failed jobs starts every one, that for a job those that depend on it
    too."""
    jobs, together = again.jobs, again.together
    asked = f"runs/{run['id']}/rerun-failed-jobs" if together else f"jobs/{jobs[0]['id']}/rerun"
    gh([f"repos/{repo}/actions/{asked}", "--method", "POST"])
    left = 0 if together else len(jobs) - 1
    return f"attempt {run['run_attempt'] + 1} started" + (f", {left} more after it" if left else "")


class Sweep(NamedTuple):
    """When this sweep began, from when it looks at what ended, and the runs that it reads by their number: the attempt
    of each that ended."""

    now: datetime
    last: datetime
    numbers: dict[int, int]


class Step(NamedTuple):
    """What is done for a run, the word of the table; what is said of it, if anything; and its attempt that ended."""

    turn: str
    said: str | None
    attempt: int


class Times(NamedTuple):
    """When a run was created, when it ended, and when its wait ends, which is as long as it lasted."""

    created: datetime
    ended: datetime
    wait_end: datetime


def new_to(of: Sweep, run: Record, at: Times) -> dict[str, bool]:
    """Which of its times are new to this sweep: without one, another sweep has dealt with the run or will."""
    # GitHub gives its times to the second: a run that ended in the second the last sweep began may have been too late
    # for it. One it started again is no failure now, so nothing is started twice. The end of a wait is computed, and
    # that sweep saw the one of its own second.
    return {
        "ended_since": of.last <= at.ended,
        "by_number": run["id"] in of.numbers,
        "wait_ended_since": of.last < at.wait_end <= of.now,
    }


def too_old(run: Record, at: datetime) -> bool:
    """True when GitHub runs it again no more at that moment, for its age."""
    return at >= moment(run.get("created_at")) + REOPENED


def retry(gh: Gh, repo: str, run: Record, of: Sweep) -> Step:
    """Start one failed run again, or say when it starts, or for what it waits, or that a person has to. Nothing is
    said when nothing is to do."""
    created, ended, attempt = moment(run.get("created_at")), moment(run.get("updated_at")), run["run_attempt"]
    at = Times(created, ended, ended + (ended - created))
    new, wait_over = new_to(of, run, at), at.wait_end <= of.now
    jobs, interest = cache(lambda: listed_jobs(gh, repo, run)), cache(lambda: interest_in(gh, repo, run))
    listed = decide(
        "job_retry",
        "listed",
        **new,
        **listing_of(run, jobs),
        awaited=lambda: interest().word != "unwanted",
        time_is_over=(at.wait_end if wait_over else ended) + LISTED <= of.now,
    )
    if listed != "judge":
        return Step(listed, f"run {run['id']}: {NOT_YET.format(attempt)}" if listed == "hold" else None, attempt)
    again = cache(lambda: again_of(repo, run, jobs))
    turn = decide(
        "job_retry",
        "turn",
        **new,
        has_cause=lambda: again().cause in CAUSES,
        unlisted=lambda: again().cause == "unlisted",
        waits=lambda: again().cause in WAITS,
        awaited=lambda: interest().word != "unwanted",
        wait_over=wait_over,
        closed=lambda: attempt > RERUNS or too_old(run, max(at.wait_end, of.now) if again().cause in WAITS else of.now),
        held=lambda: interest().word == "held",
    )
    if turn == "leave":
        return Step(turn, None, attempt)
    if again().cause == "unlisted":
        return Step(turn, f"run {run['id']}: {NEVER.format(attempt)}", attempt)
    said = {
        "person": lambda: NO_MORE,
        "wait": lambda: f"runs again after {written(at.wait_end)}",
        "hold": lambda: waits_for(interest().waits_for),
    }
    step = said.get(turn, lambda: start(gh, repo, run, again()))()
    return Step(turn, f"run {run['id']}: {CAUSES[again().cause][0]}: {step}", attempt)


def waits_for(others: list[int]) -> str:
    named = ", ".join(f"run {number}" for number in others)
    return f"waits for the end of {named}, which may be of the same pull request"


def read_again(gh: Gh, repo: str, number: int, of: Sweep) -> Step:
    """What is done for a run that this sweep reads by its number. GitHub can still give it as it was before its end:
    under way, or at an attempt before that one."""
    run, attempt = numbered(gh, repo, number), of.numbers[number]
    word = decide(
        "job_retry",
        "given",
        is_gone=run is None,
        before_its_end=lambda: (run["run_attempt"], run["status"] == "completed") < (attempt, True),
        too_old=lambda: too_old(run, of.now),
    )
    if word != "judge":
        return Step(word, f"run {number}: {OLDER[word].format(attempt)}", attempt)
    return retry(gh, repo, run, of) if ended_badly(run) else Step("leave", None, attempt)


def sweep(gh: Gh, repo: str, now: datetime, ended: tuple[int, int] | None = None) -> Iterator[tuple[bool, str]]:
    """What was done for each run, and whether it could be: a run GitHub refuses to answer for, or answers in a form
    this program cannot read, stops no other one. It is named, and the sweep fails. A run that is held is no failure.
    The last line leaves both to the next sweep, and says so when there is none: a sweep without that line is one whose
    word was lost. `ended` is the number and the attempt of the run whose end started this sweep."""
    last, left = last_sweep(gh, repo) or LastSweep(now - REOPENED, {}), {}
    of = Sweep(now, last.began, dict(last.left))
    if ended:
        # A run that is left to this sweep can end again, and that end start it.
        of.numbers[ended[0]] = max(ended[1], last.left.get(*ended))
    # One that ended since the last sweep, and that GitHub runs again no more, is named to a person.
    runs = {run["id"]: run for run in failed_runs(gh, repo, last.began - REOPENED, now)}
    for identity in sorted({*runs, *of.numbers}):
        try:
            by_number = identity in of.numbers
            step = read_again(gh, repo, identity, of) if by_number else retry(gh, repo, runs[identity], of)
        except Exception as error:  # any: one kind left out would stop every later sweep at the same run
            # The words of a RunsError are this program's own. Those of another can be GitHub's, and a line of the log
            # can be a command.
            why = error if isinstance(error, reviews.RunsError) else type(error).__name__
            left[identity] = of.numbers.get(identity) or runs[identity]["run_attempt"]
            yield False, f"::error title=Job retry::run {identity}: {why}"
        else:
            if step.turn == "hold":
                left[identity] = step.attempt
            if step.said:
                yield True, step.said
    told = leaves(left)
    yield bool(told), told or f"::error title=Job retry::{len(left)} runs wait, and one line cannot name them"


def main() -> int:
    """0 when every run was dealt with. After a 1, the next sweep reads again each one that was not."""
    dealt, env = True, os.environ
    repo, number = env["GH_REPO"], env["ENDED_RUN"]
    ended = (int(number), int(env["ENDED_ATTEMPT"])) if number else None
    for done, line in sweep(gh_api, repo, datetime.now(timezone.utc), ended):
        print(line, flush=True)
        dealt = dealt and done
    return 0 if dealt else 1


if __name__ == "__main__":
    sys.exit(main())

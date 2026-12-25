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
  itself. The job says it in one fixed word (scripts/ci_session_failure.py, scripts/ci_github.py, UNREACHED). In the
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

GitHub gives the end of a run and its jobs in two answers, and the second can be the older one: it has no job, some
without an end, or those of the attempt before. Nothing is decided on such a list. The run is held, and the next sweep
looks at it again. A few runs never have another list, so GitHub has an hour for it (LISTED). Then the log says that a
person looks at the run.

Who starts it (job-retry.yml): the completion of each run, and a schedule for the waits that end while nothing runs. The
schedule alone is not enough: asked for every two hours, GitHub gave one every 7.7 hours in the median. Which runs a
sweep looks into is in scripts/ci_ended_runs.py.

What a job came to, why a run starts again, whether somebody waits for it, whether its jobs can be judged, when it
starts, and what is asked for it are proved decisions (rattle/job_retry, ADR-0064): this program reads the facts, and
the answers from their table.

Ported from architect-os (docs/design/journal/426.md and 445.md there), and from the same program of
ai-architect-mcp-spec (docs/design/work-follows-its-input.md there), which keeps a job that failed for the others apart
from one that failed.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#re-run-failed-jobs-from-a-workflow-run
https://docs.github.com/en/rest/actions/workflow-runs#re-run-a-job-from-a-workflow-run
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from collections.abc import Callable, Iterator
from datetime import datetime, timedelta, timezone
from functools import cache
from pathlib import Path
from typing import NamedTuple

import ci_review_runs as reviews
from ci_decisions import decide
from ci_ended_runs import (
    LOOKS_BACK,
    PER_PAGE,
    as_it_ended,
    ended_badly,
    failed_runs,
    last_sweep,
    moment,
    notes_of,
    written,
)
from ci_github import no_service
from ci_job_log import NOT_PULLED, last_words
from ci_review_runs import Gh, Record, rows
from ci_run_awaited import file_of, interest_in, of_main, of_this

WORKFLOWS = Path(__file__).resolve().parents[1] / ".github/workflows"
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
# The step GitHub adds to a job before the others: it takes the actions from their repositories.
SET_UP = "Set up job"
# And the one it adds for an action that runs in a container, read on the run 45462430211 of this repository: "Pull
# ghcr.io/ossf/scorecard-action:v2.6.0".
PULL = re.compile(r"Pull \S+")
# The titles and the words by which a job says that it got no answer: a session, a limit of the account and an overload
# or an error of the model's API (scripts/ci_session_failure.py); a program, that GitHub was silent (SILENCE of
# scripts/ci_github.py). Every other word needs a person.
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
# wait. source: the period of the schedule of job-retry.yml, so that a sweep comes after the first look. On 25 December
# 2026 six runs of ai-architect-mcp-spec were watched as they ended, and each had its list within five seconds.
LISTED = timedelta(hours=1)
# What is said of a run whose jobs GitHub does not list so, by what is done for it, with the number of its attempt.
UNLISTED = {
    "hold": "GitHub does not list the jobs of attempt {} as they ended yet: the next sweep looks at it again",
    "person": f"GitHub did not list the jobs of attempt {{}} as they ended within {LISTED}: a person looks at it",
}
# What `gh` writes when GitHub has a log no more.
# source: job 105359430004 of this repository, read on 24 December 2026: "gh: Server Error (HTTP 410)"
GONE = re.compile(rb"HTTP 4(?:04|10)\b")
# source: one page of the API takes under two seconds (sweep of 23 December 2026); this finds a call that hangs.
CALL_SECONDS = 60


def gh_api(arguments: list[str]) -> str:
    command = ["gh", "api", *arguments]
    # Bytes: a log holds a CR alone, which Python takes for the end of a line of a text.
    done = subprocess.run(command, capture_output=True, check=True, timeout=CALL_SECONDS)
    return done.stdout.decode("utf-8", errors="replace")


def jobs_of(gh: Gh, repo: str, run: Record, attempts: str) -> list[Record]:
    """The jobs of the run: of its last attempt ("latest"), or of every one ("all"). Each has the file of its workflow,
    which GitHub says of the run alone."""
    # `steps` is optional in the answer of GitHub: a job without them has none that failed.
    # source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run, response schema
    fields = "id, name, run_attempt, conclusion, runner_id, completed_at, steps: (.steps | length)"
    fields += ', failed: [.steps[]? | select(.conclusion == "failure") | .name]'
    # When a machine is lost, the step it was at stays `in_progress` and the later ones `pending`, read on the run
    # 51539066578 of architect-os.
    fields += ', reached: [.steps[]? | select(.status != "pending" and .conclusion != "skipped") | .name]'
    fields += ', ran: [.steps[]? | select(.started_at != null and .conclusion != "skipped")'
    fields += " | {conclusion, started_at, completed_at}]"
    endpoint = f"repos/{repo}/actions/runs/{run['id']}/jobs?filter={attempts}&per_page={PER_PAGE}"
    found = rows(gh([endpoint, "--paginate", "--jq", f".jobs[] | {{{fields}}}"]))
    if any(type(job.get("id")) is not int for job in found):
        raise reviews.RunsError("a job without its number")
    # A job that no machine ran has the number 0, and its copy none: 159279558257 and 159296886824 of this repository.
    return [{**job, "file": file_of(run), "runner_id": job["runner_id"] or 0} for job in found]


def log_of(gh: Gh, repo: str, job: Record) -> str | None:
    """The log of the job, None when GitHub has it no more: it answers 410 for one that is past its time (job
    105359430004 of this repository, of September 2026), and 404 for one that it lost (149208933733 of architect-os)."""
    try:
        return gh([f"repos/{repo}/actions/jobs/{job['id']}/logs"])
    except subprocess.CalledProcessError as error:
        if GONE.search(error.stderr):
            return None
        raise


@cache
def asking_steps() -> frozenset[str]:
    """The names of the steps that only ask a service for something: those of the actions of GitHub, in the workflows of
    this checkout. None of them reads what the commit does, and each asks again by itself before it fails."""
    names = set()
    for path in WORKFLOWS.glob("*.yml"):
        for step in re.finditer(r"^( +)- (.*\n(?:\1  .*\n|\n)*)", path.read_text(encoding="utf-8"), re.MULTILINE):
            lines = step[2].replace(f"\n{step[1]}  ", "\n").splitlines()
            action = next((line for line in lines if line.startswith("uses: actions/")), None)
            if action is not None:
                named = next((line for line in lines if line.startswith("name: ")), None)
                # GitHub calls a step without a name by its action.
                names.add(named.removeprefix("name: ") if named else f"Run {action.split()[1]}")
    return frozenset(names)


def asks(step: str) -> bool:
    """True for a step that only asks, for the end of one, and for what GitHub adds before the steps of a job."""
    return step == SET_UP or PULL.fullmatch(step) is not None or step.removeprefix("Post ") in asking_steps()


class Notes:
    """The annotations of one job of the last attempt, read once and only when they are asked for.

    An attempt lists the jobs it did not run too, each a copy with another id, the end, the machine and the steps of the
    original and none of its annotations (run 51194495549 of architect-os, attempts 1 and 2, read on 24 December 2026).
    The original has them.
    """

    SAME = ("name", "completed_at", "conclusion", "runner_id", "steps")

    def __init__(self, gh: Gh, repo: str, job: Record, earlier: Callable[[], list[Record]]) -> None:
        self.gh, self.repo, self.earlier = gh, repo, earlier
        # The one that has the annotations, once they are read.
        self.job = job
        self.found: list[Record] | None = None

    def all(self) -> list[Record]:
        if self.found is None:
            job = self.job
            self.found = notes_of(self.gh, self.repo, job)
            for one in () if self.found else self.earlier():
                if one["id"] != job["id"] and all(one[key] == job[key] for key in self.SAME):
                    self.job, self.found = one, notes_of(self.gh, self.repo, one)
                    if self.found:
                        break
        return self.found

    def begin(self, start: str | tuple[str, ...]) -> bool:
        """True when GitHub wrote on the job a line that begins so."""
        return any(str(note.get("message")).startswith(start) for note in self.all())

    def no_service(self) -> bool:
        """True when the first step that failed wrote, at its last attempt, that a service did not answer it. A step
        that went on wrote so too, and the job has the lines of both: its log tells whose they are, and is read when one
        of them says so, or that docker failed, which says why in the log alone. The lines of that attempt are one text,
        and one that was refused in it is no silence for the others."""
        said = [str(note.get("message")) for note in self.all()]
        if not any(no_service(one) or one.startswith(NOT_PULLED) for one in said):
            return False
        words = last_words(self.all(), self.job["ran"], log_of(self.gh, self.repo, self.job))
        return no_service("\n".join(words))

    def says(self, *words: tuple[str, str]) -> bool:
        """True when the job wrote one of these words, under its title, in any of its steps: each that writes one fails
        (test_ci_no_answer_of_a_step.py)."""
        return any((note.get("title"), note.get("message")) in words for note in self.all())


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
    """What the table says one job of the last attempt came to."""
    return decide(
        "job_retry",
        "job",
        passed=job["conclusion"] in PASSED,
        failed=job["conclusion"] == "failure",
        only_waited=job["failed"] == [AGGREGATES.get((job["file"], job["name"]))],
        cancelled=job["conclusion"] == "cancelled",
        has_no_runner=job["runner_id"] == 0,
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


def again_of(gh: Gh, repo: str, run: Record, found: list[Record]) -> Again:
    """Why this run starts again, whose jobs ended so."""
    earlier = cache(lambda: jobs_of(gh, repo, run, "all") if run["run_attempt"] > 1 else [])
    ours = of_this(repo, run)
    kinds = [(kind_of(job, Notes(gh, repo, job, earlier), ours), job) for job in found]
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
    )
    wanted = CAUSES[cause][1] if cause in CAUSES else None
    jobs = sorted((job for kind, job in kinds if kind == wanted), key=lambda job: moment(job["completed_at"]))
    others = some - {"done", "waited", wanted}
    asked = decide("job_retry", "request", several=len(jobs) > 1, some_other=bool(others))
    return Again(cause, jobs, asked == "all_failed")


def start(gh: Gh, repo: str, run: Record, again: Again) -> str:
    """Start these jobs again. The request for the failed jobs starts every one, that for a job those that depend on it
    too."""
    jobs, together = again.jobs, again.together
    asked = f"runs/{run['id']}/rerun-failed-jobs" if together else f"jobs/{jobs[0]['id']}/rerun"
    gh([f"repos/{repo}/actions/{asked}", "--method", "POST"])
    left = 0 if together else len(jobs) - 1
    return f"attempt {run['run_attempt'] + 1} started" + (f", {left} more after it" if left else "")


class Sweep(NamedTuple):
    """When this sweep began, from when it looks at what ended, and the number of the run whose end started it: None
    for one of the schedule."""

    now: datetime
    last: datetime
    woken_by: int | None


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
        "woke_this": run["id"] == of.woken_by,
        "wait_ended_since": of.last < at.wait_end <= of.now,
    }


def closed(run: Record, created: datetime, at: datetime) -> bool:
    """True when GitHub will not run this run again at that moment."""
    return at >= created + REOPENED or run["run_attempt"] > RERUNS


def retry(gh: Gh, repo: str, run: Record, of: Sweep) -> tuple[str, str | None]:
    """Start one failed run again, or say when it starts, or for what it waits, or that a person has to: the word of the
    table, and what is said of it. Nothing is, when nothing is to do."""
    created, ended = moment(run.get("created_at")), moment(run.get("updated_at"))
    at = Times(created, ended, ended + (ended - created))
    new, wait_over = new_to(of, run, at), at.wait_end <= of.now
    jobs, interest = cache(lambda: jobs_of(gh, repo, run, "latest")), cache(lambda: interest_in(gh, repo, run))
    listed = decide(
        "job_retry",
        "listed",
        **new,
        some_unpassed=lambda: any(job["conclusion"] not in PASSED for job in jobs()),
        some_of_another=lambda: any(job["run_attempt"] != run["run_attempt"] for job in jobs()),
        some_without_end=lambda: any(None in (job["conclusion"], job["completed_at"]) for job in jobs()),
        awaited=lambda: interest().word != "unwanted",
        time_is_over=(at.wait_end if wait_over else ended) + LISTED <= of.now,
    )
    if listed != "judge":
        told = UNLISTED.get(listed)
        return listed, told and f"run {run['id']}: {told.format(run['run_attempt'])}"
    again = cache(lambda: again_of(gh, repo, run, jobs()))
    turn = decide(
        "job_retry",
        "turn",
        **new,
        has_cause=lambda: again().cause != "none",
        waits=lambda: again().cause in WAITS,
        awaited=lambda: interest().word != "unwanted",
        wait_over=wait_over,
        closed=lambda: closed(run, created, at.wait_end if again().cause in WAITS else of.now),
        held=lambda: interest().word == "held",
    )
    if turn == "leave":
        return turn, None
    said = {
        "person": lambda: NO_MORE,
        "wait": lambda: f"runs again after {written(at.wait_end)}",
        "hold": lambda: waits_for(interest().waits_for),
    }
    step = said.get(turn, lambda: start(gh, repo, run, again()))()
    return turn, f"run {run['id']}: {CAUSES[again().cause][0]}: {step}"


def waits_for(others: list[int]) -> str:
    named = ", ".join(f"run {number}" for number in others)
    return f"waits for the end of {named}, which may be of the same pull request"


def sweep(gh: Gh, repo: str, now: datetime, ended: tuple[int, int] | None = None) -> Iterator[tuple[bool, str]]:
    """What was done for each run, and whether it could be: a run GitHub refuses to answer for, or answers in a form
    this program cannot read, stops no other one. It is named, and the sweep fails, so the next one looks again at all
    that ended since the last that succeeded. A run that is held is no failure, and the next sweep looks back to its
    end. The last line says from when it looks, whether a run is held or not: a sweep without it is one whose word was
    lost. `ended` is the number and the attempt of the run whose end started this sweep."""
    since, number = now - REOPENED, ended[0] if ended else None
    of, held = Sweep(now, last_sweep(gh, repo) or since, number), []
    runs = {run["id"]: run for run in failed_runs(gh, repo, since, now)}
    for identity in sorted({*runs, *([number] if ended else [])}):
        try:
            run = as_it_ended(gh, repo, *ended) if identity == number else runs[identity]
            turn, done = retry(gh, repo, run, of) if ended_badly(run) else ("leave", None)
        except Exception as error:  # any: one kind left out would stop every later sweep at the same run
            # The words of a RunsError are this program's own. Those of another can be GitHub's, and a line of the log
            # can be a command.
            why = error if isinstance(error, reviews.RunsError) else type(error).__name__
            yield False, f"::error title=Job retry::run {identity}: {why}"
        else:
            if turn == "hold":
                held.append(moment(run["updated_at"]))
            if done:
                yield True, done
    yield True, f"::notice title={LOOKS_BACK}::{written(min([now, *held]))}"


def main() -> int:
    """0 when every run was dealt with. After a 1, the next sweep looks again at everything since the last 0."""
    dealt, env = True, os.environ
    repo, number = env["GH_REPO"], env["ENDED_RUN"]
    ended = (int(number), int(env["ENDED_ATTEMPT"])) if number else None
    for done, line in sweep(gh_api, repo, datetime.now(timezone.utc), ended):
        print(line, flush=True)
        dealt = dealt and done
    return 0 if dealt else 1


if __name__ == "__main__":
    sys.exit(main())

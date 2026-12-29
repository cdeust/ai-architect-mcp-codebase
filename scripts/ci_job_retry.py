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
why. Nothing is decided on such an answer. The run is held, and the next sweep reads it again. One with a job of a later
attempt was started again since, and is left to the end of that one. A few runs never have another list, so GitHub has
an hour for it (LISTED). Then the jobs that it lists as they ended are judged, and each that starts again starts alone:
the request for every failed one could start one of which nothing is known. When none does, the log says that a person
looks at the run.

Who starts it (job-retry.yml): the completion of each run, and a schedule for the waits that end while nothing runs. The
schedule alone is not enough: asked for every two hours, GitHub gave one every 7.7 hours in the median. What a sweep
knows of those before it is in scripts/ci_past_sweeps.py: it looks into each run that ended since, once, and into each
that one of them left, when its wait is over or at once.

GitHub can also give no answer about a run that this program can read, for a while or for good. That stops no other run,
and the sweep fails. The next ones read the run again and are no failure. After as long as GitHub starts a run again,
one more fails, a person is told, and no sweep reads the run any more.

Whether a sweep does its work, which runs it looks into, whether each and its jobs are given as they ended, what a job
came to, why a run starts again, whether somebody waits for it, when it starts, and what is asked for it are proved
decisions (rattle/job_retry, ADR-0064): this program reads the facts, and the answers from their table.
scripts/ci_ended_jobs.py reads what GitHub says of each job.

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
from datetime import datetime, timezone
from functools import cache
from typing import NamedTuple

from ci_decisions import Fact, decide
from ci_ended_jobs import Notes, asks, listed_jobs
from ci_ended_runs import ENDED, LISTED, REOPENED, Attempt, cause_of, ended_badly, failed_runs, moment, numbered
from ci_ended_runs import too_old, written
from ci_past_sweeps import End, Left, Past, Word, leaves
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
# "A workflow run can be re-run a maximum of 50 times. This limit includes both full re-runs and re-runs of a subset of
# jobs."
# source: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
RERUNS = 50
# What is said of a run that GitHub does not give as it ended, by what is done for it, with the attempt that ended.
OLDER = {
    "leave": "GitHub has it no more",
    "hold": "GitHub still gives it as it was before the end of attempt {}: the next sweep reads it again",
    "person": "GitHub never gave the end of attempt {}: a person looks at it",
}
# And of one about which GitHub gives no answer that can be read, with the time of the first sweep that had none.
REFUSED = {
    "fail": "",
    "hold": ", as for each sweep since {}: the next sweep reads it again",
    "person": ", as for each sweep since {}: a person looks at it",
}
# What is said of a run whose jobs GitHub does not list so, with the number of its attempt: while it has time to, and
# when that is over and none of those that it lists starts again.
NOT_YET = "GitHub does not list the jobs of attempt {} as they ended yet: the next sweep looks at it again"
NEVER = f"GitHub did not list the jobs of attempt {{}} as they ended within {LISTED}: a person looks at it"
# A person can start an old sweep again. It keeps its place among the runs of its file, and the next sweep reads the
# last hundred of them: it would not hear of what this one did. So one with so many after it does nothing, and says
# again what it read.
FAR = 50
OLD = f"at least {FAR} runs of job-retry.yml were made after this one: it leaves everything to the next sweep"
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
        without_original=lambda: notes.original is None,
        # One that never came to the queue has no such number.
        was_queued=lambda: notes.original["runner_id"] is not None,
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


class Woken(NamedTuple):
    """The attempt that this sweep is, and the run whose end started it, with that end. The schedule has none."""

    own: Attempt
    ended: dict[int, End]


class Step(NamedTuple):
    """What is done for a run, the word of the table; what is said of it, if anything; its attempt that ended; and when
    its wait ends or ended, if it waits or waited."""

    turn: str
    said: str | None
    attempt: int
    after: datetime | None = None


def waits_for(others: list[int]) -> str:
    named = ", ".join(f"run {number}" for number in others)
    return f"waits for the end of {named}, which may be of the same pull request"


class Sweep:
    """What this sweep looks into, from the line of the last one, what it does for each run, and its own line."""

    def __init__(self, gh: Gh, repo: str, now: datetime, last: Word | None):
        self.gh, self.repo, self.now = gh, repo, now
        # Without a line any run may have been left: all that GitHub still runs again is looked at, once.
        self.since = last.looked - LISTED if last else now - REOPENED
        self.last = last or Word(now, {}, {})
        self.word = Word(now, {}, dict(self.last.dealt))

    def looks_into(self, number: int, end: End | None) -> Left | None:
        """The attempt that ended of a run that this sweep looks into, and when its wait ended. None for any other: one
        whose wait goes on is left as it was. `end` is what GitHub says of the end of the run, if it says one."""
        left, dealt = self.last.left.get(number), self.last.dealt.get(number)
        # The end of a later attempt is a new one, whatever was left.
        if left and end and end.attempt > left.attempt:
            left = Left(end.attempt)
        look = decide(
            "job_retry",
            "look",
            was_left=left is not None,
            waits_on=bool(left and left.after and self.now < left.after),
            was_dealt_with=lambda: dealt is not None and end.attempt <= dealt.attempt,
            ended_since=lambda: self.since <= end.ended,
        )
        if look == "later":
            self.word.left[number] = left
        return (left or Left(end.attempt)) if look == "now" else None

    def takes(self, number: int, step: Step, end: End | None) -> None:
        """Leaves this run to the next sweep, or names it as dealt with. When GitHub did not say when that attempt
        ended, that was before now."""
        if step.turn in ("hold", "wait"):
            self.word.left[number] = Left(step.attempt, step.after)
        else:
            given = end is not None and end.attempt == step.attempt
            self.word.dealt[number] = End(step.attempt, end.ended if given else self.now)

    def read_again(self, number: int, known: Left) -> Step:
        """What is done for a run that this sweep reads by its number. GitHub can still give it as it was before the end
        that is known: under way, or at an attempt before that one."""
        run, attempt = numbered(self.gh, self.repo, number), known.attempt
        word = decide(
            "job_retry",
            "given",
            is_gone=run is None,
            before_its_end=lambda: (run["run_attempt"], run["status"] == ENDED) < (attempt, True),
            too_old=lambda: too_old(run, self.now),
        )
        if word != "judge":
            return Step(word, f"run {number}: {OLDER[word].format(attempt)}", attempt, known.after)
        if not ended_badly(run):
            return Step("leave", None, attempt)
        return self.retry(run, known.after if run["run_attempt"] == attempt else None)

    def refused(self, number: int, known: Left, end: End | None, error: Exception) -> tuple[bool, str]:
        """What is said of a run about which GitHub gives no answer that can be read, and whether the sweep passes. The
        first sweep that has none fails, and so does the one that tells a person in the end. Those between them leave
        the run to the next one."""
        since = known.refused or self.now
        was_refused, too_long = known.refused is not None, since + REOPENED <= self.now
        deal = decide("job_retry", "refused", was_refused=was_refused, too_long=too_long)
        if deal == "person":
            self.takes(number, Step(deal, None, known.attempt), end)
        else:
            self.word.left[number] = known._replace(refused=since)
        said = f"run {number}: {cause_of(error)}{REFUSED[deal].format(written(since))}"
        return deal == "hold", said if deal == "hold" else f"::error title=Job retry::{said}"

    def retry(self, run: Record, waited: datetime | None) -> Step:
        """Start one failed run again, or say when it starts, or for what it waits, or that a person has to. Nothing is
        said when nothing is to do. `waited` is when its wait ended, of one that a sweep left until then: GitHub has its
        time to list it from there."""
        created, ended, attempt = moment(run.get("created_at")), moment(run.get("updated_at")), run["run_attempt"]
        wait_end = ended + (ended - created)
        jobs = cache(lambda: listed_jobs(self.gh, self.repo, run))
        interest = cache(lambda: interest_in(self.gh, self.repo, run))
        listed = decide(
            "job_retry",
            "listed",
            **listing_of(run, jobs),
            started_since=lambda: any(job["run_attempt"] > attempt for job, _ in jobs()),
            awaited=lambda: interest().word != "unwanted",
            time_is_over=(waited or ended) + LISTED <= self.now,
        )
        if listed != "judge":
            said = f"run {run['id']}: {NOT_YET.format(attempt)}" if listed == "hold" else None
            return Step(listed, said, attempt, waited)
        again = cache(lambda: again_of(self.repo, run, jobs))
        starts = max(wait_end, self.now)
        turn = decide(
            "job_retry",
            "turn",
            has_cause=lambda: again().cause in CAUSES,
            unlisted=lambda: again().cause == "unlisted",
            waits=lambda: again().cause in WAITS,
            awaited=lambda: interest().word != "unwanted",
            wait_over=wait_end <= self.now,
            closed=lambda: attempt > RERUNS or too_old(run, starts if again().cause in WAITS else self.now),
            held=lambda: interest().word == "held",
        )
        if turn == "leave":
            return Step(turn, None, attempt)
        if again().cause == "unlisted":
            return Step(turn, f"run {run['id']}: {NEVER.format(attempt)}", attempt)
        said = {
            "person": lambda: NO_MORE,
            "wait": lambda: f"runs again after {written(wait_end)}",
            "hold": lambda: waits_for(interest().waits_for),
        }
        step = said.get(turn, lambda: start(self.gh, self.repo, run, again()))()
        after = wait_end if turn == "wait" else waited
        return Step(turn, f"run {run['id']}: {CAUSES[again().cause][0]}: {step}", attempt, after)


def end_of(run: Record, now: datetime) -> End:
    """The end of a run that a list gives. One without a time is looked into, and is an error of that run alone."""
    try:
        return End(run["run_attempt"], moment(run.get("updated_at")))
    except ValueError:
        return End(run["run_attempt"], now)


def sweep(gh: Gh, repo: str, now: datetime, this: Woken) -> Iterator[tuple[bool, str]]:
    """What was done for each run, and whether it could be: a run GitHub refuses to answer for, or answers in a form
    this program cannot read, stops no other one. It is named, and the first sweep that meets it fails. A run that is
    held is no failure.
    The last line leaves both to the next sweep, and names each that was dealt with."""
    # To the second, as each time that GitHub gives and a line says: a name would else leave the line a part of a second
    # before the next sweep passes its end over.
    now = now.replace(microsecond=0)
    past = Past(gh, repo, this.own, now)
    last = past.last_word()
    yield from ((True, line) for line in past.said)
    duty = decide("job_retry", "duty", has_line=last is not None, many_since=past.made_since >= FAR)
    if duty == "yields":
        yield True, OLD
        yield True, leaves(last)
        return
    of = Sweep(gh, repo, now, last)
    runs = {run["id"]: run for run in failed_runs(gh, repo, of.since, now)}
    ends = {number: end_of(run, now) for number, run in runs.items()}
    for number, end in this.ended.items():
        ends[number] = max(end, ends.get(number, end))
    # The older run comes first: where nobody knows whether two have one group, the newer one, started after it, stops
    # it, and never the other way round.
    for number in sorted({*ends, *of.last.left}):
        end = ends.get(number)
        known = of.looks_into(number, end)
        if known is None:
            continue
        try:
            by_number = number in of.last.left or number in this.ended
            step = of.read_again(number, known) if by_number else of.retry(runs[number], None)
        except Exception as error:  # any: one kind left out would stop every later sweep at the same run
            yield of.refused(number, known, end, error)
        else:
            of.takes(number, step, end)
            if step.said:
                yield True, step.said
    told = leaves(of.word)
    yield bool(told), told or f"::error title=Job retry::{len(of.word.left)} runs wait, and one line cannot name them"


def main() -> int:
    """0 when every run was dealt with, or is held. After a 1 the log names what failed, and the next sweep goes on."""
    dealt, env = True, os.environ
    repo, number, ended = env["GH_REPO"], env["ENDED_RUN"], {}
    if number:
        ended[int(number)] = End(int(env["ENDED_ATTEMPT"]), moment(env["ENDED_AT"]))
    this = Woken((int(env["RUN_ID"]), int(env["RUN_ATTEMPT"])), ended)
    for done, line in sweep(gh_api, repo, datetime.now(timezone.utc), this):
        print(line, flush=True)
        dealt = dealt and done
    return 0 if dealt else 1


if __name__ == "__main__":
    sys.exit(main())

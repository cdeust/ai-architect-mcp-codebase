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

Who starts it (job-retry.yml): the completion of each run, and a schedule for the waits that end while nothing runs. The
schedule alone is not enough: asked for every two hours, GitHub gave one every 7.7 hours in the median. What it reads
stays small whatever the history: a run is looked into when it ended, and when its wait ends, each once, between the
last sweep that succeeded and this one. One that waits for the end of another run is looked into by every sweep until
then: the sweep that leaves it writes on its own job how far back the next one looks (LOOKS_BACK).

What a job came to, why a run starts again, whether somebody waits for it, when, and what is asked for it are proved
decisions (rattle/job_retry, ADR-0064): this program reads the facts, and the answers from their table.

Ported from architect-os (docs/design/journal/426.md and 445.md there), and from the same program of
ai-architect-mcp-spec (docs/design/work-follows-its-input.md there), which keeps a job that failed for the others apart
from one that failed.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
https://docs.github.com/en/rest/actions/workflow-runs#re-run-failed-jobs-from-a-workflow-run
https://docs.github.com/en/rest/actions/workflow-runs#re-run-a-job-from-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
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
from typing import Any, NamedTuple

import ci_review_runs as reviews
from ci_decisions import decide
from ci_github import no_service
from ci_job_log import NOT_PULLED, last_words
from ci_review_runs import Gh, Record, rows
from ci_run_awaited import PULL_REQUEST, file_of, interest_in, of_this

WORKFLOWS = Path(__file__).resolve().parents[1] / ".github/workflows"
SELF = "job-retry.yml"
MAIN = reviews.MAIN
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
# The title of the annotation by which a sweep tells the next one from when to look at what ended.
LOOKS_BACK = "Next sweep looks back to"
# What starts this program on the default branch. A pull request can add an event of its own to the file, from a branch
# it names `main`: its run has the name and the branch of a sweep, and says what its author wants.
OWN_EVENTS = ("schedule", "workflow_run")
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
# What `gh` writes when GitHub has a log no more.
# source: job 105359430004 of this repository, read on 24 December 2026: "gh: Server Error (HTTP 410)"
GONE = re.compile(rb"HTTP 4(?:04|10)\b")
# source: GitHub REST per_page maximum.
PER_PAGE = 100
# source: one page of the API takes under two seconds (sweep of 23 December 2026); this finds a call that hangs.
CALL_SECONDS = 60


def gh_api(arguments: list[str]) -> str:
    command = ["gh", "api", *arguments]
    # Bytes: a log holds a CR alone, which Python takes for the end of a line of a text.
    done = subprocess.run(command, capture_output=True, check=True, timeout=CALL_SECONDS)
    return done.stdout.decode("utf-8", errors="replace")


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
    fields = "id, path, event, conclusion, run_attempt, created_at, updated_at, display_title, head_branch, head_sha"
    fields += ", head_repository: .head_repository.full_name, referenced_workflows"
    found = rows(gh([f"{query}&per_page={PER_PAGE}", "--paginate", "--jq", f".workflow_runs[] | {{{fields}}}"]))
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


def last_sweep(gh: Gh, repo: str) -> datetime | None:
    """From when this sweep looks at what ended: the beginning of the last one that succeeded, or the first end of the
    runs that it left waiting for another one, when that is before."""
    fields = "id, created_at, event, head_branch, head_repository: .head_repository.full_name"
    asked = [f"{SELF}/runs?branch={MAIN}&event={event}&status=success&per_page=1" for event in OWN_EVENTS]
    given = [[f"repos/{repo}/actions/workflows/{one}", "--jq", f".workflow_runs[] | {{{fields}}}"] for one in asked]
    found = [run for one in given for run in rows(gh(one)) if of_main(repo, run) and run["event"] in OWN_EVENTS]
    if not found:
        return None
    run = max(found, key=lambda one: one["id"])
    jobs = f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page={PER_PAGE}"
    notes = [note for job in rows(gh([jobs, "--jq", ".jobs[] | {id}"])) for note in notes_of(gh, repo, job)]
    told = [note["message"] for note in notes if note["title"] == LOOKS_BACK]
    return min(map(moment, [run["created_at"], *told]))


def jobs_of(gh: Gh, repo: str, run: Record, attempts: str) -> list[Record]:
    """The jobs of the run: of its last attempt ("latest"), or of every one ("all"). Each has the file of its workflow,
    which GitHub says of the run alone."""
    # `steps` is optional in the answer of GitHub: a job without them has none that failed.
    # source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run, response schema
    fields = "id, name, conclusion, runner_id, completed_at, steps: (.steps | length)"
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


def notes_of(gh: Gh, repo: str, job: Record) -> list[Record]:
    fields = "{title, message, path, start_line}"
    return rows(gh([f"repos/{repo}/check-runs/{job['id']}/annotations", "--jq", f".[] | {fields}"]))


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


def again_of(gh: Gh, repo: str, run: Record) -> Again:
    earlier = cache(lambda: jobs_of(gh, repo, run, "all") if run["run_attempt"] > 1 else [])
    found = jobs_of(gh, repo, run, "latest")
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


def of_main(repo: str, run: Record) -> bool:
    """True for a run of the files of the default branch. The branch of a run is a name: a pull request from the `main`
    of a fork has it too, and runs the files of its author."""
    return of_this(repo, run) and run.get("head_branch") == MAIN and run.get("event") != PULL_REQUEST


def start(gh: Gh, repo: str, run: Record, again: Again) -> str:
    """Start these jobs again. The request for the failed jobs starts every one, that for a job those that depend on it
    too."""
    jobs, together = again.jobs, again.together
    asked = f"runs/{run['id']}/rerun-failed-jobs" if together else f"jobs/{jobs[0]['id']}/rerun"
    gh([f"repos/{repo}/actions/{asked}", "--method", "POST"])
    left = 0 if together else len(jobs) - 1
    return f"attempt {run['run_attempt'] + 1} started" + (f", {left} more after it" if left else "")


def retry(gh: Gh, repo: str, run: Record, last: datetime, now: datetime) -> tuple[str, str | None]:
    """Start one failed run again, or say when it starts, or for which run it waits, or that a person has to: the word
    of the table, and what is said of it. Nothing is, when nothing is to do."""
    created, ended = moment(run.get("created_at")), moment(run.get("updated_at"))
    wait_end = ended + (ended - created)
    again, interest = cache(lambda: again_of(gh, repo, run)), cache(lambda: interest_in(gh, repo, run))

    def closed() -> bool:
        """True when GitHub will not run this run again at the moment it would start."""
        at = wait_end if again().cause in WAITS else now
        return at >= created + REOPENED or run["run_attempt"] > RERUNS

    turn = decide(
        "job_retry",
        "turn",
        # GitHub gives its times to the second: a run that ended in the second the last sweep began may have been too
        # late for it. One it started again is no failure now, so nothing is started twice. The end of a wait is
        # computed, and that sweep saw the one of its own second.
        ended_since=last <= ended,
        wait_ended_since=last < wait_end <= now,
        has_cause=lambda: again().cause != "none",
        waits=lambda: again().cause in WAITS,
        awaited=lambda: interest().word != "unwanted",
        wait_over=wait_end <= now,
        closed=closed,
        held=lambda: interest().word == "held",
    )
    if turn == "leave":
        return turn, None
    said = {
        "person": lambda: NO_MORE,
        "wait": lambda: f"runs again after {written(wait_end)}",
        "hold": lambda: waits_for(interest().waits_for),
    }
    step = said.get(turn, lambda: start(gh, repo, run, again()))()
    return turn, f"run {run['id']}: {CAUSES[again().cause][0]}: {step}"


def waits_for(others: list[int]) -> str:
    named = ", ".join(f"run {number}" for number in others)
    return f"waits for the end of {named}, which may be of the same pull request"


def sweep(gh: Gh, repo: str, now: datetime) -> Iterator[tuple[bool, str]]:
    """What was done for each run, and whether it could be: a run GitHub refuses to answer for, or answers in a form
    this program cannot read, stops no other one. It is named, and the sweep fails, so the next one reads it again. A
    run that waits for another one is no failure, and the next sweep looks back to its end."""
    since = now - REOPENED
    last, held = last_sweep(gh, repo) or since, []
    for run in failed_runs(gh, repo, since, now):
        try:
            turn, done = retry(gh, repo, run, last, now)
        except Exception as error:  # any: one kind left out would stop every later sweep at the same run
            yield False, f"::error title=Job retry::run {run['id']}: {type(error).__name__}"
        else:
            if turn == "hold":
                held.append(moment(run["updated_at"]))
            if done:
                yield True, done
    if held:
        yield True, f"::notice title={LOOKS_BACK}::{written(min(held))}"


def main() -> int:
    """0 when every run was dealt with. After a 1, the next sweep looks again at everything since the last 0."""
    dealt = True
    for done, line in sweep(gh_api, os.environ["GH_REPO"], datetime.now(timezone.utc)):
        print(line, flush=True)
        dealt = dealt and done
    return 0 if dealt else 1


if __name__ == "__main__":
    sys.exit(main())

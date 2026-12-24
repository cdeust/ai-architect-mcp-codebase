#!/usr/bin/env python3
"""Run again the jobs that stopped for want of a machine or of an answer, and not for what they judge (ADR-0061).

A job that failed for what it judged is never started again. Three others are, and each waited for a person before:

- GitHub had no machine for it. It looks for a hosted one for a quarter of an hour or more, finds none, cancels the job,
  and says so in an annotation (NO_MACHINE). From 16 to 23 December 2026 that alone made 16 runs red here. It starts
  again at once: it waited already, and a place in the queue costs nothing.
- GitHub lost it: its machine in the middle of a step, said in an annotation (LOST), or its first step that failed is
  one that only asks for something, a checkout, an artifact, a signature, an image (asking_steps), and says that no
  service answered (NO_SERVICE). Of the 87 runs that failed from 24 November to 24 December 2026 one was, of 478 of
  cdeust/architect-os four, of 376 of cdeust/ai-architect-mcp-spec two. It starts again at once the first time. In a run
  that was started again already it waits: a service that is down is not asked without an end. A step that asked for
  what is not there, a version of an action or a file to send, failed for the commit.
- What it asked did not answer: the model, when the account has reached its limit or the API is overloaded, or GitHub
  itself. The job says it in one fixed word (scripts/ci_session_failure.py, scripts/ci_github.py, UNREACHED). In the
  same month 22 reviews of ai-architect-mcp-spec ended so, and 8 here at the same hours, for the model; one merge there
  and one in architect-os, for GitHub (HTTP 502). It waits.

Nothing is done twice. A job writes the same at each attempt, and takes what is there already or stops at it. One is
apart: its session may write in the repository as it sees fit (ACTS). It starts again only when that session did not
begin, or used no tool.

A run that waits starts again once it has waited as long as it already lasts, from its creation to its last end. The
wait doubles, so a limit of any length is met without a number for it. This program sets no end to it: GitHub does,
after 30 days (REOPENED) or 50 attempts (RERUNS), then a person decides.

Who is waited for: every run of this repository's own commits (main, a release tag), and those of a pull request that is
open on that head, a fork's too. A review runs on main and names the head it reads: it is waited for while that head is
the one of an open pull request. What a job writes is the word of the author of its branch: it starts something on main
alone. So is the name of a step: it says that a job was lost only in a run of this repository's own files, whose author
may start the run again without this program. A person agrees to the runs of a stranger, one by one, and GitHub asks
for no other agreement when a run starts again: there, only what GitHub itself says counts.

GitHub takes one request for a run that has ended, for one job with those that depend on it, or for every failed one. So
the jobs that start again start together when each other one passed, or is one of the jobs that wait for the others and
refuse to go on without them (AGGREGATES). Beside any other failure they start one at a time, the one that has waited
longest first, and the end of each attempt wakes this program for the next.

Who starts it (job-retry.yml): the completion of each run, and a schedule for the waits that end while nothing runs. The
schedule alone is not enough: asked for every two hours, GitHub gave one every 7.7 hours in the median. What it reads
stays small whatever the history: a run is looked into when it ended, and when its wait ends, each once, between the
last sweep that succeeded and this one.

What a job came to, why a run starts again, whether somebody waits for it, when, and what is asked for it are proved
decisions (rattle/job_retry, ADR-0064): this program reads the facts, and the answers from their table.

Ported from architect-os (docs/design/journal/426.md and 445.md there), and from the same program of
ai-architect-mcp-spec (docs/design/work-follows-its-input.md there), which keeps a job that failed for the others apart
from one that failed.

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
from pathlib import Path
from typing import Any, NamedTuple

import ci_review_runs as reviews
from ci_decisions import decide

Record = dict[str, Any]
Gh = Callable[[list[str]], str]

WORKFLOWS = Path(__file__).resolve().parents[1] / ".github/workflows"
SELF = "job-retry.yml"
MAIN = reviews.MAIN
PULL_REQUEST = "pull_request"
# How the annotation of a job that GitHub gave no machine begins, read on the runs 51252698831 of architect-os and
# 51260595767 of this repository, 23 December 2026.
NO_MACHINE = "The job was not acquired by Runner"
# And of a job whose machine it lost, read on the run 51539066578 of architect-os, 24 December 2026: "The hosted runner
# lost communication with the server."
LOST = "The hosted runner "
# What the steps that ask write when no service answered, and not when it refused: the network, a status 5xx or 429, or
# an action that gave up after its last attempt. The image of an action has one message for both, so one that is not
# there is asked for again too, until GitHub's own end.
# source: the annotations of the seven jobs that were lost so from 24 November to 24 December 2026, 138688353540 of this
# repository, 138678334331 and 155583601185 of cdeust/ai-architect-mcp-spec, 149208933733, 155416347138 and 155424470322
# of cdeust/architect-os, and the machine below; https://nodejs.org/api/errors.html#common-system-errors;
# https://github.com/actions/runner, src/Runner.Worker/ActionManager.cs: "Failed to resolve action download info."
NO_SERVICE = re.compile(
    r"Failed to connect|Could(?:n't connect| not resolve host)|Connection (?:reset|refused)|timed out|Request timeout"
    r"|early EOF|hung up unexpectedly|\b(?:ECONN(?:RESET|REFUSED|ABORTED)|ETIMEDOUT|ENOTFOUND|EAI_AGAIN|EPIPE)\b"
    r"|(?:returned error|response|status|request|HTTP):? \(?(?:429|5\d\d)\b"
    r"|after \d+ attempts|Docker pull failed|Failed to resolve action download info"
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
# The jobs that wait for others, whatever became of them, by workflow and by name, and the step with which each refuses
# to go on without one. Failed there and nowhere else, it failed for the others and not for the commit.
# test_ci_job_retry.py holds this table to the workflows.
ADMITTED = "Require the jobs of this run, and the proof of this commit"
AGGREGATES = {
    ("Pipeline", "merge"): "Require the test jobs of this run",
    ("Pipeline", "admission"): ADMITTED,
    ("Pipeline after merge", "pipeline / admission"): ADMITTED,
}
# The jobs whose session may write in the repository, by workflow and by name, and the step of that session. The same
# test holds it to the workflows.
ACTS = {("Claude Code", "claude"): "Answer the request"}
# What such a job writes when its session used no tool (scripts/ci_session_failure.py).
IDLE = ("Claude session work", "NONE")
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
    done = subprocess.run(
        command, capture_output=True, encoding="utf-8", errors="replace", check=True, timeout=CALL_SECONDS
    )
    return done.stdout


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
    fields = "id, path, event, conclusion, run_attempt, created_at, updated_at, display_title, head_branch, head_sha"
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
    # When a machine is lost, the step it was at stays `in_progress` and the later ones `pending`, read on the run
    # 51539066578 of architect-os.
    fields += ', reached: [.steps[]? | select(.status != "pending" and .conclusion != "skipped") | .name]'
    endpoint = f"repos/{repo}/actions/runs/{run['id']}/jobs?filter={attempts}&per_page={PER_PAGE}"
    found = rows(gh([endpoint, "--paginate", "--jq", f".jobs[] | {{{fields}}}"]))
    if any(type(job.get("id")) is not int for job in found):
        raise ProtocolError("a job without its number")
    return found


def notes_of(gh: Gh, repo: str, job: Record) -> list[Record]:
    return rows(gh([f"repos/{repo}/check-runs/{job['id']}/annotations", "--jq", ".[] | {title, message}"]))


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

    An attempt lists the jobs it did not run too, each a copy with another id, the times, the machine and the steps of
    the original and none of its annotations (run 51194495549 of architect-os, attempts 1 and 2, read on 24 December
    2026). The original has them.
    """

    SAME = ("workflow_name", "name", "completed_at", "conclusion", "runner_id", "steps")

    def __init__(
        self, read: Callable[[Record], list[Record]], job: Record, earlier: Callable[[], list[Record]]
    ) -> None:
        self.read, self.job, self.earlier = read, job, earlier
        self.found: list[Record] | None = None

    def all(self) -> list[Record]:
        if self.found is None:
            self.found = self.read(self.job) or [
                note
                for one in self.earlier()
                if one["id"] != self.job["id"] and all(one[key] == self.job[key] for key in self.SAME)
                for note in self.read(one)
            ]
        return self.found

    def begin(self, start: str) -> bool:
        """True when GitHub wrote on the job a line that begins so."""
        return any(str(note.get("message")).startswith(start) for note in self.all())

    def no_service(self) -> bool:
        """True when it is written on the job that a service did not answer one of its steps."""
        return any(NO_SERVICE.search(str(note.get("message"))) for note in self.all())

    def says(self, *words: tuple[str, str]) -> bool:
        """True when the job wrote one of these words, under its title."""
        return any((note.get("title"), note.get("message")) in words for note in self.all())


def of_this(repo: str, run: Record) -> bool:
    """True for a run of files that someone who may write in this repository wrote, and not of a fork's."""
    return run.get("head_repository") == repo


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


def begun(job: Record, notes: Notes) -> bool:
    """True when the job did, or may have done, what a second attempt would do again."""
    session = ACTS.get((job["workflow_name"], job["name"]))
    work = decide(
        "job_retry",
        "work",
        may_write=session is not None,
        was_reached=session in job["reached"],
        did_nothing=lambda: notes.says(IDLE),
    )
    return work == "begun"


def kind_of(job: Record, notes: Notes, ours: bool) -> str:
    """What the table says one job of the last attempt came to."""
    return decide(
        "job_retry",
        "job",
        passed=job["conclusion"] in PASSED,
        failed=job["conclusion"] == "failure",
        only_waited=job["failed"] == [AGGREGATES.get((job["workflow_name"], job["name"]))],
        cancelled=job["conclusion"] == "cancelled",
        has_no_runner=job["runner_id"] == 0,
        has_no_step=job["steps"] == 0,
        # A job that a person or a newer commit cancelled in the queue ran on no machine either: the annotation tells.
        no_machine=lambda: notes.begin(NO_MACHINE),
        was_lost=lambda: lost(job, notes, ours),
        says_unreached=lambda: notes.says(*UNREACHED),
        work_begun=lambda: begun(job, notes),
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
    kinds = [(kind_of(job, Notes(lambda one: notes_of(gh, repo, one), job, earlier), ours), job) for job in found]
    some = {kind for kind, _ in kinds}
    cause = decide(
        "job_retry",
        "cause",
        of_main=of_main(repo, run),
        ran_again=run["run_attempt"] > 1,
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


def head_of(run: Record) -> str | None:
    """The head of a pull request that the run speaks of: its own, or the one a review names. None for another run."""
    if run.get("event") == PULL_REQUEST:
        head = run.get("head_sha")
        if not isinstance(head, str) or not reviews.SHA.fullmatch(head):
            raise ProtocolError("a run without its commit")
        return head
    file = str(run.get("path")).rpartition("/")[2]
    bound = reviews.bound_to(file, run.get("display_title")) if file in reviews.REVIEWS else None
    return bound[1] if bound else None


def on_open_pull(gh: Gh, repo: str, head: str | None) -> bool:
    jq = ".[] | {state, head: .head.sha}"
    pulls = rows(gh([f"repos/{repo}/commits/{head}/pulls?per_page={PER_PAGE}", "--paginate", "--jq", jq]))
    return any({"state": "open", "head": head}.items() <= pull.items() for pull in pulls)


def awaited(gh: Gh, repo: str, run: Record) -> bool:
    """True when somebody waits for this run."""
    head = head_of(run)
    interest = decide(
        "job_retry",
        "run",
        of_pull_request=head is not None,
        on_open_pull=lambda: on_open_pull(gh, repo, head),
        of_this_repository=of_this(repo, run),
    )
    return interest == "awaited"


def start(gh: Gh, repo: str, run: Record, again: Again) -> str:
    """Start these jobs again. The request for the failed jobs starts every one, that for a job those that depend on it
    too."""
    jobs, together = again.jobs, again.together
    asked = f"runs/{run['id']}/rerun-failed-jobs" if together else f"jobs/{jobs[0]['id']}/rerun"
    gh([f"repos/{repo}/actions/{asked}", "--method", "POST"])
    left = 0 if together else len(jobs) - 1
    return f"attempt {run['run_attempt'] + 1} started" + (f", {left} more after it" if left else "")


def retry(gh: Gh, repo: str, run: Record, last: datetime, now: datetime) -> str | None:
    """Start one failed run again, or say when it starts, or that a person has to. None when nothing is to do."""
    created, ended = moment(run.get("created_at")), moment(run.get("updated_at"))
    wait_end = ended + (ended - created)
    again = cache(lambda: again_of(gh, repo, run))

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
        awaited=lambda: awaited(gh, repo, run),
        wait_over=wait_end <= now,
        closed=closed,
    )
    if turn == "leave":
        return None
    said = {"person": lambda: NO_MORE, "wait": lambda: f"runs again after {written(wait_end)}"}
    step = said.get(turn, lambda: start(gh, repo, run, again()))()
    return f"run {run['id']}: {CAUSES[again().cause][0]}: {step}"


def sweep(gh: Gh, repo: str, now: datetime) -> Iterator[tuple[bool, str]]:
    """What was done for each run, and whether it could be: a run GitHub refuses to answer for, or answers in a form
    this program cannot read, stops no other one. It is named, and the sweep fails, so the next one reads it again."""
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

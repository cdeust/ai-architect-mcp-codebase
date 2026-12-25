"""The jobs of a run that ended, as GitHub lists them, and what is written on each (ADR-0061).

What each of them came to is decided in scripts/ci_job_retry.py, from the facts that this module reads.
"""

from __future__ import annotations

import re
import subprocess
from collections.abc import Callable
from functools import cache, cached_property
from pathlib import Path

import ci_review_runs as reviews
from ci_ended_runs import PER_PAGE, notes_of
from ci_github import no_service
from ci_job_log import NOT_PULLED, last_words
from ci_review_runs import Gh, Record, rows
from ci_run_awaited import file_of

WORKFLOWS = Path(__file__).resolve().parents[1] / ".github/workflows"
# The step GitHub adds to a job before the others: it takes the actions from their repositories.
SET_UP = "Set up job"
# And the one it adds for an action that runs in a container, read on the run 45462430211 of this repository: "Pull
# ghcr.io/ossf/scorecard-action:v2.6.0".
PULL = re.compile(r"Pull \S+")
# What `gh` writes when GitHub has a log no more.
# source: job 105359430004 of this repository, read on 24 December 2026: "gh: Server Error (HTTP 410)"
GONE = re.compile(rb"HTTP 4(?:04|10)\b")


def jobs_of(gh: Gh, repo: str, run: Record, attempts: str) -> list[Record]:
    """The jobs of the run: of its last attempt ("latest"), or of every one ("all"). Each has the file of its workflow,
    which GitHub says of the run alone."""
    # `steps` is optional in the answer of GitHub: a job without them has none that failed.
    # source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run, response schema
    fields = "id, name, run_attempt, conclusion, runner_id, created_at, completed_at, steps: (.steps | length)"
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
    return [{**job, "file": file_of(run)} for job in found]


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
    The original has them. A job that no machine ran has the number 0 for one, and its copy none: 159279558257 and
    159296886824 of this repository. So a copy says neither that it came to the queue nor why it ended so.
    """

    SAME = ("name", "completed_at", "conclusion", "runner_id", "steps")

    def __init__(self, gh: Gh, repo: str, job: Record, originals: Callable[[], list[Record]] | None) -> None:
        """`originals` has the jobs of every attempt that are no copy; None for a job that is none."""
        self.gh, self.repo, self.job, self.originals = gh, repo, job, originals

    @cached_property
    def original(self) -> Record | None:
        """The job on which GitHub writes: this one, or the one of which it is a copy, None while GitHub does not list
        that one."""
        if self.originals is None:
            return self.job
        same = (one for one in self.originals() if all((one[key] or 0) == (self.job[key] or 0) for key in self.SAME))
        return next(same, None)

    @cached_property
    def written(self) -> list[Record]:
        return notes_of(self.gh, self.repo, self.original)

    def tell_why(self) -> bool:
        """True when it is written on the job why it ended so. A warning says nothing of its end.

        On 25 December 2026 the last 60 runs that failed and 25 that were cancelled were read in each of the three
        repositories that share this program. Of the 1,005 jobs that failed or were cancelled in them, the 666 that a
        machine ran or that waited for one have an annotation of this level, two copies on their original. The 339 that
        waited for no machine have none at all."""
        return any(note.get("annotation_level") == "failure" for note in self.written)

    def begin(self, start: str | tuple[str, ...]) -> bool:
        """True when GitHub wrote on the job a line that begins so."""
        return any(str(note.get("message")).startswith(start) for note in self.written)

    def no_service(self) -> bool:
        """True when the first step that failed wrote, at its last attempt, that a service did not answer it. A step
        that went on wrote so too, and the job has the lines of both: its log tells whose they are, and is read when one
        of them says so, or that docker failed, which says why in the log alone. The lines of that attempt are one text,
        and one that was refused in it is no silence for the others."""
        said = [str(note.get("message")) for note in self.written]
        if not any(no_service(one) or one.startswith(NOT_PULLED) for one in said):
            return False
        words = last_words(self.written, self.original["ran"], log_of(self.gh, self.repo, self.original))
        return no_service("\n".join(words))

    def says(self, *words: tuple[str, str]) -> bool:
        """True when the job wrote one of these words, under its title, in any of its steps: each that writes one fails
        (test_ci_no_answer_of_a_step.py)."""
        return any((note.get("title"), note.get("message")) in words for note in self.written)


def is_copy(job: Record, began: str) -> bool:
    """True for a job that ended before its attempt began. GitHub writes each time in one form, to the second.

    On 25 December 2026 the 5,707 jobs of 168 runs with two attempts or more were read, of the three repositories that
    share this program. Each of the 2,652 with the name and the end of a job of an earlier attempt had ended before
    its own began, and of the others five, all skipped."""
    return job["completed_at"] is not None and job["completed_at"] < began


def originals_of(jobs: list[Record]) -> list[Record]:
    """Those of the jobs of every attempt that are no copy. A copy is made with its attempt. The first has none,
    though a job that never came to the queue can end a second before it was made."""
    made: dict[int, str] = {}
    for job in jobs:
        made[job["run_attempt"]] = min(job["created_at"], made.get(job["run_attempt"], job["created_at"]))
    return [job for job in jobs if job["run_attempt"] == 1 or not is_copy(job, made[job["run_attempt"]])]


def listed_jobs(gh: Gh, repo: str, run: Record) -> list[tuple[Record, Notes]]:
    """The jobs of the last attempt, each with what is written on it."""
    originals = cache(lambda: originals_of(jobs_of(gh, repo, run, "all")))
    return [
        (job, Notes(gh, repo, job, originals if is_copy(job, run["run_started_at"]) else None))
        for job in jobs_of(gh, repo, run, "latest")
    ]

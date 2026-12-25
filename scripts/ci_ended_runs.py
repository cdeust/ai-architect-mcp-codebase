"""The runs that ended since the last sweep of ci_job_retry.py, and those that this one left to the next (ADR-0061).

What a sweep reads stays small whatever the history: a run is looked into when it ended, and when its wait ends, each
once, between the last sweep and this one. One that is held, until another run has ended or until GitHub gives it and
its jobs as they ended, is looked into by every sweep until then, and so is one that a sweep could not deal with: each
sweep writes on its own job which runs it leaves (READS_AGAIN), and the next one reads each of them by its number.

Sweeps go one at a time, so one that wrote its word has ended, and that word is read whatever GitHub says of the sweep:
a list, or its own number, can give it as under way for some seconds more. One whose word is not there yet is named to
the next sweep in the same line, which reads it then, and the one before it is read meanwhile. A sweep that no list has
yet is named by its place among the runs of this file. When a word does not come any more, the lists are read further
back, once (sections `earlier` and `unseen` of rattle/job_retry, `last_sweep`).

The run whose end started it is read by its number too. A list of GitHub can lack a run for some seconds after its end:
the run 51703929510 of this repository ended at 02:08:20 on 25 December 2026, its own endpoint gave it as ended at
02:08:21, and the list had it at 02:08:25, not yet at 02:08:23. A sweep that read such a list ended without that run,
and each later one would pass it over. The lists are of the runs that were made up to 30 days before the last sweep,
too, and a run can be held until it is older. The theorems of rattle/job_retry/proofs/Sweeps.antt say that no run which
is held is lost, whatever the number of runs and of sweeps, and however late GitHub says that a sweep has ended. They
ask that each hears of the one before it: from a list, whatever the state there, or by a place that is missing.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-repository
https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
"""

from __future__ import annotations

import itertools
import re
import subprocess
from datetime import datetime, timedelta
from functools import cache
from typing import Any, NamedTuple

import ci_review_runs as reviews
from ci_decisions import decide
from ci_review_runs import Gh, Record, rows
from ci_run_awaited import MAIN, of_main

SELF = "job-retry.yml"
# The title of the annotation by which a sweep leaves runs to the next one, and its word when it leaves none. It names
# each by its number and by its attempt that ended, and so each sweep whose word it could not read, after `sweep/`. One
# that no list had is named by its place among the runs of this file, after `unlisted/`.
READS_AGAIN = "Next sweep reads again"
NOTHING = "none"
SWEEP = "sweep/"
UNLISTED = "unlisted/"
NAMED = re.compile(rf"({SWEEP})?(\d+)/(\d+)|{UNLISTED}(\d+)")
# The runner cuts a longer message of a workflow command.
# source: https://github.com/actions/runner/blob/main/src/Runner.Worker/ExecutionContext.cs, `_maxIssueMessageLength`,
# read on 25 December 2026
MESSAGE = 4096
# What starts this program on the default branch. A pull request can add an event of its own to the file, from a branch
# it names `main`: its run has the name and the branch of a sweep, and says what its author wants.
OWN_EVENTS = ("schedule", "workflow_run")
# How a run of it ends once it began to sweep. GitHub skips it for the end of a run that starts nothing.
SWEPT = ("success", "failure", "cancelled")
# What GitHub calls it before, in the order in which it goes through them: "pending" is one that waits for its group,
# and it goes back to the queue from there, for a machine.
# source: https://docs.github.com/en/pull-requests/reference/status-checks, and the run 51796079486 of this repository,
# "queued" and then "in_progress", 25 December 2026
BEFORE = ("requested", "queued", "pending", "queued")
RUNNING = "in_progress"
ENDED = "completed"
# "You can re-run a workflow run [...] up to 30 days after its initial run."
# source: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
REOPENED = timedelta(days=30)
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
    "id, path, event, conclusion, run_attempt, created_at, updated_at, display_title, head_branch, head_sha"
    ", head_repository: .head_repository.full_name, referenced_workflows"
)
# What it reads of a sweep besides: its state, its place among the runs of this file, and when that attempt began.
OF_A_SWEEP = "status, run_number, run_started_at"


# The number of a run, and that of one of its attempts.
Attempt = tuple[int, int]


class Word(NamedTuple):
    """What a sweep wrote for the next one: the runs that it left, the attempt of each that ended by its number; the
    sweeps whose word it could not read; and the places of those that no list had."""

    left: dict[int, int]
    unread: list[Attempt]
    unlisted: list[int]


class LastSweep(NamedTuple):
    """What the sweeps before leave to this one: from when it looks in the lists, and what is still to be read."""

    began: datetime
    word: Word


def moment(text: Any) -> datetime:
    if not isinstance(text, str):
        raise reviews.RunsError("not a date")
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def written(time: datetime) -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ")


def too_old(run: Record, at: datetime) -> bool:
    """True when GitHub runs it again no more at that moment, for its age."""
    return at >= moment(run.get("created_at")) + REOPENED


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


def numbered(gh: Gh, repo: str, number: int, attempt: int | None = None) -> Record | None:
    """The run that has this number, or this attempt of it, by a request of its own; None when GitHub has it no more."""
    asked = f"repos/{repo}/actions/runs/{number}" + (f"/attempts/{attempt}" if attempt else "")
    try:
        [run] = rows(gh([asked, "--jq", f"{{{OF_A_SWEEP}, {FIELDS}}}"]))
    except subprocess.CalledProcessError as error:
        if b"(HTTP 404)" not in error.stderr:
            raise
        return None
    return run


class Lists:
    """What the lists of GitHub have of the runs of this file. `sweeps` are those of this program on the default branch,
    in whatever state, and `made` has when each run was made, by its place, whoever made it. What GitHub gives is read
    again: a filter that it dropped would let another one in.

    The states are asked in their order, so one that goes on to the next between two questions is in the answer to a
    later one. Two answers can be of two ages, and a run that has just ended be in neither. So one more has the last
    hundred, whatever became of them, and `goes_back_to` those before."""

    def __init__(self, gh: Gh, repo: str):
        self.gh, self.repo = gh, repo
        self.sweeps: dict[Attempt, Record] = {}
        self.made: dict[int, datetime] = {}
        for event, state in itertools.product(OWN_EVENTS, (*BEFORE, RUNNING, *SWEPT)):
            self.asks(f"branch={MAIN}&event={event}&status={state}&")
        self.pages = 0
        self.turns()

    def asks(self, asked: str) -> list[int]:
        """The places of the runs that this list has."""
        fields = f"id, run_attempt, {OF_A_SWEEP}, created_at, updated_at, event, conclusion, head_branch"
        fields += ", head_repository: .head_repository.full_name"
        path = f"repos/{self.repo}/actions/workflows/{SELF}/runs?{asked}per_page={PER_PAGE}"
        given = rows(self.gh([path, "--jq", f".workflow_runs[] | {{{fields}}}"]))
        ours = [run for run in given if of_main(self.repo, run) and run["event"] in OWN_EVENTS]
        self.sweeps |= {(run["id"], run["run_attempt"]): run for run in ours}
        self.made |= {run["run_number"]: moment(run["created_at"]) for run in given}
        return [run["run_number"] for run in given]

    def turns(self) -> None:
        """Reads one more page of all of them, from the last one back. The last page goes back to the first place."""
        self.pages += 1
        places = self.asks(f"page={self.pages}&")
        self.lowest = min(places) if len(places) == PER_PAGE else 1

    def goes_back_to(self, places: set[int]) -> list[int]:
        """Reads the pages that these places are on, and gives those that GitHub does not list."""
        while (missing := places - self.made.keys()) and min(missing) < self.lowest:
            self.turns()
        return sorted(missing)

    def at(self, places: set[int]) -> list[Attempt]:
        """The sweeps at these places."""
        return [one for one, run in self.sweeps.items() if run["run_number"] in places]


def asked_first(sweeps: dict[Attempt, Record], own: Attempt) -> tuple[list[Attempt], list[Attempt]]:
    """The sweeps that ended, the last one first: one that a person starts again keeps the time at which it was made,
    and one that GitHub skipped played nothing. Then each that has not ended for the lists, which can be late, and the
    attempt before each of these and of this one, whose word a new attempt hides."""
    ended = [one for one, run in sweeps.items() if run["status"] == ENDED and run["conclusion"] != "skipped"]
    others = [one for one, run in sweeps.items() if run["status"] != ENDED]
    before = [(number, attempt - 1) for number, attempt in {*others, own} if attempt > 1]
    return sorted(ended, key=lambda one: (moment(sweeps[one]["updated_at"]), one), reverse=True), [*others, *before]


class Heard:
    """What this sweep hears of those before it. Each place up to `last` is accounted for by one that is read. `since`
    has from when the lists are read for those that wrote their word, and `again` for those that did not."""

    def __init__(self, gh: Gh, repo: str, own: Attempt, now: datetime):
        self.gh, self.repo, self.now, self.lists = gh, repo, now, Lists(gh, repo)
        self.seen, self.word, self.last = {own}, Word({}, [], []), 0
        self.since, self.again = [], []

    def take(self, one: Attempt) -> str:
        """What is done with the word of this sweep. The same is done with each that it names, and that is new."""
        first, named = "", [(one, False)]
        while named:
            this, passed_on = named.pop()
            if this in self.seen:
                continue
            self.seen.add(this)
            run = self.lists.sweeps.get(this)
            if run is None or run["status"] == RUNNING:
                run = numbered(self.gh, self.repo, *this)
            taken, word = self.word_of(run, passed_on)
            first = first or taken
            if taken == "read":
                self.reads(run, word)
                named += [(other, True) for other in (*word.unread, *self.lists.at({*word.unlisted}))]
            elif taken == "pass_on":
                self.word.unread.append(this)
            elif taken == "recent":
                self.again.append(moment(run["created_at"]) - LISTED)
            elif taken == "all":
                self.reads_all()
        return first

    def reads(self, run: Record, word: Word) -> None:
        self.accounts(run["run_number"], moment(run["run_started_at"]))
        self.since.append(moment(run["created_at"]))
        for number, attempt in word.left.items():
            self.word.left[number] = max(attempt, self.word.left.get(number, attempt))
        self.word.unlisted.extend(word.unlisted)

    def reads_all(self) -> None:
        self.accounts(0, self.now)
        self.again.append(self.now - REOPENED)

    def accounts(self, place: int, began: datetime) -> None:
        """A sweep with this place, which began then, looked at each place before its own, and at each that the lists
        had for an hour. A person can start an old one again: it has its old place, and looked at the newer ones."""
        listed = (other for other, made in self.lists.made.items() if made + LISTED <= began)
        self.last = max(self.last, place, *listed)

    def word_of(self, run: Record | None, passed_on: bool) -> tuple[str, Word | None]:
        """What the table says to do with the word of this sweep, and the word when it is to be read."""

        @cache
        def told() -> Word | None:
            if run["status"] in BEFORE:
                return None
            jobs = f"repos/{self.repo}/actions/runs/{run['id']}/attempts/{run['run_attempt']}/jobs?per_page={PER_PAGE}"
            found = rows(self.gh([jobs, "--jq", ".jobs[] | {id}"]))
            notes = [note for job in found for note in notes_of(self.gh, self.repo, job)]
            return read_word([note["message"] for note in notes if note["title"] == READS_AGAIN])

        taken = decide(
            "job_retry",
            "earlier",
            is_gone=run is None,
            was_skipped=lambda: run["conclusion"] == "skipped",
            has_told=lambda: told() is not None,
            long_ended=lambda: run["status"] == ENDED and moment(run["updated_at"]) + LISTED <= self.now,
            too_old=lambda: too_old(run, self.now),
            was_passed_on=passed_on,
        )
        return taken, told() if taken == "read" else None

    def looks_for(self, this: Record) -> list[int]:
        """Takes each sweep that none of those which are read accounts for, and gives the places that no list has.
        GitHub numbers the runs of a file one after the other, and does not promise in which order the sweeps of a group
        go: one that was made after the last that is read, or even after this one, can have played."""
        self.lists.made[this["run_number"]] = moment(this["created_at"])
        while True:
            places = {*self.word.unlisted, *range(self.last + 1, max(self.lists.made))}
            missing = self.lists.goes_back_to(places)
            new = {*self.lists.at(places)} - self.seen
            if not new:
                return missing
            for one in new:
                self.take(one)

    def take_places(self, missing: list[int]) -> None:
        """A run that no list has was made before the one that has the next place."""
        self.word.unlisted.clear()
        for place in missing:
            made = min(time for other, time in self.lists.made.items() if other > place)
            if decide("job_retry", "unseen", long_unlisted=made + LISTED <= self.now) == "pass_on":
                self.word.unlisted.append(place)
            else:
                self.reads_all()


def last_sweep(gh: Gh, repo: str, own: Attempt, now: datetime) -> LastSweep:
    """What the sweeps before this one leave to it. The word of the last that ended says all that those before it left;
    while it can still come, the one before is read. When none is known, any run may have been left: all that GitHub
    still runs again is read, once."""
    heard = Heard(gh, repo, own, now)
    ended, others = asked_first(heard.lists.sweeps, own)
    for one in ended:
        if heard.take(one) != "pass_on":
            break
    for one in others:
        heard.take(one)
    if not heard.since:
        heard.reads_all()
    heard.take_places(heard.looks_for(heard.lists.sweeps.get(own) or numbered(gh, repo, *own)))
    began = min([max(heard.since, default=now), *heard.again])
    left, unread, unlisted = heard.word
    return LastSweep(began, Word(left, sorted(unread), unlisted))


def read_word(told: list[str]) -> Word | None:
    """What a sweep left, by what it wrote with this title; None when that is not one list of it."""
    if told == [NOTHING]:
        return Word({}, [], [])
    named = [NAMED.fullmatch(one) for text in told for one in text.split(" ")]
    if len(told) != 1 or None in named:
        return None
    word = Word({}, [], [])
    for one in named:
        if one[4]:
            word.unlisted.append(int(one[4]))
        elif one[1]:
            word.unread.append((int(one[2]), int(one[3])))
        else:
            word.left[int(one[2])] = int(one[3])
    return word


def leaves(word: Word) -> str | None:
    """What a sweep writes for the next one; None when one line cannot name them all."""
    named = [f"{number}/{attempt}" for number, attempt in word.left.items()]
    named += [f"{SWEEP}{number}/{attempt}" for number, attempt in word.unread]
    named += [f"{UNLISTED}{place}" for place in word.unlisted]
    text = " ".join(named) or NOTHING
    return f"::notice title={READS_AGAIN}::{text}" if len(text) <= MESSAGE else None


def notes_of(gh: Gh, repo: str, job: Record) -> list[Record]:
    """What GitHub wrote on this job, and what the job wrote with a workflow command."""
    asked = f"repos/{repo}/check-runs/{job['id']}/annotations?per_page={PER_PAGE}"
    return rows(gh([asked, "--jq", ".[] | {title, message, path, start_line, annotation_level}"]))

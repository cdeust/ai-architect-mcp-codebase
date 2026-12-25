"""What the sweeps of ci_job_retry.py before this one leave to it: when the last one looked, which runs it left, and
which ends it dealt with (ADR-0061).

The last line of a sweep says all three (READS_AGAIN). GitHub keeps it on the job of the sweep, however that job ended.
The next sweep reads each run that was left by its number. Of the others it looks at each that ended since an hour
before that one looked (LISTED), but for those that were dealt with: a list of GitHub can lack a run for some seconds
after its end, and still have one that somebody started again. So no run is passed over, and nobody is told twice.

Sweeps go one at a time, so a sweep that wrote its line has ended, and the line is read whatever GitHub says of its end.
One can have none: GitHub cancelled it, lost its machine, or does not give what it wrote. Then the line of the one
before it is read. That one looked earlier, so this sweep looks further back, and loses nothing. Only when no line can
be there any more is every run read that GitHub still runs again (section `earlier` of rattle/job_retry).

The theorems of rattle/job_retry/proofs/Sweeps.antt say both, whatever the number of runs and of sweeps, and whichever
line is read: each run that ended is dealt with or left to the next sweep, and none that was dealt with is looked into
again by a sweep that goes on from that line.

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow
https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run-attempt
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
"""

from __future__ import annotations

import heapq
import re
from datetime import datetime
from functools import cache
from typing import NamedTuple

from ci_decisions import decide
from ci_ended_runs import ENDED, LISTED, PER_PAGE, REOPENED, Attempt, cause_of, moment, notes_of, numbered, written
from ci_review_runs import Gh, Record, rows
from ci_run_awaited import of_main

SELF = "job-retry.yml"
# The title of the annotation by which a sweep speaks to the next one, what it says, and its words for no run.
READS_AGAIN = "Next sweep reads again"
SAYS = "{left}; looked at {looked}; dealt with {dealt}"
NOTHING = "none"
# Each run is there with its number and its attempt that ended: one that is left with the end of its wait, if it has
# one, over or not, and with the time of the first sweep that had no answer about it, if those since had none either;
# and one that was dealt with by the time at which it ended.
TIME = r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ"
WORD = re.compile(SAYS.format(left="(.+)", looked=f"({TIME})", dealt="(.+)"))
LEFT = re.compile(rf"(\d+)/(\d+)(?:/after/({TIME}))?(?:/refused/({TIME}))?")
DEALT = re.compile(rf"(\d+)/(\d+)/({TIME})")
# The runner cuts a longer message of a workflow command.
# source: https://github.com/actions/runner/blob/main/src/Runner.Worker/ExecutionContext.cs, `_maxIssueMessageLength`,
# read on 25 December 2026
MESSAGE = 4096
# What starts this program on the default branch. A pull request can add an event of its own to the file, from a branch
# it names `main`: its run has the name and the branch of a sweep, and says what its author wants.
OWN_EVENTS = ("schedule", "workflow_run")
# What GitHub calls a run that has not begun: "pending" is one that waits for its group.
# source: https://docs.github.com/en/pull-requests/reference/status-checks
BEFORE = ("requested", "waiting", "queued", "pending")
# After so many sweeps that succeeded and wrote no line, it is taken that their program never writes one. The first
# sweep of this program finds a hundred of those.
FEW = 5
# After so many sweeps without a line this one goes back no further. Each costs two requests, and to read every run cost
# less than the hundred of them.
MANY = 50
# What a sweep reads of another one in the list.
FIELDS = "id, run_attempt, status, conclusion, updated_at, event, head_branch"
FIELDS += ", head_repository: .head_repository.full_name"


class Left(NamedTuple):
    """A run that is left to the next sweep: its attempt that ended; when its wait ends or ended, if it has one; and
    since when GitHub gives no answer about it that can be read, if it gives none."""

    attempt: int
    after: datetime | None = None
    refused: datetime | None = None


class End(NamedTuple):
    """The end of an attempt of a run."""

    attempt: int
    ended: datetime


class Word(NamedTuple):
    """What a sweep says to the next one: when it looked, and each run that it left or dealt with, by its number."""

    looked: datetime
    left: dict[int, Left]
    dealt: dict[int, End]


def said_of(number: int, one: Left) -> str:
    """How the line names a run that is left."""
    times = (("after", one.after), ("refused", one.refused))
    return f"{number}/{one.attempt}" + "".join(f"/{name}/{written(time)}" for name, time in times if time)


def said_by(word: Word) -> str:
    left = " ".join(said_of(number, one) for number, one in word.left.items())
    dealt = " ".join(f"{number}/{one.attempt}/{written(one.ended)}" for number, one in word.dealt.items())
    return SAYS.format(left=left or NOTHING, looked=written(word.looked), dealt=dealt or NOTHING)


def leaves(word: Word) -> str | None:
    """The line that says this to the next sweep; None when one line cannot name what is left. An end that was dealt
    with is named for as long as the next one could look at it for its time alone, and the oldest first give way to what
    is left: the next sweep looks into such a run again, and loses none."""
    young = [(number, one) for number, one in word.dealt.items() if word.looked <= one.ended + LISTED]
    young.sort(key=lambda each: each[1].ended)
    while len(said := said_by(word._replace(dealt=dict(young)))) > MESSAGE and young:
        young.pop(0)
    return f"::notice title={READS_AGAIN}::{said}" if len(said) <= MESSAGE else None


def named_in(text: str, form: re.Pattern[str]) -> list[re.Match[str]]:
    """What a part of the line names. An error says that it is no list of this form."""
    found = [] if text == NOTHING else [form.fullmatch(one) for one in text.split(" ")]
    if None in found:
        raise ValueError(text)
    return found


def read_word(told: list[str]) -> Word | None:
    """What a sweep says, by what it wrote with this title; None when that is not one whole line."""
    whole = WORD.fullmatch(told[0]) if len(told) == 1 else None
    if whole is None:
        return None
    try:
        left = {}
        for one in named_in(whole[1], LEFT):
            left[int(one[1])] = Left(int(one[2]), *(time and moment(time) for time in one.groups()[2:]))
        dealt = {int(one[1]): End(int(one[2]), moment(one[3])) for one in named_in(whole[3], DEALT)}
        return Word(moment(whole[2]), left, dealt)
    except ValueError:  # no list of runs, or a day that no calendar has
        return None


class Past:
    """The sweeps before this one, the one that ended last first. `said` is what the log says of them."""

    def __init__(self, gh: Gh, repo: str, own: Attempt, now: datetime):
        self.gh, self.repo, self.own, self.now, self.said = gh, repo, own, now, []
        self.seen, self.waiting, self.unheard, self.mute = {own}, [], 0, 0
        self.pages, self.is_last_page = 0, False
        self.made_since = sum(run["id"] > own[0] for run in self.turn())
        self.goes_before(*own)

    def turn(self) -> list[Record]:
        """Reads one more page of the runs of this file, the one that was made last first. What GitHub gives is read
        again: a run that others made is no sweep."""
        self.pages += 1
        asked = f"repos/{self.repo}/actions/workflows/{SELF}/runs?per_page={PER_PAGE}&page={self.pages}"
        found = rows(self.gh([asked, "--jq", f".workflow_runs[] | {{{FIELDS}}}"]))
        self.is_last_page = len(found) < PER_PAGE
        for run in found:
            if of_main(self.repo, run) and run["event"] in OWN_EVENTS:
                self.add(run)
        return found

    def add(self, run: Record) -> None:
        one = (run["id"], run["run_attempt"])
        if one not in self.seen:
            self.seen.add(one)
            ended = moment(run["updated_at"]) if run["status"] == ENDED else self.now
            heapq.heappush(self.waiting, (-ended.timestamp(), -one[0], -one[1], run))

    def goes_before(self, number: int, attempt: int) -> None:
        """Adds the attempt before this one, which a list hides."""
        if attempt > 1:
            try:
                run = numbered(self.gh, self.repo, number, attempt - 1)
            except Exception as error:  # any: one that GitHub refuses for good would stop every later sweep
                self.is_refused(number, error)
            else:
                if run is not None:
                    self.add(run)

    def is_refused(self, number: int, error: Exception) -> None:
        self.said.append(f"sweep {number}: {cause_of(error)}, so the one before it is read")

    def next(self) -> Record | None:
        """The sweep to ask next. One that a list has without an end comes first: that end can be the last."""
        while not self.waiting and not self.is_last_page:
            self.turn()
        return heapq.heappop(self.waiting)[-1] if self.waiting else None

    def told_by(self, run: Record) -> list[str] | None:
        """What this sweep wrote for the next one; None when GitHub does not answer that."""
        number, attempt = run["id"], run["run_attempt"]
        asked = f"repos/{self.repo}/actions/runs/{number}/attempts/{attempt}/jobs?per_page={PER_PAGE}"
        try:
            jobs = rows(self.gh([asked, "--jq", ".jobs[] | {id}"]))
            notes = [note for job in jobs for note in notes_of(self.gh, self.repo, job)]
        except Exception as error:  # any: one that GitHub refuses for good would stop every later sweep
            self.is_refused(number, error)
            return None
        return [note["message"] for note in notes if note["title"] == READS_AGAIN]

    def taken(self, run: Record) -> tuple[str, Word | None]:
        """What the table says to do with this sweep, and its line when that is read."""
        ended = moment(run["updated_at"]) if run["status"] == ENDED else None

        @cache
        def told() -> list[str] | None:
            return self.told_by(run)

        @cache
        def word() -> Word | None:
            found = read_word(told() or [])
            self.unheard += found is None
            return found

        taken = decide(
            "job_retry",
            "earlier",
            was_skipped=run["conclusion"] == "skipped",
            still_waits=run["status"] in BEFORE and run["id"] > self.own[0] and run["run_attempt"] == 1,
            too_old=ended is not None and ended + REOPENED <= self.now,
            has_told=lambda: word() is not None,
            too_many=lambda: self.unheard > MANY,
            never_tells=lambda: self.never_tells(run, told()),
        )
        return taken, word() if taken == "read" else None

    def never_tells(self, run: Record, told: list[str] | None) -> bool:
        """True when this sweep and enough of those after it succeeded and wrote nothing for the next one, though GitHub
        had its time to show it."""
        if told:  # a part of a line
            self.mute = 0
        elif told == [] and run["conclusion"] == "success" and moment(run["updated_at"]) + LISTED <= self.now:
            self.mute += 1
        return self.mute >= FEW

    def last_word(self) -> Word | None:
        """The line of the sweep that looked last, of those that GitHub gives; None when no line can be there."""
        heard: list[Word] = []
        while run := self.next():
            taken, word = self.taken(run)
            if taken == "all":
                break
            if word:
                heard.append(word)
                if run["status"] == ENDED:
                    break
            else:
                self.goes_before(run["id"], run["run_attempt"])
        return max(heard, key=lambda word: word.looked, default=None)

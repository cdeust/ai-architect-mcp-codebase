"""Which line a sweep reads of those before it, however late GitHub is and whatever it refuses
(scripts/ci_past_sweeps.py, ADR-0061).

Sweeps go one at a time. So the line that one wrote on its job is that of a sweep that has ended, and it is read
whatever GitHub says of its end. Without a whole line this sweep reads the one before, which looked earlier: it looks
further back then, and passes no run over."""

import json
import re
import subprocess
import sys
import unittest
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
from test_ci_job_retry import NONE, PAST, REPO, RETRY, SWEEP, at, job_of, run_of, word  # noqa: E402
from test_ci_job_retry_left import said  # noqa: E402
from test_ci_job_retry_listed import AGAIN, HELD, STARTED, TO_COME  # noqa: E402
from test_ci_newer_run import Sweeps  # noqa: E402

RUNNING, WAITING = "in_progress", ("requested", "waiting", "queued", "pending")
REFUSED = "sweep {}: CalledProcessError, so the one before it is read"
# What is no line of a sweep, with this title: a part of one, or a list with something else in it.
WHOLE = "4/1; looked at 2026-12-20T01:00:09Z; dealt with 5/1/2026-12-20T01:00:00Z"
TIME = "2026-12-20T01:00:00Z"
NO_LINES = (
    *("", "none", "41/1", WHOLE[:-1], WHOLE[:30], WHOLE + "Z", " " + WHOLE, WHOLE + "\n"),
    *(WHOLE.replace("4/1", left) for left in ("4", "", "4/1x", "4/1 none", "4/1  5/1", "4/1/after/", "4/1/after/none")),
    *(WHOLE.replace("4/1", left) for left in ("4/1/refused/", f"4/1/refused/{TIME}/after/{TIME}", f"4/1/{TIME}")),
    *(WHOLE.replace("5/1/2", left) for left in ("5/1", "5/2", "none 5/1/2", "5/1/2026-12-20T01:00:00Z,5/1/2")),
    *(WHOLE.replace("12-20T01:00:09", time) for time in ("12-32T01:00:09", "12-20 01:00:09", "12-20T25:00:09")),
    WHOLE.replace("4/1", "4/1/after/2026-02-30T01:00:00Z"),
    WHOLE.replace("5/1/2026-12-20", "5/1/2026-02-30"),
)


class EachSweep(Sweeps):
    """A GitHub that keeps every sweep under its own number, from SWEEP on, after one that left nothing. `paths` is all
    that it was asked for, and `silent` what it refuses, for a while or for good."""

    def __init__(self, *runs, jobs=()):
        super().__init__(*runs, jobs=list(jobs), pulls=[])
        self.last, self.paths, self.silent = None, [], None
        self.forged = [self.made(SWEEP - 1, "00:58:00", said=[said(word(looked="00:58:00"))])]

    @staticmethod
    def made(number, time, ended="success", **more):
        ours = {"event": "workflow_run", "head_branch": "main", "head_repository": REPO}
        return {"id": number, "created_at": f"2026-12-20T{time}Z", "conclusion": ended, **ours, **more}

    def __call__(self, arguments):
        self.paths.append(arguments[0].removeprefix(f"repos/{REPO}/"))
        if self.silent and re.fullmatch(self.silent, self.paths[-1]):
            raise subprocess.CalledProcessError(1, "gh", stderr=b"gh: Bad Gateway (HTTP 502)")
        return super().__call__(arguments)

    def sweep(self, now, day=20, woken_by=None, own=None):
        self.own, self.paths = own or (max(run["id"] for run in self.forged) + 1, 1), []
        lines = super().sweep(now, day, woken_by)
        made = self.made(self.own[0], now, self.ended_as, said=self.said, run_attempt=self.own[1])
        self.forged.append({**made, "created_at": made["created_at"].replace("-20T", f"-{day}T")})
        self.last = None
        return lines

    def of(self, number):
        [run] = [run for run in self.forged if run["id"] == number]
        return run

    def heard(self):
        """The sweeps that were asked for their line, each by its number, in this order."""
        found = (re.fullmatch(r"actions/runs/(\d+)/attempts/\d+/jobs\?per_page=100", path) for path in self.paths)
        return [int(one[1]) for one in found if one]


def holding():
    """A GitHub on which the first sweep holds the run 41, which ended at 01:00: its jobs were not listed yet. They are
    now. The run is in no list, so a sweep that does not know that it was left passes it over."""
    github = EachSweep(run_of())
    github.unlisted = {41}
    assert github.sweep("01:00:09", woken_by=(41, 1)) == [TO_COME.format(1), HELD]
    github.jobs = [job_of()]
    return github


class ALine(unittest.TestCase):
    def test_it_says_all_that_it_was_given(self):
        left = {5: PAST.Left(2), 41: PAST.Left(1, at("02:00:00")), 6: PAST.Left(3, at("02:00:00"), at("02:00:09"))}
        dealt = {7: PAST.End(3, at("00:30:00")), 6: PAST.End(1, at("00:20:00"))}
        for one in (PAST.Word(at("01:00:09"), left, dealt), PAST.Word(at("01:00:09"), {}, {})):
            self.assertEqual(PAST.read_word([PAST.said_by(one)]), one)
        told = PAST.said_by(PAST.Word(at("01:00:09"), left, dealt))
        waits = "/after/2026-12-20T02:00:00Z"
        parts = (
            f"5/2 41/1{waits} 6/3{waits}/refused/2026-12-20T02:00:09Z",
            "7/3/2026-12-20T00:30:00Z 6/1/2026-12-20T00:20:00Z",
        )
        self.assertEqual(told, word(parts[0], "01:00:09", parts[1]))

    def test_no_part_of_one_is_taken_for_it(self):
        self.assertIsNotNone(PAST.read_word([WHOLE]))
        for told in (*([one] for one in NO_LINES), [], [WHOLE, WHOLE]):
            with self.subTest(told):
                self.assertIsNone(PAST.read_word(told))


class TheSweepThatIsRead(unittest.TestCase):
    """The run 41 ended two hours before the last sweep, whose line alone can name it."""

    OLD = {"created_at": "2026-12-19T22:00:00Z", "updated_at": "2026-12-19T23:30:00Z"}

    def given(self, *notes, before="none", **changed):
        """A GitHub on which the last sweep, made at 01:30, wrote this, and the one before it, made at 00:58, that."""
        github = EachSweep(run_of(**self.OLD), jobs=[job_of()])
        github.forged[0]["said"] = [said(word(before, "00:58:00"))]
        github.forged.append({**github.made(SWEEP, "01:30:00", said=list(notes)), **changed})
        return github

    def test_it_says_which_runs_are_left(self):
        for name, notes, started in (
            ("none", [said(word("none", "01:30:00"))], []),
            ("the run", [said(word("41/1", "01:30:00"))], AGAIN),
            ("another, which is gone", [said(word("4/1", "01:30:00"))], []),
            ("among others", [said("Slow", "machines"), said(word("4/1 41/1", "01:30:00")), said("b", None)], AGAIN),
        ):
            with self.subTest(name):
                github = self.given(*notes)
                self.assertEqual((github.sweep("01:47:00")[-1], github.started), (NONE, started))
                self.assertEqual(github.heard(), [SWEEP])

    def test_it_is_read_whatever_github_says_of_its_end(self):
        for ended in ("success", "failure", "cancelled", "timed_out", "startup_failure"):
            with self.subTest(ended):
                github = self.given(said(word("41/1", "01:30:00")), conclusion=ended)
                self.assertEqual((github.sweep("01:47:00"), github.started), ([STARTED, NONE], AGAIN))

    def test_an_answer_of_before_its_end_hides_nothing(self):
        """In the lists, or by its number too. It wrote its line before it ended, whatever they say."""
        for state in (RUNNING, *WAITING):
            for behind in (set(), {SWEEP}):
                with self.subTest(state, behind=behind):
                    github = holding()
                    github.late, github.behind = {SWEEP: state}, behind
                    self.assertEqual((github.sweep("01:00:40"), github.started), ([STARTED, NONE], AGAIN))

    def test_nothing_is_asked_of_one_that_waits_and_was_made_after_this_one(self):
        """A hundred can wait, and each sweep would ask for each. One that is under way can have overtaken this one."""
        for state, attempt, heard in (
            *((state, 1, [SWEEP]) for state in WAITING),
            ("queued", 2, [SWEEP + 5, SWEEP + 5, SWEEP]),
            (RUNNING, 1, [SWEEP + 5, SWEEP]),
        ):
            with self.subTest(state, attempt=attempt):
                github = holding()
                last = github.made(SWEEP + 5, "01:00:10", None, status=state, run_attempt=attempt)
                github.forged += [github.made(SWEEP + 5, "01:00:10", "failure", said=[])] * (attempt - 1) + [last]
                self.assertEqual(github.sweep("01:00:40", own=(SWEEP + 1, 1)), [STARTED, NONE])
                self.assertEqual((github.heard(), github.started), (heard, AGAIN))

    def test_one_that_overtook_the_others_is_read(self):
        """GitHub does not promise in which order the sweeps of a group go. The second was made after the first, and
        played before it."""
        github = EachSweep(run_of())
        github.unlisted = {41}
        self.assertEqual(github.sweep("01:00:20", woken_by=(41, 1), own=(SWEEP + 1, 1)), [TO_COME.format(1), HELD])
        self.assertEqual(github.sweep("01:00:30", own=(SWEEP, 1)), [TO_COME.format(1), HELD])
        github.jobs = [job_of()]
        self.assertEqual((github.sweep("01:00:40"), github.started), ([STARTED, NONE], AGAIN))

    def test_the_one_that_looked_last_counts_beside_one_without_an_end(self):
        """The lists give the first as under way, though it ended, and the second as ended."""
        github = self.given(said(word("none", "01:30:00")), before="41/1")
        github.late = {SWEEP - 1: RUNNING}
        self.assertEqual((github.sweep("01:47:00"), github.started), ([NONE], []))
        self.assertEqual(github.heard(), [SWEEP - 1, SWEEP])

    def test_one_that_github_skipped_wrote_nothing(self):
        """The end of a run that starts nothing makes one."""
        github = self.given(said(word("41/1", "01:30:00")))
        github.forged.append(github.made(SWEEP + 1, "01:40:00", "skipped", said=[]))
        self.assertEqual((github.sweep("01:47:00"), github.started), ([STARTED, NONE], AGAIN))
        self.assertEqual(github.heard(), [SWEEP])

    def test_the_word_of_a_run_that_is_no_sweep_is_not_read(self):
        """A pull request can have this file, a branch called main, and any annotation."""
        for name, changed in (
            ("from a fork", {"event": "pull_request", "head_repository": "someone/r"}),
            ("from here", {"event": "pull_request"}),
            ("from another branch", {"head_branch": "claude/x"}),
        ):
            with self.subTest(name):
                github = self.given(said(word("41/1", "01:30:00")))
                theirs = github.made(SWEEP + 1, "01:40:00", said=[said(word("none", "01:40:00"))])
                github.forged.append({**theirs, **changed})
                self.assertEqual((github.sweep("01:47:00")[0], github.started), (STARTED, AGAIN))
                self.assertEqual(github.heard(), [SWEEP])


class ASweepWithoutALine(unittest.TestCase):
    """Then the one before it is read. The run 41 was left by that one, in whose line alone it is."""

    given, OLD = TheSweepThatIsRead.given, TheSweepThatIsRead.OLD

    def test_what_it_wrote_is_no_whole_line(self):
        """The runner cuts it, or GitHub cancelled the sweep or lost its machine before it."""
        others = [said(WHOLE, "Slow machines"), said(WHOLE, None)]
        for notes in ([], others, [said(WHOLE), said(WHOLE)], *([said(one)] for one in NO_LINES)):
            for ended in ("failure", "success"):
                with self.subTest(notes, ended=ended):
                    github = self.given(*notes, before="41/1", conclusion=ended)
                    self.assertEqual((github.sweep("01:47:00"), github.started), ([STARTED, NONE], AGAIN))
                    self.assertEqual((github.heard(), github.ended), ([SWEEP, SWEEP - 1], {True}))
                    # This one wrote its own.
                    self.assertEqual((github.sweep("01:48:00"), github.heard()), ([NONE], [SWEEP + 1]))

    def test_what_ended_since_that_one_looked_is_looked_at_again(self):
        """That one looked at 00:58, so at what ended from 23:58 on."""
        for ended, started in (("2026-12-19T23:58:00Z", AGAIN), ("2026-12-19T23:57:59Z", [])):
            with self.subTest(ended):
                github = self.given(conclusion="failure")
                github.runs[0]["updated_at"] = ended
                github.sweep("01:47:00")
                self.assertEqual(github.started, started)

    def test_github_refuses_what_it_wrote(self):
        """For good, or for a while. No sweep is red for it, or each would be from then on."""
        for asked in (
            f"actions/runs/{SWEEP}/attempts/1/jobs.+",
            f"check-runs/{SWEEP}1/annotations.+",
        ):
            with self.subTest(asked):
                github = self.given(said(word("none", "01:30:00")), before="41/1")
                github.silent = asked
                self.assertEqual(github.sweep("01:47:00"), [REFUSED.format(SWEEP), STARTED, NONE])
                self.assertEqual((github.started, github.ended), (AGAIN, {True}))
                self.assertEqual(github.sweep("01:48:00"), [NONE])

    def test_github_has_it_no_more(self):
        """Somebody deleted it, and a list has it still."""
        github = self.given(said(word("none", "01:30:00")), before="41/1")
        github.gone = {SWEEP}
        self.assertEqual(github.sweep("01:47:00"), [REFUSED.format(SWEEP), STARTED, NONE])
        # Now no list has it.
        github = self.given(said(word("none", "01:30:00")), before="41/1")
        github.unseen = {SWEEP}
        self.assertEqual((github.sweep("01:47:00"), github.started), ([STARTED, NONE], AGAIN))


class WhenNoLineCanBeThere(unittest.TestCase):
    """Then all that GitHub still runs again is looked at, once. The run 41 ended three weeks ago."""

    OLD = {"created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T01:00:00Z"}

    def github(self, *sweeps):
        github = EachSweep(run_of(**self.OLD), jobs=[job_of()])
        github.forged = [github.made(SWEEP + number, *sweep) for number, sweep in enumerate(sweeps)]
        for run in github.forged:
            run["said"] = []
        return github

    def test_there_is_no_sweep_before(self):
        github = self.github()
        self.assertEqual((github.sweep("01:47:00", own=(SWEEP, 1)), github.started), ([STARTED, NONE], AGAIN))

    def test_five_that_succeeded_and_wrote_nothing_are_of_a_program_that_never_does(self):
        """The first sweep of this program finds a hundred of those. GitHub has an hour to show what one wrote, and says
        nothing of a program by a sweep that failed. This one was made at 02:17."""
        nothing, cut, last = [], [said(WHOLE[:30])], SWEEP + 9
        for name, changed, heard in (
            ("all succeeded", {}, 5),
            ("the last is an hour old", {last: ("01:17:00", "success", nothing)}, 5),
            ("the last is younger", {last: ("01:17:01", "success", nothing)}, 6),
            ("the last failed", {last: ("01:00:00", "failure", nothing)}, 6),
            ("two failed", {last: ("01:00:00", "failure", nothing), last - 3: ("00:16:00", "failure", nothing)}, 7),
            ("the last wrote a part of a line", {last: ("01:00:00", "success", cut)}, 6),
            ("so did the fifth", {last - 4: ("00:15:00", "success", cut)}, 10),
            ("so did the first", {SWEEP: ("00:10:00", "success", cut)}, 5),
        ):
            with self.subTest(name):
                github = self.github(*[(f"00:{10 + number}:00", "success") for number in range(10)])
                for number, (made, ended, notes) in changed.items():
                    github.forged[number - SWEEP] = github.made(number, made, ended, said=notes)
                self.assertEqual((github.sweep("02:17:00"), github.started), ([STARTED, NONE], AGAIN))
                self.assertEqual(github.heard(), [last - number for number in range(heard)])

    def test_five_of_which_github_refuses_the_line_say_nothing_of_their_program(self):
        github = self.github(("00:10:00",), *[("00:20:00", "success")] * 5)
        github.runs = [run_of(**self.OLD)]
        github.of(SWEEP)["said"] = [said(word("none", "00:10:00"))]
        github.silent = f"check-runs/(?!{SWEEP}1/).+"
        self.assertEqual(len(github.sweep("02:17:00")), 6)
        self.assertEqual((github.started, github.heard()), ([], [SWEEP + number for number in range(5, -1, -1)]))

    def test_so_many_have_none_that_to_look_at_every_run_costs_less(self):
        for without, is_heard in ((50, True), (51, False)):
            with self.subTest(without):
                github = self.github(("00:10:00",), *[("00:20:00", "failure")] * without)
                github.runs = [run_of(**self.OLD)]
                github.of(SWEEP)["said"] = [said(word("41/1", "00:10:00"))]
                self.assertEqual((github.sweep("01:00:00"), github.started), ([STARTED, NONE], AGAIN))
                self.assertEqual(SWEEP in github.heard(), is_heard)
                self.assertEqual(len(github.heard()), 51)

    def test_it_ended_before_every_run_that_github_runs_again(self):
        """A sweep of thirty days ago can only have left what is as old."""
        last, before = SWEEP + 1, SWEEP
        for kind, old, younger in (
            ("failure", [last], [last, before]),
            ("skipped", [], [before]),
            (None, [last, before], [last, before]),
        ):
            for ended, heard in (("2026-11-20T01:47:00Z", old), ("2026-11-20T01:47:01Z", younger)):
                with self.subTest(kind, ended=ended):
                    github = self.github(("00:10:00", "failure"), ("00:20:00", kind))
                    github.of(last)["created_at"], github.of(before)["created_at"] = ended, "2026-11-20T00:00:00Z"
                    github.sweep("01:47:00")
                    self.assertEqual((github.started, github.heard()), (AGAIN, heard))

    def test_thirty_days_are_looked_at_once(self):
        github = self.github(("00:10:00", "failure"))
        github.sweep("01:00:00")
        github.runs[0]["run_attempt"], github.paths = 2, []
        self.assertEqual(github.sweep("01:01:00"), [NONE])
        self.assertEqual(github.heard(), [SWEEP + 1])


class ASweepThatIsStartedAgain(unittest.TestCase):
    """The lists have the last attempt of a run alone, and what the one before it wrote is under its own."""

    def test_the_second_attempt_reads_what_the_first_left(self):
        github = holding()
        self.assertEqual((github.sweep("01:00:40", own=(SWEEP, 2)), github.started), ([STARTED, NONE], AGAIN))

    def test_so_it_does_when_github_still_gives_the_first_as_it_was_before_it_began(self):
        github = holding()
        github.late, github.behind = {SWEEP: "queued"}, {SWEEP}
        self.assertEqual((github.sweep("01:00:40", own=(SWEEP, 2)), github.started), ([STARTED, NONE], AGAIN))

    def test_the_sweep_before_is_read_when_github_has_none_of_its_attempts(self):
        """Somebody deleted it, and a list has it still, with its second attempt."""
        github = TheSweepThatIsRead().given(said(word("none", "01:30:00")), before="41/1", run_attempt=2)
        github.gone = {SWEEP}
        self.assertEqual(github.sweep("01:47:00"), [REFUSED.format(SWEEP), STARTED, NONE])
        self.assertEqual((github.started, github.heard()), (AGAIN, [SWEEP, SWEEP - 1]))

    def test_another_sweep_reads_the_first_when_the_second_wrote_nothing(self):
        """What the first says is not taken for a word of the second: a run that ended since is looked at."""
        github = holding()
        github.runs.append(run_of(id=42, updated_at="2026-12-20T01:30:00Z"))
        github.jobs.append(job_of(id=420, run=42))
        again = github.made(SWEEP, "01:00:09", None, run_attempt=2, status=RUNNING, said=[])
        github.forged.append({**again, "run_started_at": "2026-12-20T03:00:00Z", "updated_at": "2026-12-20T03:00:00Z"})
        started = "run 42: GitHub gave a job no machine: attempt 2 started"
        self.assertEqual(github.sweep("03:00:40", own=(SWEEP + 1, 1)), [STARTED, started, NONE])
        self.assertEqual(github.heard(), [SWEEP, SWEEP])

    def test_github_refuses_the_attempt_before(self):
        github = holding()
        github.silent = f"actions/runs/{SWEEP}/attempts/1"
        self.assertEqual(github.sweep("01:00:40", own=(SWEEP, 2)), [REFUSED.format(SWEEP), NONE])
        self.assertEqual((github.started, github.ended, github.heard()), ([], {True}, [SWEEP - 1]))

    def test_it_is_the_last_by_its_end(self):
        """It keeps its place among the runs of the file, and others were made since. It holds a run that none of those
        has."""
        for ended, started in (("01:31:00", AGAIN), ("01:30:00", []), ("01:29:59", [])):
            with self.subTest(ended):
                github = TheSweepThatIsRead().given(said(word("none", "01:30:00")))
                [again] = [run for run in github.forged if run["id"] == SWEEP - 1]
                again.update(run_attempt=2, updated_at=f"2026-12-20T{ended}Z")
                again["said"] = [said(word("41/1", "01:29:00"))]
                self.assertEqual((github.sweep("01:47:00")[-1], github.started), (NONE, started))

    def test_one_with_many_after_it_does_nothing(self):
        """The next sweep reads the last hundred runs of the file, so it would not hear of what this one did."""
        for since, lines in (
            (49, [STARTED, NONE]),
            (50, [RETRY.OLD, HELD]),
            (150, [RETRY.OLD, HELD]),
        ):
            with self.subTest(since):
                github = holding()
                [line] = [note["message"] for note in github.of(SWEEP)["said"] if note["title"] == PAST.READS_AGAIN]
                for number in range(1, since + 1):
                    github.forged.append(github.made(SWEEP + number, "01:00:20", "skipped", said=[]))
                github.last = None
                self.assertEqual((github.sweep("01:00:40", own=(SWEEP, 2)), github.ended), (lines, {True}))
                self.assertEqual(github.started, AGAIN if since < 50 else [])
                [mine] = [note["message"] for note in github.said if note["title"] == PAST.READS_AGAIN]
                self.assertEqual(mine == line, since >= 50)
                self.assertEqual(any(path.startswith("actions/runs?") for path in github.paths), since < 50)

    def test_so_many_after_it_without_a_line_leave_the_work_to_it(self):
        """No sweep says what was dealt with, so none did it."""
        github = holding()
        github.unlisted = set()
        for number in range(-1, 51):
            github.forged = [run for run in github.forged if run["id"] != SWEEP + number]
            github.forged.append(github.made(SWEEP + number, "01:00:20", "failure", said=[]))
        github.last = None
        self.assertEqual((github.sweep("01:00:40", own=(SWEEP, 2)), github.started), ([STARTED, NONE], AGAIN))


class WhatIsAsked(unittest.TestCase):
    def test_the_pages_are_read_until_a_line_is_there(self):
        """GitHub skipped each that came since. This one is on the first page too."""
        for skipped, pages in ((98, 1), (99, 2), (198, 2), (199, 3)):
            with self.subTest(skipped):
                github = holding()
                for number in range(1, skipped + 1):
                    github.forged.append(github.made(SWEEP + number, "01:00:20", "skipped", said=[]))
                self.assertEqual((github.sweep("01:00:40"), github.started), ([STARTED, NONE], AGAIN))
                asked = [f"actions/workflows/job-retry.yml/runs?per_page=100&page={1 + page}" for page in range(pages)]
                self.assertEqual([path for path in github.paths if "job-retry" in path], asked)

    def test_a_sweep_that_two_pages_have_is_read_once(self):
        """A run of the file is made between the two requests, so the last one of the first page is on the second."""
        github = holding()
        github.of(SWEEP)["said"] = []
        for number in range(1, 99):
            github.forged.append(github.made(SWEEP + number, "01:00:20", "skipped", said=[]))
        given = github.sweeps

        def sweeps(asked):
            found = given(asked)
            github.forged.append(github.made(SWEEP + 200, "01:00:41", "skipped", said=[]))
            return found

        github.sweeps = sweeps
        self.assertEqual(github.sweep("01:00:40", own=(SWEEP + 99, 1))[-1], NONE)
        self.assertEqual(github.heard(), [SWEEP, SWEEP - 1])

    def test_no_page_comes_after_one_that_is_not_full(self):
        github = WhenNoLineCanBeThere().github(*[("00:10:00", "failure")] * 3)
        github.sweep("01:47:00")
        self.assertEqual(len([path for path in github.paths if "job-retry" in path]), 1)

    def test_the_whole_commands(self):
        asked = []
        ours = {"id": 51, "run_attempt": 3, "status": "completed", "conclusion": "success", "event": "workflow_run"}
        ours |= {"head_branch": "main", "head_repository": REPO, "updated_at": "2026-12-20T01:01:00Z"}

        def answers(arguments):
            asked.append(arguments)
            told = json.dumps(said(word("41/1", "01:00:51")))
            return {
                "actions/workflows/job-retry.yml/runs?per_page=100&page=1": json.dumps(ours),
                "actions/runs/60/attempts/1": '{"status": "completed", "conclusion": "skipped", "id": 60, '
                '"run_attempt": 1, "updated_at": "2026-12-20T01:10:00Z"}',
                "actions/runs/51/attempts/3/jobs?per_page=100": '{"id": 510}',
                "check-runs/510/annotations?per_page=100": '{"title": "Job retry", "message": "7/1"}\n' + told,
            }[arguments[0].removeprefix("repos/o/r/")]

        past = PAST.Past(answers, REPO, (60, 2), datetime.fromisoformat("2026-12-20T01:17:00+00:00"))
        self.assertEqual(past.last_word(), PAST.Word(at("01:00:51"), {41: PAST.Left(1)}, {}))
        fields = "{id, run_attempt, status, conclusion, updated_at, event, head_branch"
        fields += ", head_repository: .head_repository.full_name}"
        listed = "repos/o/r/actions/workflows/job-retry.yml/runs?per_page=100&page=1"
        note = ".[] | {title, message, path, start_line, annotation_level}"
        self.assertEqual(
            asked,
            [
                [listed, "--jq", f".workflow_runs[] | {fields}"],
                ["repos/o/r/actions/runs/60/attempts/1", "--jq", "{" + PAST.numbered.__globals__["FIELDS"] + "}"],
                ["repos/o/r/actions/runs/51/attempts/3/jobs?per_page=100", "--jq", ".jobs[] | {id}"],
                ["repos/o/r/check-runs/510/annotations?per_page=100", "--jq", note],
            ],
        )


if __name__ == "__main__":
    unittest.main()

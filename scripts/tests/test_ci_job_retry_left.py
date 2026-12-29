"""What a sweep leaves to the next one (scripts/ci_past_sweeps.py, ADR-0061): each run that it holds, by its number.

A list of GitHub can lack a run that has ended for some seconds. A run that is held is therefore read by its number,
whatever the lists have, until a sweep has dealt with it."""

import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
from test_ci_job_retry import LEAVES, NONE, PAST, REPO, SHA, SWEEP, at  # noqa: E402
from test_ci_job_retry import job_of, lost, pull, run_of, word  # noqa: E402
from test_ci_job_retry_listed import AGAIN, HELD, STARTED, TO_COME  # noqa: E402
from test_ci_newer_run import Sweeps, pipeline_of  # noqa: E402

YESTERDAY = "2026-12-19T00:00:00Z"
OLDER = "run 41: GitHub still gives it as it was before the end of attempt {}: the next sweep reads it again"
NO_MORE = "run {}: {}: GitHub runs it again no more, a person starts a new run"
WAITS = (
    "run 5: GitHub gave a job no machine: waits for the end of run 9, which may be of the same pull request",
    f"{LEAVES}5/1",
)


def said(message, title="Next sweep reads again"):
    """An annotation, as GitHub gives it."""
    return {"title": title, "message": message, "path": ".github"}


class WhatItNames(unittest.TestCase):
    def test_each_run_that_it_holds_by_its_number_and_its_attempt(self):
        held = [run_of(id=12), run_of(id=3, run_attempt=4), run_of()]
        github = Sweeps(*held, run_of(id=2), jobs=[job_of(run=2, id=20)], pulls=[])
        self.assertEqual(github.sweep("01:00:09")[-1], f"{LEAVES}3/4 12/1 41/1")
        self.assertEqual(github.started, ["jobs/20/rerun"])
        self.assertEqual(github.sweep("01:59:59")[-1], f"{LEAVES}3/4 12/1 41/1")

    def test_more_than_a_line_can_hold_are_not_left_in_silence(self):
        """The runner cuts a longer line. The program says that it did not leave each, and the next sweep reads the line
        of the one before: it looks at each of them again."""
        github = Sweeps(*(run_of(id=51_000_000_001 + number) for number in range(293)), jobs=[], pulls=[])
        before = {"id": SWEEP - 1, "event": "schedule", "conclusion": "success", "head_branch": "main"}
        before |= {"head_repository": REPO, "created_at": "2026-12-20T00:58:00Z", "said": [said(word("41/1"))]}
        github.forged = [before]
        github.last = "2026-12-20T00:58:30Z"
        lines = github.sweep("01:00:09")
        told = "::error title=Job retry::293 runs wait, and one line cannot name them"
        self.assertEqual((github.ended, len(lines), lines[-1]), ({True, False}, 294, told))
        github.runs, github.jobs = [run_of(updated_at="2026-12-19T01:00:00Z", created_at=YESTERDAY)], [job_of()]
        self.assertEqual(github.sweep("02:00:09"), [STARTED, NONE])

    def test_a_line_holds_what_the_runner_keeps(self):
        # source: 4096 is the limit of the runner (scripts/ci_past_sweeps.py, MESSAGE).
        looked, about = at("02:00:00"), "; looked at 2026-12-20T02:00:00Z; dealt with none"
        for more, length in ((0, 4045), (2, 4047)):
            left = {51_000_000_001 + number: 10 if number < more else 1 for number in range(289)}
            line = self.leaves(left, looked)
            self.assertEqual((len(line), line.endswith(about)), (length + len(LEAVES) + len(about), True))
        self.assertIsNone(self.leaves({number: 10 if number > 51_000_000_286 else 1 for number in left}, looked))
        for wait, most in ((None, 289), (looked, 98)):
            for count in (most, most + 1):
                left = {51_000_000_001 + number: PAST.Left(1, wait) for number in range(count)}
                self.assertEqual(PAST.leaves(PAST.Word(looked, left, {})) is None, count > most, count)

    def test_what_is_left_comes_before_what_was_dealt_with(self):
        """The ends that came first give way: the next sweep looks into one that is not named again, and loses none."""
        ends = {number: PAST.End(1, at(f"01:{number:02}:00")) for number in (3, 1, 2)}
        looked, whole = at("02:00:00"), "1/1/2026-12-20T01:01:00Z 2/1/2026-12-20T01:02:00Z 3/1/2026-12-20T01:03:00Z"
        for wide, dealt in (
            *((3977, whole), (3978, whole[25:]), (4002, whole[25:]), (4003, whole[50:])),
            *((4027, whole[50:]), (4028, "none")),
        ):
            with self.subTest(wide):
                # One attempt of so many digits takes the place of many runs.
                line = self.leaves({7: 10 ** (wide - 3)}, looked, ends)
                self.assertTrue(line.endswith(f"; dealt with {dealt}"), line[-90:])

    def test_an_end_is_named_while_the_next_sweep_could_look_at_it(self):
        """It looks at those that came since an hour before this one looked."""
        for ended, dealt in (("01:00:00", "9/2/2026-12-20T01:00:00Z"), ("00:59:59", "none")):
            line = self.leaves({}, at("02:00:00"), {9: PAST.End(2, at(ended))})
            self.assertEqual(line, f"{LEAVES}none; looked at 2026-12-20T02:00:00Z; dealt with {dealt}")

    @staticmethod
    def leaves(left, looked, dealt=()):
        return PAST.leaves(PAST.Word(looked, {number: PAST.Left(one) for number, one in left.items()}, dict(dealt)))


class ARunThatNoListHas(unittest.TestCase):
    def test_one_that_is_held_is_read_by_its_number(self):
        """The sweep after the one that it woke still gets a list without it."""
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.unlisted = {41}
        self.assertEqual(github.sweep("01:00:09", woken_by=(41, 1)), [TO_COME.format(1), HELD])
        self.assertEqual(github.sweep("01:00:40"), [TO_COME.format(1), HELD])
        github.jobs = [job_of()]
        self.assertEqual((github.sweep("01:17:00"), github.started), ([STARTED, NONE], AGAIN))
        self.assertEqual((github.sweep("01:18:00"), github.started), ([NONE], AGAIN))

    def test_one_that_was_started_beside_one_that_is_held_is_started_once(self):
        """The list still says that it ended, and what is held is read by its number alone. GitHub refuses a run that
        goes on, and that sweep would end red."""
        github = Sweeps(run_of(updated_at="2026-12-20T00:59:00Z"), run_of(id=42), jobs=[], pulls=[])
        github.jobs, github.last = [job_of(id=420, run=42)], "2026-12-20T00:58:00Z"
        started = "run 42: GitHub gave a job no machine: attempt 2 started"
        self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(1), started, HELD])
        self.assertEqual(github.sweep("01:00:12"), [TO_COME.format(1), HELD])
        self.assertEqual((github.started, github.ended), (["jobs/420/rerun"], {True}))

    def test_one_that_is_given_as_it_was_before_its_end_is_left_to_the_next_sweep(self):
        """Another sweep began after its end, on a list that lacked it, and succeeded."""
        for name, given, attempt in (
            ("it goes on", {"conclusion": None}, 1),
            ("the attempt before", {"run_attempt": 1}, 2),
            ("it goes on, at that attempt", {"conclusion": None, "run_attempt": 2}, 2),
        ):
            with self.subTest(name):
                now = {"run_attempt": attempt, "conclusion": "failure"}
                github = Sweeps(run_of(**{**now, **given}), jobs=[job_of()], pulls=[])
                github.unlisted, github.last = {41}, "2026-12-20T01:00:05Z"
                held = [OLDER.format(attempt), f"{LEAVES}41/{attempt}"]
                self.assertEqual(github.sweep("01:00:09", woken_by=(41, attempt)), held)
                self.assertEqual(github.sweep("01:17:00"), held)
                github.change(41, **now)
                self.assertEqual((github.sweep("02:17:00")[-1], github.started), (NONE, AGAIN))

    def test_one_of_which_the_end_never_comes_is_told_to_a_person(self):
        """GitHub starts a run again for 30 days."""
        github = Sweeps(run_of(conclusion=None, created_at="2026-11-20T01:01:00Z"), jobs=[job_of()], pulls=[])
        self.assertEqual(github.sweep("01:00:09", woken_by=(41, 1)), [OLDER.format(1), HELD])
        told = "run 41: GitHub never gave the end of attempt 1: a person looks at it"
        self.assertEqual(github.sweep("01:01:00"), [told, NONE])
        self.assertEqual((github.sweep("01:17:00"), github.started), ([NONE], []))

    def test_one_that_is_gone_is_let_go(self):
        """Somebody deleted it. No sweep fails for it, or each would from then on."""
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.sweep("01:00:09")
        github.runs, github.jobs = [run_of(id=42)], [job_of(id=420, run=42)]
        started = "run 42: GitHub gave a job no machine: attempt 2 started"
        github.last = "2026-12-20T01:00:00Z"
        self.assertEqual(github.sweep("01:17:00"), ["run 41: GitHub has it no more", started, NONE])

    def test_one_that_somebody_started_again_is_left_to_its_own_end(self):
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.sweep("01:00:09")
        github.change(41, run_attempt=2, conclusion=None)
        self.assertEqual(github.sweep("01:01:00"), [NONE])
        # The end of that attempt starts a sweep of its own, which reads the run once though it is left to it too.
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.sweep("01:00:09")
        github.change(41, run_attempt=2, conclusion=None)
        for woken_by in ((41, 2), (41, 1), None):
            github.asked = []
            self.assertEqual(github.sweep("01:01:00", woken_by=woken_by), [OLDER.format(2), f"{LEAVES}41/2"])
            self.assertEqual(github.asked.count("actions/runs/41"), 1)


class ASweepThatEndsRed(unittest.TestCase):
    """Another sweep began after the end of the run 41, on a list that lacked it."""

    def test_each_run_that_it_could_not_deal_with_is_read_again_by_its_number(self):
        """And so is each that it holds, though that is no failure."""
        github = Sweeps(run_of(), run_of(id=42), jobs=[job_of(id=420, run=42)], pulls=[])
        github.unlisted, github.refused, github.last = {41, 42}, ["actions/jobs/420/rerun"], "2026-12-20T01:00:05Z"
        failed, left = (
            "::error title=Job retry::run 42: CalledProcessError",
            f"{LEAVES}42/1/refused/2026-12-20T01:00:09Z",
        )
        self.assertEqual(github.sweep("01:00:09", woken_by=(42, 1)), [failed, left])
        self.assertEqual((github.ended, github.ended_as), ({True, False}, "failure"))
        self.assertEqual(github.sweep("01:00:40", woken_by=(41, 1))[-1], left.replace("42/1", "41/1 42/1"))
        github.refused, github.jobs = [], [job_of(), *github.jobs]
        self.assertEqual(github.sweep("01:17:00")[-1], NONE)
        self.assertEqual((github.started, github.ended), ([*AGAIN, "jobs/420/rerun"], {True}))

    def test_one_that_a_list_gave_is_left_with_its_attempt(self):
        github = Sweeps(run_of(run_attempt=3), jobs=[job_of()], pulls=[])
        github.refused = ["actions/jobs/410/rerun"]
        failed = "::error title=Job retry::run 41: CalledProcessError"
        self.assertEqual(github.sweep("01:00:09"), [failed, f"{LEAVES}41/3/refused/2026-12-20T01:00:09Z"])


class TheThirtyDaysOfGitHub(unittest.TestCase):
    """GitHub starts a run again for 30 days, and then a person has to."""

    def test_a_run_that_is_held_until_then_is_told_to_a_person_once(self):
        github = Sweeps(pipeline_of(7, 5, "failure", created_at="2026-11-20T10:00:00Z"), pipeline_of(None, 9, None))
        for now in ("01:00:09", "09:59:00"):
            self.assertEqual(github.sweep(now), list(WAITS))
        self.assertEqual(github.sweep("10:17:00"), [NO_MORE.format(5, "GitHub gave a job no machine"), NONE])
        self.assertEqual((github.sweep("11:17:00"), github.started), ([NONE], []))

    def test_so_is_one_whose_wait_was_over_long_before(self):
        """What counts is when it would start, and not when its wait ended."""
        job = lost(run=5)
        old = {"created_at": "2026-11-20T10:00:00Z", "updated_at": "2026-11-20T11:00:00Z", "run_attempt": 2}
        github = Sweeps(pipeline_of(7, 5, "failure", **old), pipeline_of(None, 9, None), jobs=[job])
        after = "/after/2026-11-20T12:00:00Z"
        github.said = [said(word("5/2" + after))]
        waits = WAITS[0].replace("gave a job no machine", "lost a job again")
        self.assertEqual(github.sweep("09:59:00"), [waits, f"{LEAVES}5/2{after}"])
        self.assertEqual(github.sweep("10:17:00"), [NO_MORE.format(5, "GitHub lost a job again"), NONE])
        self.assertEqual((github.ended, github.started), ({True}, []))

    def test_so_is_one_whose_end_started_no_sweep(self):
        """It ended after the last sweep, and was 30 days old before this one."""
        github = Sweeps(jobs=[job_of()], pulls=[])
        github.sweep("01:00:09")
        github.runs.append(run_of(created_at="2026-11-20T01:30:00Z", updated_at="2026-12-20T01:10:00Z"))
        self.assertEqual(github.sweep("05:00:00"), [NO_MORE.format(41, "GitHub gave a job no machine"), NONE])
        self.assertEqual((github.sweep("09:00:00"), github.started), ([NONE], []))

    def test_a_run_goes_on_for_thirty_five_days_at_most(self):
        """So one that ended since the hour before the last sweep looked was made after that, and no older one is asked
        for."""
        name = NO_MORE.format(41, "GitHub gave a job no machine")
        for made, told in (("2026-11-15T00:00:09Z", [name]), ("2026-11-15T00:00:08Z", [])):
            with self.subTest(made):
                github = Sweeps(jobs=[job_of()], pulls=[])
                github.sweep("01:00:09")
                github.runs.append(run_of(created_at=made, updated_at="2026-12-20T01:10:00Z"))
                self.assertEqual(github.sweep("05:00:00"), [*told, NONE])

    def test_a_sweep_that_knows_of_none_before_names_what_ended_in_that_time(self):
        """A person is told of a run that GitHub starts again no more, and of none that ended before."""
        for ended, told in (
            ("2026-11-20T01:00:00Z", [NO_MORE.format(41, "GitHub gave a job no machine")]),
            ("2026-11-20T00:59:59Z", []),
        ):
            with self.subTest(ended):
                github = Sweeps(run_of(created_at="2026-11-19T01:00:00Z", updated_at=ended), jobs=[job_of()], pulls=[])
                github.last = None
                self.assertEqual((github.sweep("01:00:00"), github.started), ([*told, NONE], []))
                self.assertEqual(github.ended, {True})


class ARunThatWaitsForAnother(unittest.TestCase):
    def test_it_is_read_by_its_number_too(self):
        """The first list of a sweep lacks it, and the next one deals with it as soon as the other has ended."""
        github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None), pulls=[pull(SHA)])
        github.unlisted = {5}
        self.assertEqual(github.sweep("01:00:09", woken_by=(5, 1)), list(WAITS))
        self.assertEqual(github.sweep("01:00:40"), list(WAITS))
        github.change(9, conclusion="success")
        self.assertEqual((github.sweep("01:17:00")[-1], github.started), (NONE, AGAIN))


if __name__ == "__main__":
    unittest.main()

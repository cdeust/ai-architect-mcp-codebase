"""What a sweep leaves to the next one (scripts/ci_ended_runs.py, ADR-0061): each run that it holds, by its number.

A list of GitHub can lack a run that has ended for some seconds. A run that is held is therefore read by its number,
whatever the lists have, until a sweep has dealt with it."""

import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
from test_ci_job_retry import ENDED, LEAVES, NONE, REPO, SHA, SWEEP  # noqa: E402
from test_ci_job_retry import job_of, lost, pull, run_of, silent  # noqa: E402
from test_ci_job_retry_listed import AGAIN, HELD, STARTED, TO_COME  # noqa: E402
from test_ci_newer_run import Sweeps, pipeline_of  # noqa: E402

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
        self.assertEqual(github.sweep("02:00:09")[-1], f"{LEAVES}3/4 12/1 41/1")

    def test_more_than_a_line_can_hold_are_not_left_in_silence(self):
        """The runner cuts a longer line, and a run would be lost with it. The next sweep then reads all, and the
        program says that it did not deal with each."""
        github = Sweeps(*(run_of(id=51_000_000_001 + number) for number in range(293)), jobs=[], pulls=[])
        lines = github.sweep("01:00:09")
        told = "::error title=Job retry::293 runs wait, and one line cannot name them"
        self.assertEqual((github.ended, len(lines), lines[-1]), ({True, False}, 294, told))
        github.runs = [run_of(updated_at="2026-12-01T01:00:00Z", created_at="2026-12-01T00:00:00Z")]
        github.jobs = [job_of()]
        self.assertEqual(github.sweep("01:17:00"), [STARTED, NONE])

    def test_a_line_holds_what_the_runner_keeps(self):
        # source: 4096 is the limit of the runner (scripts/ci_ended_runs.py, MESSAGE).
        for more, length in ((0, 4087), (9, 4096)):
            line = ENDED.leaves({51_000_000_001 + number: 10 if number < more else 1 for number in range(292)})
            self.assertEqual(len(line.removeprefix(LEAVES)), length)
        self.assertIsNone(ENDED.leaves({51_000_000_001 + number: 10 if number < 10 else 1 for number in range(292)}))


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
        failed = "::error title=Job retry::run 42: CalledProcessError"
        self.assertEqual(github.sweep("01:00:09", woken_by=(42, 1)), [failed, f"{LEAVES}42/1"])
        self.assertEqual(github.sweep("01:00:40", woken_by=(41, 1)), [TO_COME.format(1), failed, f"{LEAVES}41/1 42/1"])
        self.assertEqual((github.ended, github.ended_as), ({True, False}, "failure"))
        github.refused, github.jobs = [], [job_of(), *github.jobs]
        self.assertEqual(github.sweep("01:17:00")[-1], NONE)
        self.assertEqual((github.started, github.ended), ([*AGAIN, "jobs/420/rerun"], {True}))

    def test_one_that_a_list_gave_is_left_with_its_attempt(self):
        github = Sweeps(run_of(run_attempt=3), jobs=[job_of()], pulls=[])
        github.refused = ["actions/jobs/410/rerun"]
        failed = "::error title=Job retry::run 41: CalledProcessError"
        self.assertEqual(github.sweep("01:00:09"), [failed, f"{LEAVES}41/3"])

    def test_one_that_stopped_before_its_last_line_left_no_word(self):
        """GitHub lost its machine, or did not answer it for the lists. So all is read, once."""
        for ended_as in ("failure", "cancelled"):
            with self.subTest(ended_as):
                github = Sweeps(run_of(), jobs=[job_of()], pulls=[])
                github.last, github.ended_as, github.said = "2026-12-20T01:00:05Z", ended_as, []
                self.assertEqual((github.sweep("01:17:00"), github.started), ([STARTED, NONE], AGAIN))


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
        github.said = [said("5/2")]
        waits = WAITS[0].replace("gave a job no machine", "lost a job again")
        self.assertEqual(github.sweep("09:59:00"), [waits, f"{LEAVES}5/2"])
        self.assertEqual(github.sweep("10:17:00"), [NO_MORE.format(5, "GitHub lost a job again"), NONE])
        self.assertEqual((github.ended, github.started), ({True}, []))

    def test_so_is_one_whose_end_started_no_sweep(self):
        """It ended after the last sweep, and was 30 days old before this one."""
        github = Sweeps(jobs=[job_of()], pulls=[])
        github.sweep("01:00:09")
        github.runs.append(run_of(created_at="2026-11-20T01:30:00Z", updated_at="2026-12-20T01:10:00Z"))
        self.assertEqual(github.sweep("05:00:00"), [NO_MORE.format(41, "GitHub gave a job no machine"), NONE])
        self.assertEqual((github.sweep("09:00:00"), github.started), ([NONE], []))

    def test_a_sweep_that_knows_of_none_before_names_what_ended_or_had_its_turn_in_that_time(self):
        """A person is told of a run that GitHub started again no more, and of none that ended before."""
        at_first = {"created_at": "2026-11-19T01:00:00Z"}
        machine, silence = "GitHub gave a job no machine", "a job got no answer"
        for name, job, ended, told in (
            ("it ended since", job_of(), "2026-11-20T01:00:00Z", [NO_MORE.format(41, machine)]),
            ("it ended before", job_of(), "2026-11-20T00:59:59Z", []),
            ("its wait ended since", silent(), "2026-11-19T13:00:01Z", [NO_MORE.format(41, silence)]),
            ("its wait ended before", silent(), "2026-11-19T13:00:00Z", []),
        ):
            with self.subTest(name):
                github = Sweeps(run_of(**at_first, updated_at=ended), jobs=[job], pulls=[])
                github.last = None
                self.assertEqual((github.sweep("01:00:00"), github.started), ([*told, NONE], []))
                self.assertEqual(github.ended, {True})


class WhichSweepIsTheLast(unittest.TestCase):
    """The run 41 ended at 01:00, and the last sweep began at 01:30."""

    MADE = {"id": SWEEP + 1, "event": "schedule", "conclusion": "success", "head_branch": "main"}
    MADE |= {"head_repository": REPO, "created_at": "2026-12-20T01:40:00Z"}

    @staticmethod
    def told(*notes, **changed):
        """A GitHub on which the last sweep wrote this."""
        github = Sweeps(run_of(**changed), jobs=[job_of()], pulls=[])
        github.last, github.said = "2026-12-20T01:30:00Z", list(notes)
        return github

    def test_a_run_that_ended_while_the_last_one_worked_is_new_to_this_one(self):
        """That one wrote its last line some seconds after it began."""
        github = self.told(said("none"), updated_at="2026-12-20T01:30:02Z")
        self.assertEqual((github.sweep("01:47:00")[0], github.started), (STARTED, AGAIN))

    def test_it_reads_the_runs_that_are_left_to_it(self):
        for name, notes, expected in (
            ("none", [said("none")], []),
            ("the run", [said("41/1")], AGAIN),
            ("another, which is gone", [said("4/1")], []),
            ("among others", [said("Slow", "machines"), said("4/1 41/1 5/3"), said("b", None)], AGAIN),
        ):
            with self.subTest(name):
                github = self.told(*notes)
                self.assertEqual((github.sweep("01:47:00")[-1], github.started), (NONE, expected))

    def test_a_sweep_whose_word_cannot_be_read_is_taken_for_none(self):
        """It may have held a run. So all that GitHub still runs again is read, once."""
        old = {"created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T01:00:00Z"}
        for name, notes in (
            ("no annotation", []),
            ("others", [said("none", "Slow machines"), said("none", None)]),
            ("no number", [said("41")]),
            ("cut in the middle", [said("4/1 5/")]),
            ("more than a number", [said("4/1x")]),
            ("nothing", [said("")]),
            ("two of them", [said("none"), said("none")]),
        ):
            with self.subTest(name):
                github = self.told(*notes, **old)
                self.assertEqual((github.sweep("01:47:00"), github.started), ([STARTED, NONE], AGAIN))
                # This one wrote its own, so the next one reads no more than it has to.
                github.asked = []
                self.assertEqual(github.sweep("02:17:00"), [NONE])
                self.assertEqual([path for path in github.asked if "/jobs?" in path], [])

    def test_the_word_of_a_run_that_is_no_sweep_is_not_read(self):
        """A pull request can have this file, a branch called main, and any annotation."""
        for name, changed in (
            ("from a fork", {"event": "pull_request", "head_repository": "someone/r"}),
            ("from here", {"event": "pull_request"}),
        ):
            with self.subTest(name):
                github = self.told(said("41/1"))
                # That one says that it holds none.
                github.forged = [{**self.MADE, **changed}]
                self.assertEqual((github.sweep("01:47:00")[0], github.started), (STARTED, AGAIN))

    def test_one_that_the_lists_still_give_as_under_way_is_the_last(self):
        """It ended some seconds ago, and the list of the sweeps can be as late as any other."""
        github = self.told(said("41/1"))
        github.forged = [{**self.MADE, "id": SWEEP - 1, "created_at": "2026-12-20T01:29:00Z"}]
        github.late = {SWEEP}
        self.assertEqual((github.sweep("01:47:00")[0], github.started), (STARTED, AGAIN))

    def test_one_that_a_list_has_and_github_has_no_more_is_passed_over(self):
        """Somebody deleted it. The one before it is the last."""
        github = self.told(said("41/1"))
        github.forged = [{**self.MADE, "conclusion": None}]
        github.gone = {SWEEP + 1}
        self.assertEqual((github.sweep("01:47:00")[0], github.started), (STARTED, AGAIN))

    def test_one_that_a_person_started_again_is_the_last_by_its_end(self):
        """It keeps the time at which it was made, and other sweeps began since. It holds a run that none of those
        has."""
        again = {**self.MADE, "id": SWEEP - 1, "said": [said("41/1")], "created_at": "2026-12-20T01:29:00Z"}
        github = self.told(said("none"))
        github.forged = [{**again, "updated_at": "2026-12-20T01:45:00Z"}]
        self.assertEqual((github.sweep("01:47:00")[0], github.started), (STARTED, AGAIN))
        # Of two that ended in one second, the one that was made last.
        for number, started in ((SWEEP - 1, []), (SWEEP + 1, AGAIN)):
            with self.subTest(number):
                github = self.told(said("none"))
                github.forged = [{**again, "id": number, "updated_at": github.last}]
                self.assertEqual((github.sweep("01:47:00")[-1], github.started), (NONE, started))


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

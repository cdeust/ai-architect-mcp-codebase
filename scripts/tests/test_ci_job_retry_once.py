"""Each run that ended badly is dealt with, and once, over many sweeps (scripts/ci_job_retry.py, ADR-0061).

GitHub is late in its lists, refuses an answer, or refuses for good. A person starts an old sweep again. Two sweeps look
at the same time of the same lists. No run is passed over for it, none is started twice, and nobody is told twice."""

import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
from test_ci_job_retry import SWEEP, job_of, run_of, silent  # noqa: E402
from test_ci_job_retry_before import EachSweep  # noqa: E402
from test_ci_job_retry_left import NO_MORE  # noqa: E402
from test_ci_job_retry_listed import AGAIN, STARTED, TO_COME  # noqa: E402

UNTIL_TWO = "run 41: a job got no answer: runs again after 2026-12-20T02:00:00Z"
ANSWERS = "run 41: a job got no answer: attempt 2 started"
TOO_OLD = NO_MORE.format(41, "GitHub gave a job no machine")


def told(github, now, **how):
    """What a sweep says of the runs: all but its last line, which is for the next one."""
    return github.sweep(now, **how)[:-1]


def closed(ended="01:00:00", **changed):
    """A GitHub with a run that it started again fifty times, and starts again no more: a person is told."""
    run = run_of(**{"run_attempt": 51, "updated_at": f"2026-12-20T{ended}Z", **changed})
    return EachSweep(run, jobs=[job_of()])


class ARunThatWasDealtWith(unittest.TestCase):
    def test_a_person_is_told_of_it_once(self):
        """However often a sweep comes, and the lists have the run all the time. So it is of one that lasted for more
        than the thirty days in which GitHub starts a run again."""
        for ended, changed in (
            ("01:00:00", {}),
            ("00:59:00", {}),
            ("00:59:00", {"created_at": "2026-11-19T01:00:00Z", "run_attempt": 2}),
        ):
            with self.subTest(ended, **changed):
                github = closed(ended, **changed)
                self.assertEqual(told(github, "01:00:00"), [TOO_OLD])
                for now in ("01:00:00", "01:00:30", "01:30:00", "01:59:59", "02:00:00", "02:00:30", "03:17:00"):
                    self.assertEqual(told(github, now), [], now)
                self.assertEqual((github.started, github.ended), ([], {True}))

    def test_one_that_ends_while_a_sweep_works_is_started_once(self):
        """The list of that sweep has it, though it ended after the sweep began. For some seconds more GitHub gives it
        as it was before it was started again, and it refuses a second start: that sweep would end red."""
        github = EachSweep(run_of(updated_at="2026-12-20T01:00:12Z"), jobs=[job_of()])
        self.assertEqual(told(github, "01:00:09"), [STARTED])
        for now in ("01:00:20", "01:00:40", "02:00:12", "02:17:00"):
            self.assertEqual((told(github, now), github.ended), ([], {True}), now)
        self.assertEqual(github.started, AGAIN)

    def test_so_is_one_whose_own_end_starts_a_sweep_after_that(self):
        github = EachSweep(run_of(updated_at="2026-12-20T01:00:12Z"), jobs=[job_of()])
        self.assertEqual(told(github, "01:00:09"), [STARTED])
        self.assertEqual((told(github, "01:00:20", woken_by=(41, 1)), github.ended), ([], {True}))
        self.assertEqual(github.started, AGAIN)

    def test_a_sweep_that_a_person_starts_again_tells_nobody_again(self):
        """GitHub gives it the same end of the same run as the first time. Fewer than fifty sweeps came since."""
        github = closed()
        self.assertEqual(told(github, "01:00:09", woken_by=(41, 51)), [TOO_OLD])
        for now in ("01:10:00", "02:10:00", "05:17:00"):
            self.assertEqual(told(github, now), [])
        for now, attempt in (("05:20:00", 2), ("09:00:00", 3)):
            self.assertEqual(told(github, now, woken_by=(41, 51), own=(SWEEP, attempt)), [])
        self.assertEqual(told(github, "09:17:00"), [])

    def test_the_end_of_a_later_attempt_is_another_one(self):
        github = EachSweep(run_of(), jobs=[job_of()])
        self.assertEqual(told(github, "01:00:09"), [STARTED])
        github.change(41, run_attempt=2, updated_at="2026-12-20T01:20:00Z")
        self.assertEqual(told(github, "01:20:09"), [STARTED.replace("2 started", "3 started")])
        self.assertEqual(told(github, "01:30:00"), [])

    def test_its_last_attempt_is_known_by_its_number_before_a_list_has_it(self):
        """The sweep read the run for the attempt that was left to it, and GitHub had a later one."""
        github = closed(created_at="2026-11-19T01:00:00Z", run_attempt=1)
        github.jobs, given = [], github.jobs
        self.assertEqual(told(github, "01:00:09"), [TO_COME.format(1)])
        github.unlisted, github.jobs = {41}, given
        github.change(41, run_attempt=2, updated_at="2026-12-20T01:55:00Z")
        self.assertEqual(told(github, "01:55:10"), [TOO_OLD])
        github.unlisted = set()
        for now in ("01:56:00", "02:40:00", "02:56:00"):
            self.assertEqual(told(github, now), [], now)


class ARunThatNoListHasYet(unittest.TestCase):
    def test_it_is_found_for_an_hour(self):
        """Its end started no sweep, and the lists do not have it before."""
        github = EachSweep(run_of(), jobs=[job_of()])
        github.unlisted = {41}
        for now in ("01:00:09", "01:17:00", "01:59:00", "02:00:00"):
            self.assertEqual(told(github, now), [])
        github.unlisted = set()
        self.assertEqual((told(github, "02:00:01"), github.started), ([STARTED], AGAIN))
        self.assertEqual(told(github, "02:20:00"), [])

    def test_one_that_waits_is_read_when_its_wait_is_over(self):
        """No list has it any more. It is told once, and nothing is asked of it meanwhile."""
        github = EachSweep(run_of(), jobs=[silent()])
        self.assertEqual(told(github, "01:00:09", woken_by=(41, 1)), [UNTIL_TWO])
        github.unlisted = {41}
        for now in ("01:00:40", "01:30:00", "01:59:59"):
            self.assertEqual(told(github, now), [], now)
            self.assertEqual([path for path in github.paths if "actions/runs/41" in path], [])
        self.assertEqual((told(github, "02:00:00"), github.started), ([ANSWERS], AGAIN))
        self.assertEqual(told(github, "02:00:30"), [])

    def test_so_is_one_that_the_lists_still_have(self):
        github = EachSweep(run_of(), jobs=[silent()])
        self.assertEqual(told(github, "01:00:09"), [UNTIL_TWO])
        for now in ("01:00:40", "01:59:59"):
            self.assertEqual(told(github, now), [], now)
        self.assertEqual(told(github, "02:17:00"), [ANSWERS])
        self.assertEqual((told(github, "02:18:00"), github.started), ([], AGAIN))


class ASweepThatLeftNothingBehind(unittest.TestCase):
    """GitHub cancelled it or lost its machine, or refuses what it wrote."""

    def test_what_it_did_not_deal_with_is_found_by_the_next_one(self):
        """The run 41 was left to it, and no list has it."""
        for ended in ("cancelled", "failure"):
            with self.subTest(ended):
                github = EachSweep(run_of())
                github.unlisted = {41}
                self.assertEqual(told(github, "01:00:09", woken_by=(41, 1)), [TO_COME.format(1)])
                github.forged.append(github.made(SWEEP + 1, "01:00:30", ended, said=[]))
                github.jobs = [job_of()]
                self.assertEqual((told(github, "01:00:40"), github.started), ([STARTED], AGAIN))
                self.assertEqual(told(github, "01:01:00"), [])
                self.assertEqual(told(github, "02:01:00"), [])

    def test_what_github_refuses_makes_no_sweep_red(self):
        for refused in (f"actions/runs/{SWEEP}/attempts/1/jobs.+", f"check-runs/{SWEEP}1/annotations.+"):
            with self.subTest(refused):
                github = closed()
                self.assertEqual(told(github, "01:00:09"), [TOO_OLD])
                github.silent = refused
                # Nobody knows what that one did. The one after it does, from then on.
                github.sweep("01:10:00")
                self.assertEqual(github.ended, {True})
                for now in ("01:20:00", "02:20:00"):
                    self.assertEqual((told(github, now), github.ended), ([], {True}))


class ARunThatStopsNoOther(unittest.TestCase):
    def test_it_is_left_as_it_was(self):
        """GitHub does not answer for its jobs. It is read again when it does, with the end of its wait."""
        github = EachSweep(run_of(), run_of(id=42), jobs=[silent(), job_of(id=420, run=42)])
        self.assertEqual(told(github, "01:00:09")[0], UNTIL_TWO)
        github.unlisted, github.silent = {41}, r"actions/runs/41/jobs.+"
        failed = "::error title=Job retry::run 41: CalledProcessError"
        self.assertEqual(github.sweep("02:00:09")[0], failed)
        self.assertIn("41/1/after/2026-12-20T02:00:00Z", github.said[-1]["message"])
        github.silent = None
        self.assertEqual((told(github, "02:01:00"), github.ended), ([ANSWERS], {True}))

    def test_one_that_github_lists_without_the_time_of_its_end(self):
        github = EachSweep(run_of(updated_at=None), run_of(id=42), jobs=[job_of(), job_of(id=420, run=42)])
        failed = "::error title=Job retry::run 41: not a date"
        started = "run 42: GitHub gave a job no machine: attempt 2 started"
        self.assertEqual(told(github, "01:00:09"), [failed, started])
        github.change(41, updated_at="2026-12-20T01:00:00Z")
        self.assertEqual((told(github, "01:17:00"), github.ended), ([STARTED], {True}))


if __name__ == "__main__":
    unittest.main()

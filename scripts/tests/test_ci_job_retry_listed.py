"""A run is judged on the jobs of the attempt that ended, each with its end, and until GitHub lists them the next sweep
looks at it again (scripts/ci_job_retry.py, scripts/ci_ended_runs.py, ADR-0061).

GitHub gives the end of a run and its jobs in two answers, and the second can be the older one. Some runs never have
another: on 25 December 2026 the third attempt of the run 30157313780 of this repository had no job, and the run
43089411736 had one that was still in the queue."""

import sys
import unittest
from datetime import timedelta
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_job_retry as RETRY  # noqa: E402, N812
from test_ci_job_retry import REPO, SHA, SWEEP, job_of, next_from, of_a_pull, pull, ran, run_of, silent  # noqa: E402
from test_ci_newer_run import Sweeps  # noqa: E402

AGAIN = ["jobs/410/rerun"]
STARTED = "run 41: GitHub gave a job no machine: attempt 2 started"
TO_COME = "run 41: GitHub does not list the jobs of attempt {} as they ended yet: the next sweep looks at it again"
NEVER = "run 41: GitHub did not list the jobs of attempt {} as they ended within 1:00:00: a person looks at it"
# When the run 41 ended, an hour after it was created.
ENDED = next_from("01:00:00")


def waiting(**changed):
    """A job that has not ended, as GitHub gives it: in the queue, or on its machine."""
    return job_of(**{"conclusion": None, "completed_at": None, "runner_id": None, "note": None, **changed})


# What GitHub can list of the run 41 before it lists that its job 410 had no machine.
EARLIER = {
    "no job": [],
    "its job in the queue": [waiting()],
    "its job without its time": [job_of(completed_at=None)],
    "its job without a word of how it ended": [job_of(conclusion=None)],
    "another that has not ended beside it": [job_of(), waiting(id=411, name="unit", runner_id=7)],
    "those that passed, and not the one for which it failed": [ran(411), ran(412, "skipped")],
}


class WhatIsNoListOfTheAttempt(unittest.TestCase):
    def test_nothing_is_started_and_the_next_sweep_looks_at_it_again(self):
        for run, pulls in ((run_of(), []), (of_a_pull(), [pull(SHA)])):
            for name, given in EARLIER.items():
                with self.subTest(name, event=run["event"]):
                    github = Sweeps({**run}, jobs=given, pulls=pulls)
                    self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(1), ENDED])
                    # Other sweeps began after its end, and succeeded.
                    self.assertEqual(github.sweep("01:10:00"), [TO_COME.format(1), ENDED])
                    self.assertEqual((github.started, github.ended), ([], {True}))
                    github.jobs = [job_of()]
                    self.assertEqual(github.sweep("01:20:00"), [STARTED, next_from("01:20:00")])
                    self.assertEqual(github.started, AGAIN)

    def test_the_jobs_of_the_attempt_before_are_not_its_own(self):
        """The one that had no machine then would be asked for, or nothing would for one that failed then."""
        own = job_of(id=420)
        for name, given in (
            ("one without a machine", [job_of(run_attempt=1)]),
            ("one that failed", [ran(410, "failure", "Run the shard", run_attempt=1)]),
            ("one of them beside its own", [own, job_of(name="install", run_attempt=1)]),
        ):
            with self.subTest(name):
                github = Sweeps(run_of(run_attempt=2), jobs=given, pulls=[])
                self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(2), ENDED])
                self.assertEqual(github.started, [])
                github.jobs = [own]
                github.sweep("01:10:00")
                self.assertEqual(github.started, ["jobs/420/rerun"])

    def test_an_attempt_that_began_since_the_list_was_made_is_left_to_its_own_end(self):
        """The list still says that the first attempt ended, and the second one is under way."""
        github = Sweeps(run_of(), jobs=[waiting(run_attempt=2)], pulls=[])
        self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(1), ENDED])
        github.change(41, run_attempt=2, conclusion=None)
        self.assertEqual((github.sweep("01:10:00"), github.started), ([next_from("01:10:00")], []))

    def test_the_run_that_woke_the_sweep_is_held_as_any_other(self):
        """Another sweep succeeded since it ended, on a list that lacked it."""
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.unlisted, github.last = {41}, "2026-12-20T01:00:05Z"
        self.assertEqual(github.sweep("01:00:09", woken_by=(41, 1)), [TO_COME.format(1), ENDED])
        github.unlisted, github.jobs = set(), [job_of()]
        # The schedule names no run.
        self.assertEqual((github.sweep("01:17:00")[0], github.started), (STARTED, AGAIN))

    def test_a_run_whose_wait_is_over_is_held_too(self):
        """It was looked at when it ended, and waited for the model since. It is not lost for one answer."""
        for given in EARLIER.values():
            github = Sweeps(run_of(), jobs=[silent()], pulls=[])
            until = "run 41: a job got no answer: runs again after 2026-12-20T02:00:00Z"
            self.assertEqual(github.sweep("01:00:09"), [until, next_from("01:00:09")])
            github.jobs = given
            for now in ("02:00:09", "02:59:59"):
                self.assertEqual(github.sweep(now), [TO_COME.format(1), ENDED])
            github.jobs = [silent()]
            told = ["run 41: a job got no answer: attempt 2 started", next_from("03:10:00")]
            self.assertEqual((github.sweep("03:10:00"), github.started), (told, AGAIN))

    def test_it_keeps_no_other_from_its_turn(self):
        github = Sweeps(run_of(), run_of(id=42), jobs=[job_of(id=420, run=42)], pulls=[])
        self.assertEqual((github.sweep("01:00:09")[0], github.started), (TO_COME.format(1), ["jobs/420/rerun"]))

    def test_each_fact_is_asked_for_once(self):
        """Its jobs, and whether somebody waits for it: that only of a run that is held or has something to start."""
        jobs = "actions/runs/41/jobs?filter=latest&per_page=100"
        pulls = "pulls?state=open&head=o:claude%2Fx&per_page=100"
        for name, given, asked in (
            ("it failed for what it judges", [ran(410, "failure", "Run the shard")], [jobs]),
            ("it starts again", [job_of()], [jobs, pulls]),
            ("it is held", [], [jobs, pulls]),
        ):
            with self.subTest(name):
                github = Sweeps(of_a_pull(), jobs=given, pulls=[pull(SHA)])
                github.sweep("01:00:09")
                self.assertEqual([path for path in github.asked if "/jobs?" in path or path.startswith("pulls")], asked)

    def test_every_job_that_ended_in_some_way_is_judged(self):
        for one in (job_of(), ran(410, "failure"), ran(410, "timed_out"), job_of(note=None)):
            with self.subTest(one["conclusion"], note=one["note"]):
                github = Sweeps(run_of(), jobs=[one, ran(411, "skipped")], pulls=[])
                self.assertEqual(github.sweep("01:00:09")[-1], next_from("01:00:09"))


class HowLongItIsHeld(unittest.TestCase):
    """GitHub has an hour, from the end of the run and once more from that of its wait."""

    def test_a_run_that_never_has_such_a_list_is_let_go_and_the_log_says_so(self):
        """However often a sweep comes, none is red, and none after that looks back to its end. This one lasted three
        hours, so its wait would end at 04:00."""
        for name, given in EARLIER.items():
            with self.subTest(name):
                github = Sweeps(run_of(created_at="2026-12-19T22:00:00Z"), jobs=given, pulls=[])
                for now, told, back in (
                    ("01:00:09", TO_COME, ENDED),
                    ("01:59:59", TO_COME, ENDED),
                    ("02:00:00", NEVER, None),
                    ("02:17:00", None, None),
                    ("03:59:59", None, None),
                    ("04:00:00", TO_COME, ENDED),
                    ("04:59:59", TO_COME, ENDED),
                    ("05:00:00", NEVER, None),
                    ("06:17:00", None, None),
                ):
                    lines = [told.format(1)] if told else []
                    self.assertEqual(github.sweep(now), [*lines, back or next_from(now)], now)
                    self.assertEqual(github.ended, {True})
                self.assertEqual(github.started, [])

    def test_nobody_is_told_of_one_that_nobody_waits_for(self):
        """The run 39145669378 of ai-architect-mcp-spec had not begun when its pull request was closed."""
        for name, given in EARLIER.items():
            for now in ("01:00:09", "09:00:00"):
                with self.subTest(name, now=now):
                    github = Sweeps(of_a_pull(), jobs=given, pulls=[pull(SHA, state="closed")])
                    self.assertEqual(github.sweep(now), [next_from(now)])

    def test_its_jobs_are_judged_whenever_they_are_there(self):
        """The schedule gave a sweep every 7.7 hours in the median."""
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.sweep("01:00:09")
        github.jobs = [job_of()]
        self.assertEqual((github.sweep("09:00:00")[0], github.started), (STARTED, AGAIN))

    def test_the_schedule_asks_for_a_sweep_before_it_is_over(self):
        document = yaml.safe_load((RETRY.WORKFLOWS / "job-retry.yml").read_text(encoding="utf-8"))
        [every] = document[True]["schedule"]
        self.assertRegex(every["cron"], r"^\d+ \* \* \* \*$")
        self.assertEqual(RETRY.LISTED, timedelta(hours=1))


class WhatOneSweepTellsTheNext(unittest.TestCase):
    def test_it_looks_back_to_the_first_end_of_those_that_it_holds(self):
        others = [run_of(id=n, updated_at=f"2026-12-20T{ended}Z") for n, ended in ((42, "00:45:00"), (43, "00:50:00"))]
        github = Sweeps(run_of(), *others, jobs=[], pulls=[])
        github.last = "2026-12-20T00:30:00Z"
        self.assertEqual(github.sweep("01:00:09")[-1], next_from("00:45:00"))

    def test_it_says_so_after_a_run_that_could_not_be_dealt_with_too(self):
        """That sweep is red, so nobody reads it."""
        github = Sweeps(run_of(updated_at=None), jobs=[], pulls=[])
        lines = ["::error title=Job retry::run 41: not a date", next_from("01:00:09")]
        self.assertEqual((github.sweep("01:00:09"), github.ended), (lines, {True, False}))

    def test_a_sweep_whose_word_is_not_there_is_taken_for_none(self):
        """It may have held a run. So all that GitHub still runs again is read, once."""
        other = {"title": "Slow machines", "message": "2026-12-20T01:30:00Z", "path": ".github"}
        for name, said in (("no annotation", []), ("others", [other, {**other, "title": None}])):
            with self.subTest(name):
                old = {"created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T01:00:00Z"}
                github = Sweeps(run_of(**old), jobs=[job_of()], pulls=[])
                github.last, github.said = "2026-12-20T01:30:00Z", said
                self.assertEqual((github.sweep("01:47:00"), github.started), ([STARTED, next_from("01:47:00")], AGAIN))
                # This one wrote its own, so the next one reads no more than it has to.
                github.asked = []
                self.assertEqual(github.sweep("02:17:00"), [next_from("02:17:00")])
                self.assertEqual([path for path in github.asked if "/jobs?" in path], [])

    def test_what_it_wrote_is_believed_and_no_later_moment_than_its_beginning(self):
        for told, looked in (("01:30:00", 0), ("01:00:01", 0), ("01:00:00", 1), ("00:00:00", 1), ("01:45:00", 0)):
            with self.subTest(told):
                github = Sweeps(run_of(), jobs=[job_of()], pulls=[])
                github.last = "2026-12-20T01:30:00Z"
                github.said = [{"title": "Next sweep looks back to", "message": f"2026-12-20T{told}Z"}]
                github.sweep("01:47:00")
                self.assertEqual(len(github.started), looked)
        # A run that ended while the last one worked is new to this one, whatever that one wrote.
        github = Sweeps(run_of(updated_at="2026-12-20T01:30:02Z"), jobs=[job_of()], pulls=[])
        github.last = "2026-12-20T01:30:00Z"
        github.said = [{"title": "Next sweep looks back to", "message": "2026-12-20T01:30:09Z"}]
        github.sweep("01:47:00")
        self.assertEqual(github.started, AGAIN)

    def test_the_word_of_a_run_that_is_no_sweep_is_not_read(self):
        """A pull request can have this file, a branch called main, and any annotation."""
        made = {"id": SWEEP + 1, "created_at": "2026-12-20T01:40:00Z", "head_branch": "main", "head_repository": REPO}
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.sweep("01:00:09")
        # That one says that it looked at all that ended before it.
        github.forged = [{**made, "event": "pull_request", "conclusion": "success"}]
        github.jobs = [job_of()]
        self.assertEqual((github.sweep("01:47:00")[0], github.started), (STARTED, AGAIN))


if __name__ == "__main__":
    unittest.main()

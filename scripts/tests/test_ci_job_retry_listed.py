"""A run is judged on the jobs of the attempt that ended, each as it ended, and until GitHub lists them so the next
sweep looks at it again (scripts/ci_job_retry.py, ADR-0061).

GitHub gives the end of a run, its jobs and what it says of a job in three answers, and each can be older than the one
before. Some runs never have another: on 25 December 2026 the third attempt of the run 30157313780 of this repository
had no job, and the run 43089411736 had one that was still in the queue."""

import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
from test_ci_job_retry import LEAVES, NONE, SHA, job_of, lost, of_a_pull, pull, ran, run_of, silent  # noqa: E402
from test_ci_newer_run import Sweeps  # noqa: E402

AGAIN = ["jobs/410/rerun"]
STARTED = "run 41: GitHub gave a job no machine: attempt 2 started"
TO_COME = "run 41: GitHub does not list the jobs of attempt {} as they ended yet: the next sweep looks at it again"
NEVER = "run 41: GitHub did not list the jobs of attempt {} as they ended within 1:00:00: a person looks at it"
# The last line of a sweep that holds the run 41, and that of one after which it waits, or waited, until then.
HELD = f"{LEAVES}41/1"
UNTIL = "/after/2026-12-20T{}Z"


def waiting(**changed):
    """A job that has not ended, as GitHub gives it: in the queue, or on its machine."""
    return job_of(**{"conclusion": None, "completed_at": None, "runner_id": None, "note": None, **changed})


# A run that lasted three hours, so its wait would end at 04:00.
LONG = {"created_at": "2026-12-19T22:00:00Z"}
# What GitHub can list of the run 41 before it lists that its job 410 had no machine; the job 410 as it ended is in one.
BESIDE = "another that has not ended beside it"
EARLIER = {
    "no job": [],
    "its job in the queue": [waiting()],
    "its job without its time": [job_of(completed_at=None)],
    "its job without a word of how it ended": [job_of(conclusion=None)],
    BESIDE: [job_of(), waiting(id=411, name="unit", runner_id=7)],
    "those that passed, and not the one for which it failed": [ran(411), ran(412, "skipped")],
    "its job that was cancelled in the queue, without a word of why": [job_of(note=None)],
    "the same beside one that failed": [ran(411, "failure", "Run the shard"), job_of(note=None)],
    "one that failed, with a warning of a step before": [ran(410, "failure", note="slow", level="warning")],
}


class WhatIsNoListOfTheAttempt(unittest.TestCase):
    def test_nothing_is_started_and_the_next_sweep_looks_at_it_again(self):
        for run, pulls in ((run_of(), []), (of_a_pull(), [pull(SHA)])):
            for name, given in EARLIER.items():
                with self.subTest(name, event=run["event"]):
                    github = Sweeps({**run}, jobs=given, pulls=pulls)
                    self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(1), HELD])
                    # Other sweeps began after its end, and succeeded.
                    self.assertEqual(github.sweep("01:10:00"), [TO_COME.format(1), HELD])
                    self.assertEqual((github.started, github.ended), ([], {True}))
                    github.jobs = [job_of()]
                    self.assertEqual(github.sweep("01:20:00"), [STARTED, NONE])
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
                self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(2), f"{LEAVES}41/2"])
                self.assertEqual(github.started, [])
                github.jobs = [own]
                github.sweep("01:10:00")
                self.assertEqual(github.started, ["jobs/420/rerun"])

    def test_an_attempt_that_began_since_is_left_to_its_own_end(self):
        """A person started the run again, or a sweep that lost its machine before its line did. For some seconds GitHub
        still says that the first attempt ended, and lists a job of the second. However late it is, nobody is told that
        it did not list those of the first, and nothing is started."""
        alone, beside = [waiting(run_attempt=2)], [job_of(), waiting(id=411, run_attempt=2)]
        for name, given, first, now in (
            ("in its hour", alone, job_of(), "01:00:09"),
            ("after its hour", alone, job_of(), "09:00:00"),
            ("after its wait", alone, silent(), "09:00:00"),
            ("beside one of the first", beside, silent(), "09:00:00"),
        ):
            with self.subTest(name):
                github = Sweeps(run_of(), jobs=[first], pulls=[])
                if first == silent():
                    self.assertEqual(github.sweep("01:00:09")[-1], HELD + UNTIL.format("02:00:00"))
                github.jobs = given
                self.assertEqual((github.sweep(now), github.started), ([NONE], []))
                github.change(41, run_attempt=2, conclusion=None)
                self.assertEqual((github.sweep("09:10:00"), github.started), ([NONE], []))
                github.change(41, conclusion="failure", updated_at="2026-12-20T09:20:00Z")
                github.jobs = [job_of()]
                self.assertEqual(github.sweep("09:20:09"), [STARTED.replace("2", "3"), NONE])

    def test_the_run_that_woke_the_sweep_is_held_as_any_other(self):
        """Another sweep succeeded since it ended, on a list that lacked it."""
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.unlisted, github.last = {41}, "2026-12-20T01:00:05Z"
        self.assertEqual(github.sweep("01:00:09", woken_by=(41, 1)), [TO_COME.format(1), HELD])
        github.unlisted, github.jobs = set(), [job_of()]
        # The schedule names no run.
        self.assertEqual((github.sweep("01:17:00")[0], github.started), (STARTED, AGAIN))

    def test_a_run_whose_wait_is_over_is_held_too(self):
        """It was looked at when it ended, and waited for the model since. It is not lost for one answer."""
        for given in EARLIER.values():
            github = Sweeps(run_of(), jobs=[silent()], pulls=[])
            until = "run 41: a job got no answer: runs again after 2026-12-20T02:00:00Z"
            self.assertEqual(github.sweep("01:00:09"), [until, HELD + UNTIL.format("02:00:00")])
            github.jobs = given
            for now in ("02:00:09", "02:59:59"):
                self.assertEqual(github.sweep(now), [TO_COME.format(1), HELD + UNTIL.format("02:00:00")])
            github.jobs = [silent()]
            told = ["run 41: a job got no answer: attempt 2 started", NONE]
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
        """One that never came to the queue has no number of a machine, and nothing is written on it."""
        for one in (job_of(), ran(410, "failure"), ran(410, "timed_out"), job_of(runner_id=None, note=None)):
            with self.subTest(one["conclusion"], note=one["note"]):
                github = Sweeps(run_of(), jobs=[one, ran(411, "skipped", note=None)], pulls=[])
                self.assertEqual(github.sweep("01:00:09")[-1], NONE)

    def test_a_job_that_ended_badly_without_a_word_is_none_of_the_commit_yet(self):
        """GitHub writes on each why it ended so. Judged before that, one that it lost would be one that failed."""
        waits = HELD + UNTIL.format("02:00:00")
        for name, told, started, left in (
            ("lost", lost(), "GitHub lost a job: attempt 2 started", NONE),
            ("cut", lost(conclusion="cancelled"), "GitHub lost a job: attempt 2 started", NONE),
            ("no answer", silent(), "a job got no answer: runs again after 2026-12-20T02:00:00Z", waits),
            ("commit", ran(410, "failure", "Run it", note="Process completed with exit code 1."), None, NONE),
        ):
            with self.subTest(name):
                github = Sweeps(run_of(), jobs=[{**told, "note": None}], pulls=[])
                self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(1), HELD])
                github.jobs = [told]
                lines = [f"run 41: {started}"] if started else []
                self.assertEqual(github.sweep("01:10:00"), [*lines, left])

    def test_what_is_written_on_the_original_of_a_copy_is_its_word(self):
        """A copy has nothing on it. It is of the attempt that made it, with the number of the machine."""
        again = run_of(run_attempt=2, run_started_at="2026-12-20T00:52:00Z")
        github = Sweeps(again, jobs=[{**lost(420), "note": None}], pulls=[])
        github.before = [lost()]
        until = "run 41: GitHub lost a job again: runs again after 2026-12-20T02:00:00Z"
        self.assertEqual(github.sweep("01:00:09"), [until, f"{LEAVES}41/2{UNTIL.format('02:00:00')}"])


class ACopyOfAJob(unittest.TestCase):
    """An attempt lists each job that it did not run too: a copy that ended before the attempt began, with none for the
    number 0 of a job that no machine ran, and with nothing on it. All that is asked of it is asked of its original."""

    TWICE = {"run_attempt": 2, "conclusion": "cancelled", "run_started_at": "2026-12-20T00:52:00Z"}
    COPY = job_of(id=420, runner_id=None, note=None)
    BESIDE = ran(430, completed_at="2026-12-20T00:55:00Z")
    HELD, TOLD = [TO_COME.format(2), f"{LEAVES}41/2"], [STARTED.replace("2", "3"), NONE]

    def shown(self, *before, **changed):
        github = Sweeps(run_of(**{**self.TWICE, **changed}), jobs=[self.COPY, self.BESIDE], pulls=[])
        github.before = list(before)
        return github

    def test_it_is_held_until_github_says_why_the_original_ended_so(self):
        """Judged before, it would be a job of a person: nothing starts it again, and no later sweep looks at it."""
        for name, before in (
            ("no list has the original yet", []),
            ("the original has no word yet", [job_of(note=None)]),
            ("another job is there", [job_of(name="install")]),
            ("the same job at another attempt is there", [job_of(completed_at="2026-12-20T00:20:00Z")]),
        ):
            with self.subTest(name):
                github = self.shown(*before)
                self.assertEqual((github.sweep("01:00:09"), github.started), (self.HELD, []))
                github.before = [job_of()]
                self.assertEqual((github.sweep("01:10:00"), github.started), (self.TOLD, ["jobs/420/rerun"]))

    def test_a_copy_of_the_attempt_between_is_no_original(self):
        """The third attempt copied the copy of the second, which has no word and no number of a machine either."""
        between = {**self.COPY, "id": 415, "run_attempt": 2, "created_at": "2026-12-20T00:52:01Z"}
        github = self.shown(between, run_attempt=3, run_started_at="2026-12-20T00:54:00Z")
        held = [TO_COME.format(3), f"{LEAVES}41/3"]
        self.assertEqual((github.sweep("01:00:09"), github.started), (held, []))
        github.before.append(job_of(run_attempt=1))
        started = [STARTED.replace("2", "4"), NONE]
        self.assertEqual((github.sweep("01:10:00"), github.started), (started, ["jobs/420/rerun"]))

    def test_an_original_is_one_of_the_attempt_between_too(self):
        """The third attempt copied it. It ended before another job of its own attempt was made, which needed it."""
        third = {"run_attempt": 3, "run_started_at": "2026-12-20T00:54:00Z"}
        own = {"run_attempt": 2, "created_at": "2026-12-20T00:49:00Z"}
        after = ran(411, name="after", **{**own, "created_at": "2026-12-20T00:51:00Z"})
        github = self.shown(job_of(**own), after, **third)
        started = [STARTED.replace("2", "4"), NONE]
        self.assertEqual((github.sweep("01:00:09"), github.started), (started, ["jobs/420/rerun"]))

    def test_a_job_that_ended_in_the_second_in_which_its_attempt_began_is_no_copy(self):
        """What is written on it is its own word, and no other job is looked for."""
        github = self.shown()
        github.jobs = [job_of(id=420, completed_at=self.TWICE["run_started_at"])]
        self.assertEqual((github.sweep("01:00:09"), github.started), (self.TOLD, ["jobs/420/rerun"]))
        self.assertEqual([path for path in github.asked if "filter=all" in path], [])

    def test_an_original_that_never_came_to_the_queue_has_no_word(self):
        """GitHub can say that such a job ended a second before it was made. In a first attempt it is no copy for it."""
        for made in ("00:00:00", "00:50:01"):
            with self.subTest(made):
                github = self.shown(job_of(runner_id=None, note=None, created_at=f"2026-12-20T{made}Z"))
                self.assertEqual((github.sweep("01:00:09"), github.started), ([NONE], []))

    def test_a_person_is_told_when_no_list_ever_has_the_original(self):
        github = self.shown(**LONG)
        self.assertEqual(github.sweep("01:59:59"), self.HELD)
        self.assertEqual((github.sweep("02:00:00"), github.started), ([NEVER.format(2), NONE], []))

    def test_the_original_of_one_that_passed_is_not_asked_for(self):
        github = self.shown()
        failed = ran(430, "failure", completed_at="2026-12-20T00:55:00Z")
        github.jobs = [{**ran(420, note=None), "runner_id": None}, failed]
        self.assertEqual(github.sweep("01:00:09"), [NONE])
        self.assertEqual([path for path in github.asked if "filter=all" in path], [])


class HowLongItIsHeld(unittest.TestCase):
    """GitHub has an hour, from the end of the run, and from the end of its wait for one that waited."""

    def test_a_run_that_never_has_such_a_list_is_let_go_and_the_log_says_so_once(self):
        """However often a sweep comes, none is red, and none after that reads it."""
        for name, given in EARLIER.items():
            if name == BESIDE:
                continue
            with self.subTest(name):
                github = Sweeps(run_of(**LONG), jobs=given, pulls=[])
                for now, told, left in (
                    ("01:00:09", TO_COME, HELD),
                    ("01:59:59", TO_COME, HELD),
                    ("02:00:00", NEVER, NONE),
                    ("02:17:00", None, NONE),
                    ("04:00:00", None, NONE),
                    ("05:00:00", None, NONE),
                ):
                    lines = [told.format(1)] if told else []
                    self.assertEqual(github.sweep(now), [*lines, left], now)
                    self.assertEqual(github.ended, {True})
                self.assertEqual(github.started, [])

    def test_a_job_that_ended_is_started_then_and_alone(self):
        """Beside one of which nobody knows how it ended. The request for every failed job could start that one too."""
        after = job_of(id=411, name="install", completed_at="2026-12-20T00:55:00Z")
        for name, beside in (
            ("one that stays in the queue", waiting(id=412, name="unit")),
            ("one that stays on its machine", waiting(id=412, name="unit", runner_id=7)),
            ("one that was cancelled in the queue, without a word of why", job_of(id=412, name="unit", note=None)),
            ("one of the attempt before", ran(412, run_attempt=0)),
        ):
            for first, why in ((job_of(), "GitHub gave a job no machine"), (lost(), "GitHub lost a job")):
                with self.subTest(name, cause=why):
                    github = Sweeps(run_of(**LONG), jobs=[beside, first], pulls=[])
                    self.assertEqual(github.sweep("01:59:59"), [TO_COME.format(1), HELD])
                    self.assertEqual(github.sweep("02:00:00"), [f"run 41: {why}: attempt 2 started", NONE])
                    self.assertEqual(github.started, AGAIN)
            github = Sweeps(run_of(**LONG), jobs=[beside, after, job_of()], pulls=[])
            self.assertEqual(github.sweep("09:00:00"), [f"{STARTED}, 1 more after it", NONE])
            self.assertEqual(github.started, AGAIN)

    def test_the_end_of_a_later_attempt_begins_that_hour_again(self):
        """A person started the run again while it waited. No list has it, and it is read for the attempt before."""
        github = Sweeps(run_of(), jobs=[silent()], pulls=[])
        self.assertEqual(github.sweep("01:00:09")[-1], HELD + UNTIL.format("02:00:00"))
        github.change(41, run_attempt=2, updated_at="2026-12-20T02:30:00Z")
        github.unlisted, github.jobs = {41}, []
        self.assertEqual(github.sweep("03:29:59"), [TO_COME.format(2), f"{LEAVES}41/2"])
        self.assertEqual(github.sweep("03:30:00"), [NEVER.format(2), NONE])

    def test_one_that_got_no_answer_has_its_wait_beside_it(self):
        """That wait has its end, and GitHub has an hour again to list them all."""
        github = Sweeps(run_of(**LONG), jobs=[silent(), waiting(id=412)], pulls=[])
        until = "run 41: a job got no answer: runs again after 2026-12-20T04:00:00Z"
        waits = HELD + UNTIL.format("04:00:00")
        for now, told, left in (
            ("01:00:09", TO_COME.format(1), HELD),
            ("02:00:00", until, waits),
            ("04:00:00", TO_COME.format(1), waits),
            ("05:00:00", "run 41: a job got no answer: attempt 2 started", NONE),
        ):
            self.assertEqual(github.sweep(now), [told, left], now)
        self.assertEqual(github.started, AGAIN)

    def test_a_person_is_told_that_github_starts_it_no_more(self):
        """GitHub starts a run again 50 times."""
        github = Sweeps(run_of(**LONG, run_attempt=51), jobs=EARLIER[BESIDE], pulls=[])
        no_more = "run 41: GitHub gave a job no machine: GitHub runs it again no more, a person starts a new run"
        self.assertEqual((github.sweep("09:00:00"), github.started), ([no_more, NONE], []))

    def test_a_list_that_goes_bad_after_the_first_look_is_told_too(self):
        """It was whole when the run ended. The first sweep after its wait comes when the hour is over."""
        github = Sweeps(run_of(), jobs=[silent()], pulls=[])
        github.sweep("01:00:09")
        github.jobs = []
        self.assertEqual((github.sweep("09:00:00"), github.started), ([NEVER.format(1), NONE], []))

    def test_nobody_is_told_of_one_that_somebody_cancelled(self):
        """Nor is anything started in it: one of its jobs says so, whatever becomes of the others."""
        cancelled = {**LONG, "run_attempt": 2, "conclusion": "cancelled"}
        by_someone = job_of(id=411, name="install", note="The run was canceled by @someone.")
        github = Sweeps(run_of(**cancelled), jobs=[by_someone, job_of(), waiting(id=412)], pulls=[])
        self.assertEqual(github.sweep("01:00:09"), [TO_COME.format(2), f"{LEAVES}41/2"])
        self.assertEqual((github.sweep("02:00:00"), github.started), ([NONE], []))

    def test_nobody_is_told_of_one_that_nobody_waits_for(self):
        """The run 39145669378 of ai-architect-mcp-spec had not begun when its pull request was closed."""
        for name, given in EARLIER.items():
            for now in ("01:00:09", "09:00:00"):
                with self.subTest(name, now=now):
                    github = Sweeps(of_a_pull(), jobs=given, pulls=[pull(SHA, state="closed")])
                    self.assertEqual(github.sweep(now), [NONE])

    def test_its_jobs_are_judged_whenever_they_are_there(self):
        """The schedule gave a sweep every 7.7 hours in the median."""
        github = Sweeps(run_of(), jobs=[], pulls=[])
        github.sweep("01:00:09")
        github.jobs = [job_of()]
        self.assertEqual((github.sweep("09:00:00")[0], github.started), (STARTED, AGAIN))


if __name__ == "__main__":
    unittest.main()

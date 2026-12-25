"""What a sweep reads of those before it, however late GitHub says that one has ended (scripts/ci_ended_runs.py,
`last_sweep`, ADR-0061).

Sweeps go one at a time. So the word that one wrote on its job is that of a sweep that has ended, and it is read
whatever GitHub says of its end. One without its word is named to the next sweep, until the word is there or cannot
come any more, and so is a place among the runs of the file that no list has."""

import json
import re
import sys
import unittest
from datetime import datetime
from itertools import combinations_with_replacement
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
from test_ci_job_retry import ENDED, LEAVES, NONE, REPO, SWEEP, job_of, ran, run_of  # noqa: E402
from test_ci_job_retry_left import OLDER, said  # noqa: E402
from test_ci_job_retry_listed import AGAIN, HELD, STARTED, TO_COME  # noqa: E402
from test_ci_newer_run import Sweeps  # noqa: E402

RUNNING, WAITING = "in_progress", ("requested", "queued", "pending")
UNREAD = f"{LEAVES}sweep/{SWEEP}/1"


class EachSweep(Sweeps):
    """A GitHub that keeps every sweep under its own number, from SWEEP on, after one that left nothing. `paths` is all
    that it was asked for."""

    def __init__(self, *runs, jobs=()):
        super().__init__(*runs, jobs=list(jobs), pulls=[])
        self.last, self.paths = None, []
        self.forged = [self.made(SWEEP - 1, "00:58:00", said=[said("none")])]

    @staticmethod
    def made(number, time, ended="success", **more):
        ours = {"event": "workflow_run", "head_branch": "main", "head_repository": REPO}
        return {"id": number, "created_at": f"2026-12-20T{time}Z", "conclusion": ended, **ours, **more}

    def __call__(self, arguments):
        self.paths.append(arguments[0].removeprefix(f"repos/{REPO}/"))
        return super().__call__(arguments)

    def sweep(self, now, day=20, woken_by=None, own=None):
        self.own = own or (max(run["id"] for run in self.forged) + 1, 1)
        lines = super().sweep(now, day, woken_by)
        self.forged.append(self.made(self.own[0], now, self.ended_as, said=self.said, run_attempt=self.own[1]))
        self.last = None
        return lines

    def of(self, number):
        [run] = [run for run in self.forged if run["id"] == number]
        return run


def holding():
    """A GitHub on which the first sweep holds the run 41, which ended at 01:00: its jobs were not listed yet. They are
    now. The run is in no list, so a sweep that does not know that it was left passes it over."""
    github = EachSweep(run_of())
    github.unlisted = {41}
    assert github.sweep("01:00:09", woken_by=(41, 1)) == [TO_COME.format(1), HELD]
    github.jobs = [job_of()]
    return github


class ASweepThatHasEnded(unittest.TestCase):
    def test_its_word_is_read_though_github_gives_it_as_under_way(self):
        """In the lists, or by its number too."""
        for behind in (set(), {SWEEP}):
            with self.subTest(behind=behind):
                github = holding()
                github.late, github.behind = {SWEEP: RUNNING}, behind
                self.assertEqual((github.sweep("01:00:40"), github.started), ([STARTED, NONE], AGAIN))

    def test_one_that_a_list_gives_as_waiting_is_named_until_it_does_not(self):
        """Nothing is asked of one that waits: a hundred can, and each sweep would ask for each."""
        for state in WAITING:
            with self.subTest(state):
                github = holding()
                github.late, github.behind, github.paths = {SWEEP: state}, {SWEEP}, []
                self.assertEqual(github.sweep("01:00:40"), [UNREAD])
                self.assertEqual([path for path in github.paths if str(SWEEP) in path], [])
                github.paths = []
                self.assertEqual(github.sweep("01:00:50"), [UNREAD])
                # The last that ended has said all that the older ones left.
                self.assertEqual([path for path in github.paths if str(SWEEP - 1) in path], [])
                github.late = {}
                self.assertEqual((github.sweep("01:17:00"), github.started), ([STARTED, NONE], AGAIN))
                self.assertEqual(github.sweep("01:18:00"), [NONE])

    def test_one_whose_word_is_not_there_yet_is_named_to_the_next(self):
        github = holding()
        github.late, github.behind = {SWEEP: RUNNING}, {SWEEP}
        word, github.of(SWEEP)["said"] = github.of(SWEEP)["said"], []
        self.assertEqual(github.sweep("01:00:40"), [UNREAD])
        github.of(SWEEP)["said"] = word
        self.assertEqual((github.sweep("01:00:50"), github.started), ([STARTED, NONE], AGAIN))

    def test_so_is_one_that_github_gives_as_ended(self):
        """The end of a sweep and what it wrote are two answers. No list has the run that it left."""
        for ended in ("success", "failure"):
            with self.subTest(ended):
                github = holding()
                word, github.of(SWEEP)["said"] = github.of(SWEEP)["said"], []
                github.of(SWEEP)["conclusion"] = ended
                self.assertEqual((github.sweep("01:00:40"), github.started), ([UNREAD], []))
                github.of(SWEEP)["said"] = word
                self.assertEqual((github.sweep("01:00:50"), github.started), ([STARTED, NONE], AGAIN))

    def test_the_one_before_it_is_read_meanwhile(self):
        """Nobody knows yet what the last one did with the run that was left to it."""
        github = holding()
        github.forged.append(github.made(SWEEP + 1, "01:00:20", said=[]))
        self.assertEqual(github.sweep("01:00:40"), [STARTED, f"{LEAVES}sweep/{SWEEP + 1}/1"])
        self.assertEqual(github.started, AGAIN)
        # What the older ones wrote is of no more use.
        github.paths = []
        self.assertEqual(github.sweep("01:00:50"), [f"{LEAVES}sweep/{SWEEP + 1}/1"])
        self.assertEqual([path for path in github.paths if f"/{SWEEP}/" in path], [])

    def test_one_that_no_list_has_yet_is_named_by_its_place(self):
        """GitHub numbers the runs of a workflow one after the other, and the second is not there."""
        github = EachSweep()
        github.unseen = {SWEEP - 1}
        self.assertEqual(github.sweep("00:58:10"), [f"{LEAVES}unlisted/1"])
        github = holding()
        github.unseen = {SWEEP}
        self.assertEqual((github.sweep("01:00:40"), github.started), ([f"{LEAVES}unlisted/2"], []))
        self.assertEqual(github.sweep("01:00:50"), [f"{LEAVES}unlisted/2"])
        github.unseen = set()
        self.assertEqual((github.sweep("01:01:00"), github.started), ([STARTED, NONE], AGAIN))

    def test_the_line_has_them_in_their_order(self):
        github = EachSweep()
        for number, state in enumerate(["skipped"] * 5 + [None, None, "skipped", "skipped"]):
            github.forged.append(github.made(SWEEP + number, "01:00:09", state, status="queued"))
        for number in range(5):
            github.of(SWEEP + number)["status"] = "completed"
        github.late, github.unseen = {SWEEP + 5: "queued", SWEEP + 6: "requested"}, {SWEEP + 7, SWEEP + 8}
        named = f"sweep/{SWEEP + 5}/1 sweep/{SWEEP + 6}/1 unlisted/9 unlisted/10"
        self.assertEqual(github.sweep("01:00:40"), [LEAVES + named])

    def test_one_is_found_through_another_that_was_late_too(self):
        """The third sweep hears of the second alone, which could not read the first."""
        github = holding()
        github.late, github.behind = {SWEEP: "queued"}, {SWEEP}
        self.assertEqual(github.sweep("01:00:40"), [UNREAD])
        github.late = {SWEEP + 1: "pending"}
        # The last that ended for the lists is one that a person started again, and it left nothing. It had the first.
        again = {"run_attempt": 2, "run_started_at": "2026-12-20T02:29:00Z", "updated_at": "2026-12-20T02:29:09Z"}
        github.of(SWEEP - 1).update(again)
        self.assertEqual(github.sweep("02:30:00"), [f"{LEAVES}sweep/{SWEEP + 1}/1"])
        github.late = {}
        self.assertEqual((github.sweep("02:47:00"), github.started), ([STARTED, NONE], AGAIN))

    def test_one_that_overtook_the_last_one_is_read_too(self):
        """GitHub does not promise in which order the sweeps of a group go. The third was made after the second and
        played before it, and the second had it in no list."""
        github = EachSweep(run_of())
        github.unlisted = {41}
        self.assertEqual(github.sweep("01:00:20", woken_by=(41, 1), own=(SWEEP + 1, 1)), [TO_COME.format(1), HELD])
        github.unseen = {SWEEP + 1}
        self.assertEqual(github.sweep("01:00:30", own=(SWEEP, 1)), [NONE])
        github.of(SWEEP).update(created_at="2026-12-20T01:00:10Z", run_started_at="2026-12-20T01:00:10Z")
        github.unseen, github.jobs = set(), [job_of()]
        self.assertEqual((github.sweep("01:00:40"), github.started), ([STARTED, NONE], AGAIN))

    def test_an_old_one_that_a_person_started_again_accounts_for_the_newer_ones(self):
        """It has its old place. The lists had each of the others for an hour when it began, but for the last one."""
        github = EachSweep()
        for number, time in ((SWEEP, "01:00:09"), (SWEEP + 1, "01:45:00"), (SWEEP + 2, "01:45:01")):
            github.forged.append(github.made(number, time, said=[said("none")]))
        again = {"run_attempt": 2, "run_started_at": "2026-12-20T02:45:00Z", "updated_at": "2026-12-20T02:45:09Z"}
        github.of(SWEEP - 1).update(again)
        self.assertEqual(github.sweep("03:00:00"), [NONE])
        played = (f"{SWEEP - 1}/attempts/2", f"{SWEEP + 2}/attempts/1")
        read = [f"actions/runs/{one}/jobs?per_page=100" for one in played]
        self.assertEqual([path for path in github.paths if "attempts" in path], read)

    def test_a_run_that_two_of_them_left_is_read_for_the_attempt_that_ended_last(self):
        """GitHub gives the run as it was before the end of the attempt 3."""
        for words in (("41/3", "41/2"), ("41/2", "41/3")):
            with self.subTest(words):
                github = EachSweep(run_of(run_attempt=2), jobs=[job_of()])
                for number, word in enumerate(words):
                    github.forged.append(github.made(SWEEP + number, f"01:00:1{number}", said=[said(word)]))
                github.late = {SWEEP: RUNNING}
                self.assertEqual(github.sweep("01:00:40"), [OLDER.format(3), f"{LEAVES}41/3"])

    def test_this_sweep_looks_at_what_ended_since_the_last_one_that_it_read(self):
        """The run 41 ended at 01:00, before the one that the lists give as under way began, and after the other."""
        for late, started in (({}, []), ({SWEEP: RUNNING}, []), ({SWEEP: "queued"}, AGAIN)):
            with self.subTest(late):
                github = EachSweep(run_of(), jobs=[job_of()])
                github.forged.append(github.made(SWEEP, "01:00:10", said=[said("none")]))
                github.late = late
                github.sweep("01:00:40")
                self.assertEqual(github.started, started)


class AWordThatDoesNotCome(unittest.TestCase):
    """Then any run may have been left: all that GitHub still runs again is read, once. An hour is far more than a word
    takes."""

    def shown(self, **changed):
        """The lists have the run 41, which ended long before the last sweep whose word is there. Another one is under
        way, and has written nothing."""
        old = {"created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T01:00:00Z"}
        github = EachSweep(run_of(**old), jobs=[job_of()])
        github.forged.append({**github.made(SWEEP, "01:00:09", None), **changed})
        return github

    def test_one_that_ended_without_it(self):
        for ended in ("failure", "cancelled", "success", "timed_out"):
            with self.subTest(ended):
                changed = {"conclusion": ended, "updated_at": "2026-12-20T01:00:50Z", "said": []}
                github = self.shown(**changed)
                self.assertEqual((github.sweep("02:00:49"), github.started), ([UNREAD], []))
                github = self.shown(**changed)
                self.assertEqual((github.sweep("02:00:50"), github.started), ([STARTED, NONE], AGAIN))
                github.paths = []
                self.assertEqual(github.sweep("02:01:00"), [NONE])
                self.assertEqual([path for path in github.paths if f"/{SWEEP}" in path], [])

    def test_one_that_github_has_no_more(self):
        """Somebody deleted it, and a list has it still, or the sweep before named it."""
        for named in (False, True):
            with self.subTest(named=named):
                github = self.shown()
                if named:
                    github.sweep("01:00:40")
                    github.forged.remove(github.of(SWEEP))
                github.gone = {SWEEP}
                self.assertEqual((github.sweep("01:17:00"), github.started), ([STARTED, NONE], AGAIN))

    def test_one_that_no_list_ever_has(self):
        """Somebody deleted it, or the lists are late by more than an hour. It was made before the one after it."""
        github = self.shown()
        github.unseen = {SWEEP}
        self.assertEqual((github.sweep("01:00:40"), github.started), ([f"{LEAVES}unlisted/2"], []))
        self.assertEqual((github.sweep("02:00:39"), github.started), ([f"{LEAVES}unlisted/2"], []))
        self.assertEqual((github.sweep("02:00:40"), github.started), ([STARTED, NONE], AGAIN))
        github.runs[0].update(run_attempt=2)
        self.assertEqual((github.sweep("02:01:00"), github.started), ([NONE], AGAIN))

    def test_no_place_is_missing_for_one_that_a_list_has(self):
        """GitHub skipped it, it waits, or a pull request of a fork made it."""
        for changed, told in (
            ({"conclusion": "skipped"}, NONE),
            ({"status": "queued"}, UNREAD),
            ({"head_repository": "someone/fork"}, NONE),
        ):
            with self.subTest(changed):
                github = self.shown(**changed)
                self.assertEqual((github.sweep("01:00:40"), github.started), ([told], []))

    def test_a_place_that_was_named_is_no_sweep_after_all(self):
        """A list has it now, as one that GitHub skipped, or that a fork made."""
        for changed in ({"conclusion": "skipped"}, {"head_repository": "someone/fork"}):
            with self.subTest(changed):
                github = self.shown(**changed)
                github.unseen = {SWEEP}
                self.assertEqual(github.sweep("01:00:40"), [f"{LEAVES}unlisted/2"])
                github.unseen = set()
                self.assertEqual((github.sweep("01:00:50"), github.started), ([NONE], []))

    def test_this_sweep_can_be_missing_from_the_lists_too(self):
        github = self.shown()
        github.unseen = {SWEEP, SWEEP + 1}
        self.assertEqual((github.sweep("01:00:40"), github.started), ([f"{LEAVES}unlisted/2"], []))
        github = self.shown(conclusion="success", said=[said("none")])
        github.unseen = {SWEEP + 1}
        self.assertEqual((github.sweep("01:00:40"), github.started), ([NONE], []))

    def test_one_that_never_ends_for_github(self):
        """After thirty days nobody waits for its word."""
        github = self.shown(created_at="2026-11-20T01:17:00Z")
        self.assertEqual((github.sweep("01:16:59"), github.started), ([UNREAD], []))
        self.assertEqual((github.sweep("01:17:00"), github.started), ([STARTED, NONE], AGAIN))

    def test_what_the_others_left_is_read_all_the_same(self):
        """The run 5 is held, and no list has it."""
        github = self.shown(conclusion="failure", said=[])
        github.runs.append(run_of(id=5, conclusion=None))
        github.forged.append(github.made(SWEEP + 1, "01:00:20", said=[said("5/1")]))
        github.late = {SWEEP + 1: RUNNING}
        held = OLDER.format(1).replace("run 41", "run 5")
        self.assertEqual(github.sweep("02:00:40"), [held, STARTED, f"{LEAVES}5/1"])

    def test_one_that_github_skips_left_nothing(self):
        """The end of a run that starts nothing makes one, and the lists have it in the queue first."""
        github = self.shown(status="queued")
        self.assertEqual(github.sweep("01:00:40"), [UNREAD])
        github.of(SWEEP).update(conclusion="skipped", status="completed", said=[])
        self.assertEqual((github.sweep("01:17:00"), github.started), ([NONE], []))


class AWordThatAnotherSweepStoodInFor(unittest.TestCase):
    """It read what the sweep before that one left, and looked in the lists since. So that one can have left nothing
    more than a run which no list had yet, and thirty days are not read again."""

    def test_the_lists_are_read_again_from_an_hour_before_it(self):
        """The last sweep was made at 01:00:09 and lost its word. A list has a run an hour after its end."""
        for ended, started in (("00:00:09", AGAIN), ("00:00:08", [])):
            with self.subTest(ended):
                github = EachSweep(run_of(updated_at=f"2026-12-20T{ended}Z"), jobs=[job_of()])
                github.unlisted = {41}
                lost = {"updated_at": "2026-12-20T01:00:20Z", "said": []}
                github.forged.append(github.made(SWEEP, "01:00:09", "failure", **lost))
                self.assertEqual(github.sweep("01:00:40"), [UNREAD])
                github.unlisted = set()
                self.assertEqual((github.sweep("02:00:19"), github.started), ([UNREAD], []))
                self.assertEqual((github.sweep("02:00:20")[-1], github.started), (NONE, started))
                github.paths = []
                self.assertEqual(github.sweep("02:00:30"), [NONE])
                self.assertEqual([path for path in github.paths if f"/{SWEEP}/" in path], [])

    def test_thirty_days_are_read_once_for_many_that_wrote_nothing(self):
        """Each sweep before this rule wrote none, and twelve of them can end in an hour. The run 41 failed on its own,
        so each reading of the thirty days asks for its jobs."""
        old = {"created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T01:00:00Z"}
        github = EachSweep(run_of(**old), jobs=[ran(410, "failure")])
        github.forged = [github.made(SWEEP + number, f"00:{5 * number:02}:00", said=[]) for number in range(12)]
        # What an older one left is among those, and its own words are not asked for.
        github.forged.append(github.made(SWEEP - 1, "00:00:00", said=[]))
        self.assertEqual(github.sweep("01:00:00")[-1].count("sweep/"), 11)
        self.assertEqual([path for path in github.paths if str(SWEEP - 1) in path], [])
        for now in ("01:06:00", "01:17:00", "01:40:00", "01:59:00", "02:30:00"):
            github.sweep(now)
        self.assertEqual(github.sweep("02:40:00"), [NONE])
        self.assertEqual(github.asked.count("actions/runs/41/jobs?filter=latest&per_page=100"), 1)


class ASweepThatIsStartedAgain(unittest.TestCase):
    """The lists have the last attempt of a run alone, and what the one before it wrote is under its own."""

    def test_the_second_attempt_reads_what_the_first_left(self):
        github = holding()
        self.assertEqual((github.sweep("01:00:40", own=(SWEEP, 2)), github.started), ([STARTED, NONE], AGAIN))

    def test_so_does_another_sweep_that_goes_before_it(self):
        github = holding()
        github.forged.append(github.made(SWEEP, "01:00:20", None, run_attempt=2, status="queued"))
        github.own = (SWEEP + 1, 1)
        self.assertEqual(github.sweep("01:00:40"), [STARTED, f"{LEAVES}sweep/{SWEEP}/2"])


class TheListsOfTheSweeps(unittest.TestCase):
    def test_one_that_goes_on_while_they_are_read_is_in_one_of_them(self):
        """It is in the queue, waits for its group, is in the queue again for a machine, plays and ends."""
        life = ("requested", "queued", "pending", "queued", RUNNING, None)
        for ended in ENDED.SWEPT:
            for states in combinations_with_replacement(life if ended == "success" else life[-2:], 8):
                github = EachSweep()
                github.forged = [github.made(SWEEP, "01:00:09", ended)]
                now = iter(states)

                def answers(arguments, github=github, now=now):
                    # The one for all has the last hundred alone.
                    if "&status=" not in arguments[0]:
                        return ""
                    if "event=workflow_run" in arguments[0]:
                        github.late = {SWEEP: next(now)}
                    return github(arguments)

                self.assertIn((SWEEP, 1), ENDED.Lists(answers, REPO).sweeps, states)

    def test_one_whose_end_is_known_to_one_answer_alone_is_in_the_one_for_all(self):
        """The answer for those that go on has it no more, and the one for those that succeeded has it not yet."""
        for late in ({}, {SWEEP: RUNNING}):
            with self.subTest(late):
                github = holding()
                github.behind, github.own = {SWEEP}, (SWEEP + 1, 1)

                def answers(arguments, github=github, late=late):
                    by_state = "&status=" in arguments[0]
                    goes_on = "&status=in_progress" in arguments[0]
                    github.late = ({} if goes_on else {SWEEP: RUNNING}) if by_state else late
                    return github(arguments)

                now = datetime.fromisoformat("2026-12-20T01:00:40+00:00")
                word = ENDED.last_sweep(answers, REPO, github.own, now)
                self.assertEqual(word.word, ({41: 1}, [], []))

    def test_one_that_waits_since_a_hundred_others_is_in_the_answer_for_its_state(self):
        github = holding()
        github.late, github.behind = {SWEEP: "pending"}, {SWEEP}
        for number in range(100):
            github.forged.append(github.made(SWEEP + 1 + number, "01:00:20", "skipped", said=[]))
        github.paths = []
        self.assertEqual(github.sweep("01:00:40"), [UNREAD])
        self.assertEqual([path for path in github.paths if re.search(r"/70000\d\d", path)], self.asked_of(SWEEP - 1))

    def test_the_pages_before_are_read_until_one_goes_back_to_the_last_sweep(self):
        """GitHub skipped each that came since, and no list by state has one of these."""
        # This one is on the first page too.
        for skipped, pages in ((99, 1), (100, 2), (199, 2), (200, 3)):
            with self.subTest(skipped):
                github = EachSweep()
                github.forged.append(github.made(SWEEP, "01:00:09", said=[said("none")]))
                for number in range(1, skipped + 1):
                    github.forged.append(github.made(SWEEP + number, "01:00:20", "skipped", said=[]))
                self.assertEqual(github.sweep("01:00:40"), [NONE])
                asked = [f"actions/workflows/job-retry.yml/runs?page={1 + page}&per_page=100" for page in range(pages)]
                self.assertEqual([path for path in github.paths if "job-retry" in path and "event=" not in path], asked)

    def test_a_sweep_that_only_such_a_page_has_is_read(self):
        """No list by state is asked for one that timed out, and a hundred runs came since."""
        for named in (False, True):
            with self.subTest(named=named):
                github = holding()
                github.of(SWEEP)["conclusion"] = "timed_out"
                for number in range(100):
                    github.forged.append(github.made(SWEEP + 1 + number, "01:00:20", "skipped", said=[]))
                if named:
                    # A sweep that is in the lists did not have it, and names its place.
                    github.forged.append(github.made(SWEEP + 101, "01:00:30", said=[said("unlisted/2")]))
                self.assertEqual((github.sweep("01:00:40"), github.started), ([STARTED, NONE], AGAIN))

    def test_no_page_is_read_once_one_goes_back_further(self):
        """The place 153 is missing for good, and the pages after the second have older runs alone."""
        github = EachSweep()
        for number in range(400):
            github.forged.append(github.made(SWEEP + number, "01:00:09", "skipped", said=[]))
        github.forged.append(github.made(SWEEP + 400, "01:00:20", said=[said("unlisted/153")]))
        github.unseen = {SWEEP + 151}
        self.assertEqual(github.sweep("01:00:40"), [f"{LEAVES}unlisted/153"])
        pages = [f"actions/workflows/job-retry.yml/runs?page={page}&per_page=100" for page in (1, 2, 3)]
        self.assertEqual([path for path in github.paths if "?page=" in path], pages)
        # One that is missing on a page that was read hides none on the page before.
        github.unseen, github.paths = {SWEEP + 300}, []
        github.forged.append(github.made(SWEEP + 402, "01:00:50", said=[said("unlisted/153 unlisted/302")]))
        self.assertEqual(github.sweep("01:01:00"), [f"{LEAVES}unlisted/302"])

    @staticmethod
    def asked_of(number):
        return [f"actions/runs/{number}/attempts/1/jobs?per_page=100", f"check-runs/{number}1/annotations?per_page=100"]

    def test_the_last_one_that_played_is_the_last_however_it_ended(self):
        """One that GitHub skipped played nothing. What another left is read, whatever GitHub calls its end."""
        for ended in ("success", "failure", "cancelled", "timed_out", "startup_failure"):
            with self.subTest(ended):
                github = holding()
                github.of(SWEEP)["conclusion"] = ended
                github.forged.append(github.made(SWEEP + 1, "01:00:30", "skipped", said=[]))
                self.assertEqual((github.sweep("01:00:40"), github.started), ([STARTED, NONE], AGAIN))

    def test_the_whole_commands(self):
        asked = []

        def answers(arguments):
            asked.append(arguments)
            path = arguments[0].removeprefix("repos/o/r/")
            if "/runs?" in path:
                ours = {"id": 51, "run_number": 5, "run_attempt": 3, "status": "completed", "conclusion": "success"}
                ours |= {"event": "workflow_run", "head_branch": "main", "head_repository": REPO}
                ours |= {"created_at": "2026-12-20T01:00:51Z", "updated_at": "2026-12-20T01:01:00Z"}
                ours |= {"run_started_at": "2026-12-20T01:00:52Z"}
                skipped = {"id": 52, "run_number": 6, "conclusion": "skipped", "updated_at": "2026-12-20T01:02:00Z"}
                if "status=" not in path:
                    return json.dumps({**ours, **skipped})
                return json.dumps(ours) if "event=workflow_run&status=success" in path else ""
            told = '{"title": "Next sweep reads again", "message": "41/1 sweep/7/2 5/12 unlisted/4"}'
            return {
                "actions/runs/51/attempts/3/jobs?per_page=100": '{"id": 510}',
                "check-runs/510/annotations?per_page=100": '{"title": "Job retry", "message": "7/1"}\n' + told,
                "actions/runs/60/attempts/2": '{"run_number": 7, "created_at": "2026-12-20T01:16:59Z"}',
                "actions/runs/60/attempts/1": '{"status": "completed", "conclusion": "skipped"}',
                "actions/runs/7/attempts/2": json.dumps(
                    {"status": "queued", "conclusion": None, "created_at": "2026-12-20T01:00:00Z"}
                ),
            }[path]

        now, began = (datetime.fromisoformat(f"2026-12-20T{at}+00:00") for at in ("01:17:00", "01:00:51"))
        self.assertEqual(ENDED.last_sweep(answers, REPO, (60, 2), now), (began, ({41: 1, 5: 12}, [(7, 2)], [4])))
        listed = "repos/o/r/actions/workflows/job-retry.yml/runs?branch=main&event={}&status={}&per_page=100"
        of_a_sweep = "{status, run_number, run_started_at, " + ENDED.FIELDS + "}"
        fields = "{id, run_attempt, status, run_number, run_started_at, created_at, updated_at, event, conclusion"
        fields += ", head_branch, head_repository: .head_repository.full_name}"
        states = ("requested", "queued", "pending", "queued", "in_progress", "success", "failure", "cancelled")
        note = ".[] | {title, message, path, start_line, annotation_level}"
        self.assertEqual(
            asked,
            [
                *(
                    [listed.format(event, state), "--jq", f".workflow_runs[] | {fields}"]
                    for event in ("schedule", "workflow_run")
                    for state in states
                ),
                [
                    "repos/o/r/actions/workflows/job-retry.yml/runs?page=1&per_page=100",
                    "--jq",
                    f".workflow_runs[] | {fields}",
                ],
                ["repos/o/r/actions/runs/51/attempts/3/jobs?per_page=100", "--jq", ".jobs[] | {id}"],
                ["repos/o/r/check-runs/510/annotations?per_page=100", "--jq", note],
                ["repos/o/r/actions/runs/7/attempts/2", "--jq", of_a_sweep],
                ["repos/o/r/actions/runs/60/attempts/1", "--jq", of_a_sweep],
                ["repos/o/r/actions/runs/60/attempts/2", "--jq", of_a_sweep],
            ],
        )


if __name__ == "__main__":
    unittest.main()

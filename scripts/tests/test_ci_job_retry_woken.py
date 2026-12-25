"""The run whose end started a sweep of job-retry.yml (scripts/ci_job_retry.py, ADR-0061), played as it is started.

A list of GitHub can lack a run for some seconds after its end: the run 51703929510 of this repository ended at 02:08:20
on 25 December 2026. Its own endpoint gave it as ended at 02:08:21, and the list of the runs had it at 02:08:25, not yet
at 02:08:23."""

import re
import subprocess
import sys
import unittest
from contextlib import redirect_stdout
from datetime import datetime
from io import StringIO
from pathlib import Path
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_job_retry as RETRY  # noqa: E402, N812
from test_ci_job_retry import HERE, LEAVES, NONE, REPO, SHA, GitHub, Machines, at  # noqa: E402
from test_ci_job_retry import job_of, of_a_pull, pull, ran, run_of, shown, silent  # noqa: E402
from test_ci_newer_run import pipeline_of  # noqa: E402

STARTED = ["jobs/410/rerun"]
AGAIN = "run 41: GitHub gave a job no machine: attempt 2 started"
OLDER = "run 41: GitHub still gives it as it was before the end of attempt {}: the next sweep reads it again"


def played(github, *ended, now="01:00:09", at_time="2026-12-20T01:00:00Z"):
    """How the program ends for this GitHub, and what it writes. The end of a run gives its number and its attempt, and
    the schedule gives neither: GitHub writes nothing for what an event does not have."""
    number, attempt, time = map(str, (*ended, at_time) if ended else ("", "", ""))
    named = {"GH_REPO": REPO, "ENDED_RUN": number, "ENDED_ATTEMPT": attempt, "ENDED_AT": time}
    named |= {"RUN_ID": str(HERE), "RUN_ATTEMPT": "1"}
    clock, out = mock.Mock(wraps=datetime, now=lambda zone: at(now)), StringIO()
    with mock.patch.object(RETRY, "gh_api", github), mock.patch.object(RETRY, "datetime", clock):
        with mock.patch.dict("os.environ", named), redirect_stdout(out):
            return RETRY.main(), [shown(line) for line in out.getvalue().splitlines()]


class TheRunThatWokeTheSweep(unittest.TestCase):
    def test_it_is_looked_into_though_no_list_has_it_yet(self):
        for name, run, pulls in (("of main", run_of(), ()), ("of a pull request", of_a_pull(), [pull(SHA)])):
            with self.subTest(name):
                github = GitHub([run], [job_of()], pulls)
                github.unlisted = {41}
                self.assertEqual(played(github, 41, 1), (0, [AGAIN, NONE]))
                self.assertEqual(github.started, STARTED)

    def test_a_sweep_that_succeeded_without_it_takes_nothing_from_a_later_one(self):
        """The hourly one began five seconds after that end, and read a list that did not have it. The one that its end
        woke starts it, and so does the next hourly one when GitHub woke none."""
        for woken_by, now in (((41, 1), "01:00:09"), ((), "02:00:05")):
            with self.subTest(woken_by):
                github = GitHub([run_of()], [job_of()])
                github.unlisted = {41}
                self.assertEqual((played(github, now="01:00:05"), github.started), ((0, [NONE]), []))
                github.unlisted, github.last = set(), "2026-12-20T01:00:05Z"
                self.assertEqual(played(github, *woken_by, now=now), (0, [AGAIN, NONE]))
                self.assertEqual(github.started, STARTED)

    def test_a_person_can_start_its_sweep_again_and_nothing_is_done_twice(self):
        """GitHub gives that sweep the same end again, days later. Others have dealt with it since."""
        github = GitHub([run_of()], [job_of()], last="2026-12-20T02:00:01Z")
        self.assertEqual((played(github, 41, 1, now="09:00:00"), github.started), ((0, [NONE]), []))
        self.assertEqual([path for path in github.asked if "/runs/41" in path], [])

    def test_one_that_the_lists_have_too_is_started_once(self):
        github = GitHub([run_of()], [job_of()])
        self.assertEqual((played(github, 41, 1), github.started), ((0, [AGAIN, NONE]), STARTED))
        # Started again by the sweep before this one, it goes on, or ended well.
        for later in ([ran(500)], [ran(500, None)]):
            again = Machines(run_of(), [job_of()], later)
            self.assertEqual([played(again, 41, 1)[0] for _ in range(2)], [0, 0])
            self.assertEqual(again.started, STARTED)

    def test_the_older_one_still_comes_first(self):
        """Where nobody knows whether two runs have one group, the newer one stops the older."""
        github = GitHub([run_of(id=40), run_of()], [job_of(id=400, run=40), job_of()])
        self.assertEqual(played(github, 41, 1)[0], 0)
        self.assertEqual(github.started, ["jobs/400/rerun", *STARTED])

    def test_the_sweep_before_still_stands_for_the_others(self):
        """The lists have the time of the last end that they know."""
        old = {"created_at": "2026-12-19T22:00:00Z", "updated_at": "2026-12-19T23:30:00Z"}
        github = GitHub([run_of(id=40, **old), run_of(**old)], [job_of(id=400, run=40), job_of()])
        self.assertEqual((played(github, 41, 1), github.started), ((0, [AGAIN, NONE]), STARTED))

    def test_an_answer_that_is_older_than_its_end_is_none(self):
        """The next sweep reads the run again by its number, and this one is no failure."""
        for name, changed, attempt in (
            ("it goes on", {"conclusion": None}, 1),
            ("the attempt before", {}, 2),
            ("it goes on, at that attempt", {"conclusion": None, "run_attempt": 2}, 2),
        ):
            with self.subTest(name):
                other = run_of(id=42)
                github = GitHub([run_of(**changed), other], [job_of(), job_of(id=420, run=42)])
                started = "run 42: GitHub gave a job no machine: attempt 2 started"
                said = [OLDER.format(attempt), started, f"{LEAVES}41/{attempt}"]
                self.assertEqual(played(github, 41, attempt), (0, said))
                self.assertEqual(github.started, ["jobs/420/rerun"])

    def test_one_that_somebody_started_again_since_is_no_error(self):
        goes_on = GitHub([run_of(run_attempt=2, conclusion=None)], [job_of()])
        self.assertEqual((played(goes_on, 41, 1), goes_on.started), ((0, [NONE]), []))
        # That attempt can have ended before this sweep has its turn.
        ended = GitHub([run_of(run_attempt=2)], [job_of()])
        self.assertEqual((played(ended, 41, 1)[0], ended.started), (0, STARTED))

    def test_it_is_held_to_what_is_asked_of_any_other(self):
        for name, run, pulls in (
            ("the main of a fork", run_of(head_repository="someone/fork"), ()),
            ("one that succeeded", run_of(conclusion="success"), ()),
            ("a first attempt that somebody cancelled", run_of(conclusion="cancelled"), ()),
            ("a pull request that is closed", of_a_pull(), [pull(SHA, state="closed")]),
        ):
            with self.subTest(name):
                github = GitHub([run], [job_of()], pulls)
                self.assertEqual((played(github, 41, 1), github.started), ((0, [NONE]), []))

    def test_it_waits_as_any_other(self):
        """For a service that did not answer, or for another run: that sweep tells the next one of it."""
        github = GitHub([run_of()], [silent()])
        until = "run 41: a job got no answer: runs again after 2026-12-20T02:00:00Z"
        self.assertEqual(played(github, 41, 1), (0, [until, f"{LEAVES}41/1/after/2026-12-20T02:00:00Z"]))
        newer = pipeline_of(None, 43, None)
        github = GitHub([pipeline_of(7, 41, "failure"), newer], [job_of()], [pull(SHA)])
        github.unlisted, github.last = {41}, "2026-12-20T01:00:05Z"
        status, (waits, told) = played(github, 41, 1)
        self.assertIn("run 41: GitHub gave a job no machine: waits for the end of run 43", waits)
        self.assertEqual((status, told), (0, f"{LEAVES}41/1"))

    def test_one_that_is_gone_is_named_and_stops_no_other(self):
        """Somebody deleted it. No sweep fails for it, or each would from then on."""
        github = GitHub([run_of(id=42)], [job_of(id=420, run=42)])
        started = "run 42: GitHub gave a job no machine: attempt 2 started"
        self.assertEqual(played(github, 41, 1), (0, ["run 41: GitHub has it no more", started, NONE]))
        self.assertEqual(github.started, ["jobs/420/rerun"])

    def test_one_that_github_refuses_to_give_is_no_run_that_is_gone(self):
        """A failure of GitHub says nothing of the run: the sweep ends red, and the next one reads it again."""

        class Refuses(GitHub):
            def answer(self, path, jq):
                if path == "actions/runs/41":
                    raise subprocess.CalledProcessError(1, "gh", stderr=b"gh: Server Error (HTTP 502)")
                return super().answer(path, jq)

        github = Refuses([run_of(id=42)], [job_of(id=420, run=42)])
        status, lines = played(github, 41, 1)
        self.assertEqual((status, lines[0]), (1, "::error title=Job retry::run 41: CalledProcessError"))
        left = f"{LEAVES}41/1/refused/2026-12-20T01:00:09Z"
        self.assertEqual((lines[-1], github.started), (left, ["jobs/420/rerun"]))

    def test_it_is_asked_with_the_fields_of_the_others(self):
        asked = []

        def answers(arguments):
            asked.append(arguments)
            return "0" if arguments[-1] == ".total_count" else ""

        self.assertEqual(played(answers, 41, 1)[0], 1)
        [alone] = [arguments for arguments in asked if arguments[0] == f"repos/{REPO}/actions/runs/41"]
        listed = next(one[-1] for one in asked if "/runs?status=" in one[0] and one[-1] != ".total_count")
        fields = re.fullmatch(r"\.workflow_runs\[\] \| {(.+)}", listed)[1]
        self.assertEqual(alone[1:], ["--jq", f"{{{fields}}}"])


class TheWorkflowOfTheSweep(unittest.TestCase):
    def test_the_event_gives_the_run_and_its_attempt_and_github_those_of_the_sweep(self):
        text = (ROOT / ".github/workflows/job-retry.yml").read_text(encoding="utf-8")
        job = yaml.safe_load(text)["jobs"]["retry"]
        [step] = [step for step in job["steps"] if "scripts/ci_job_retry.py" in step.get("run", "")]
        ended = {name: value for name, value in step["env"].items() if name.startswith("ENDED_")}
        of = "github.event.workflow_run"
        given = {"ENDED_RUN": "id", "ENDED_ATTEMPT": "run_attempt", "ENDED_AT": "updated_at"}
        self.assertEqual(ended, {name: f"${{{{ {of}.{field} }}}}" for name, field in given.items()})
        own = {name: value for name, value in step["env"].items() if name.startswith("RUN_")}
        self.assertEqual(own, {"RUN_ID": "${{ github.run_id }}", "RUN_ATTEMPT": "${{ github.run_attempt }}"})


if __name__ == "__main__":
    unittest.main()

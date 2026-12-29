"""What starts again in a run that GitHub calls cancelled (scripts/ci_job_retry.py, ADR-0061).

It says so of an attempt that only copied a job without a machine, and of a run that somebody cancelled."""

import sys
import unittest
from datetime import datetime
from pathlib import Path

import yaml

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(SCRIPTS), str(SCRIPTS / "tests")]
import ci_ended_jobs as JOBS  # noqa: E402, N812
import ci_ended_runs as ENDED  # noqa: E402, N812
import ci_job_retry as RETRY  # noqa: E402, N812
import ci_past_sweeps as PAST  # noqa: E402, N812
import test_ci_job_retry as github  # noqa: E402
from test_ci_job_retry import CUT, job_of, lost, ran, run_of  # noqa: E402
from test_diagram_claims import answer  # noqa: E402

# When a job ended that the attempt of `second` ran.
ITS_OWN = {"completed_at": "2026-12-20T00:55:00Z"}
# Who cancelled the other job, in words that GitHub wrote, and one that had not begun, of which it writes nothing.
SOMEBODY = {
    "a person took it out of the queue": job_of(note="The run was canceled by @someone."),
    "a newer run stopped it": ran(
        412, "cancelled", note="Canceling since a higher priority waiting request for gate-pr-522 exists"
    ),
    "its time was over": ran(412, "cancelled", note="The job has exceeded the maximum execution time of 1h0m0s"),
    "it had not begun": job_of(runner_id=None, note=None),
}
SOMEBODY = {who: {**job, "id": 412, "name": "merge", **ITS_OWN} for who, job in SOMEBODY.items()}


def second(**changed):
    """The attempt after the first of a run that was started again, which ended cancelled."""
    began = {"run_attempt": 2, "run_started_at": "2026-12-20T00:52:00Z"}
    return run_of(**{"conclusion": "cancelled", **began, **changed})


class TheRun51537229102(unittest.TestCase):
    """The Pipeline of the pull request 659 of this repository, 24 December 2026, as GitHub gave it, less the jobs that
    did the same as the first. It had two jobs without a machine and a failure of its own."""

    HEAD, MERGE = "29401ebe8f9c6d7b516a2c109d97152042036f04", "39de7f7f563b964f975c0e6947e9e115a77c9902"
    RUN = {
        "id": 51537229102,
        "path": ".github/workflows/pipeline.yml",
        "event": "pull_request",
        "head_branch": "claude/review-notes-179809649615697",
        "head_sha": HEAD,
        "referenced_workflows": [
            {
                "path": f"{github.REPO}/.github/workflows/rattle-proof.yml@{MERGE}",
                "sha": MERGE,
                "ref": "refs/pull/659/merge",
            }
        ],
        "created_at": "2026-12-24T07:35:12Z",
    }

    @staticmethod
    def attempt(*jobs):
        fields = ("id", "name", "conclusion", "runner_id", "steps", "completed_at", "failed", "note")
        found = [dict(zip(fields, job)) for job in jobs]
        return [
            {
                **job,
                "run": 51537229102,
                "completed_at": f"2026-12-24T{job['completed_at']}Z",
                "title": "",
                "reached": job["failed"],
            }
            for job in found
        ]

    def setUp(self):
        unit, merge = ["Read the parts of the unit command as one run"], ["Require the test jobs of this run"]
        error, none = "Process completed with exit code 1.", github.NOTE
        self.first = self.attempt(
            (159277457921, "contract", "success", 1000142120, 8, "07:39:41", [], None),
            (159279558118, "install (macos-latest)", "cancelled", 0, 0, "08:07:15", [], none),
            (159279558257, "environment (macos-latest)", "cancelled", 0, 0, "08:09:47", [], none),
            (159287703390, "unit", "failure", 1000142199, 8, "07:57:03", unit, error),
            (159295035766, "merge", "failure", 1000142239, 5, "08:10:20", merge, error),
        )
        self.second = self.attempt(
            (159296860775, "contract", "success", 1000142120, 8, "07:39:41", [], None),
            (159296808463, "install (macos-latest)", "success", 1000142251, 7, "08:17:07", [], None),
            (159296886824, "environment (macos-latest)", "cancelled", None, 0, "08:09:47", [], None),
            (159296814188, "unit", "failure", 1000142199, 8, "07:57:03", unit, None),
            (159299008217, "merge", "failure", 1000142258, 5, "08:22:00", merge, error),
        )

    def swept(self, now, before=(), jobs=(), **run):
        pulls = [github.pull(self.HEAD, number=659)]
        fake = github.GitHub([run_of(**self.RUN, **run)], jobs, pulls, last="2026-12-24T07:59:00Z", before=before)
        told = RETRY.sweep(fake, github.REPO, datetime.fromisoformat(f"2026-12-24T{now}+00:00"), github.ALONE)
        return github.of_the_runs(told), fake.started

    def test_each_of_the_two_jobs_without_a_machine_has_its_turn(self):
        said = "run 51537229102: GitHub gave a job no machine: attempt"
        # What the sweep 51542738378 did.
        told = self.swept("08:10:23", jobs=self.first, updated_at="2026-12-24T08:10:21Z")
        self.assertEqual(told, ([(True, f"{said} 2 started, 1 more after it")], ["jobs/159279558118/rerun"]))
        ended = {"run_attempt": 2, "conclusion": "cancelled", "updated_at": "2026-12-24T08:22:01Z"}
        ended |= {"run_started_at": "2026-12-24T08:10:21Z"}
        told = self.swept("08:22:03", self.first, self.second, **ended)
        self.assertEqual(told, ([(True, f"{said} 3 started")], ["jobs/159296886824/rerun"]))


class ARunThatEndedCancelled(unittest.TestCase):
    def test_what_got_no_answer_beside_two_jobs_without_a_machine_is_asked_again_too(self):
        jobs = [
            job_of(id=1, completed_at="2026-12-20T00:40:00Z"),
            job_of(id=2, name="install"),
            ran(3, "failure", "Resolve protected merge", note="GITHUB", title="No answer", name="merge"),
        ]
        fake = github.Machines(run_of(), jobs, [ran(4), ran(5), ran(6)])
        # The copy of the last one has none of what it wrote: that is read on the job that ran.
        ends = [fake.runs[0]["conclusion"]]
        for now in ("01:00:09", "01:10:00", "01:20:00", "02:00:09", "03:00:09"):
            github.swept(fake, now)
            ends.append(fake.runs[0]["conclusion"])
        self.assertEqual(fake.started, ["jobs/1/rerun", "jobs/1002/rerun", "jobs/3003/rerun"])
        self.assertEqual(ends, ["failure", "cancelled", "failure", "failure", "success", "success"])

    def test_a_job_that_github_cut_itself_and_only_copied_starts_again(self):
        cut = ran(410, "cancelled", note=CUT, steps=0)
        for ended in ("cancelled", "failure"):
            with self.subTest(ended):
                run = second(conclusion=ended)
                fake = github.GitHub(
                    [run], [{**cut, "id": 420, "note": None}], before=[cut], last="2026-12-20T01:30:00Z"
                )
                self.assertEqual(
                    github.swept(fake, "02:00:09"), [(True, "run 41: GitHub lost a job again: attempt 3 started")]
                )
                self.assertEqual(fake.started, ["jobs/420/rerun"])

    def test_one_that_somebody_cancelled_is_left_as_it_is(self):
        """Its other jobs would have started again in a run that nobody cancelled."""
        copied = {"id": 420, "runner_id": None, "note": None}
        for who, stopped in SOMEBODY.items():
            for what, job, before in (
                ("without a machine", job_of(**ITS_OWN), []),
                ("without a machine, and only copied", job_of(**copied), [job_of()]),
                ("lost", lost(410, **ITS_OWN), []),
                ("without an answer", github.silent(410, **ITS_OWN), []),
            ):
                for ended, starts in (("cancelled", False), ("failure", True)):
                    with self.subTest(what, who=who, ended=ended):
                        jobs = [job, stopped]
                        fake = github.GitHub(
                            [second(conclusion=ended)], jobs, before=before, last="2026-12-20T00:59:59Z"
                        )
                        told = github.swept(fake, "02:00:09")
                        self.assertEqual((len(told), len(fake.started)), (starts, starts))

    def test_a_first_attempt_that_ended_so_is_not_looked_into(self):
        """It copied no job: one of its own was cancelled."""
        for attempt, looked in ((1, []), (2, ["actions/runs/41/jobs?filter=latest&per_page=100"])):
            with self.subTest(attempt=attempt):
                fake = github.GitHub([second(run_attempt=attempt)], [SOMEBODY["its time was over"]])
                self.assertEqual(github.swept(fake), [])
                self.assertEqual([path for path in fake.asked if "/jobs?" in path], looked)

    def test_no_job_of_a_matrix_is_cancelled_because_another_one_failed(self):
        """GitHub does it unless the workflow says no, and a run with such a job would look like a cancelled one."""
        found = 0
        for path in sorted(JOBS.WORKFLOWS.glob("*.yml")):
            for name, job in yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"].items():
                if "strategy" in job:
                    found += 1
                    with self.subTest(path.name, job=name):
                        self.assertIs(job["strategy"].get("fail-fast"), False)
        self.assertGreater(found, 0)

    def test_the_end_of_a_run_wakes_the_program_exactly_when_it_reads_that_run(self):
        flow = yaml.safe_load((JOBS.WORKFLOWS / PAST.SELF).read_text(encoding="utf-8"))
        condition = flow["jobs"]["retry"]["if"]
        self.assertTrue(answer(condition, {"event_name": "schedule"}))
        # source: https://docs.github.com/en/rest/checks/runs#create-a-check-run, `conclusion`
        ends = ("failure", "cancelled", "success", "neutral", "skipped", "stale", "timed_out", "action_required")
        for end in (*ends, "startup_failure"):
            for attempt in (1, 2, 3):
                with self.subTest(end, attempt=attempt):
                    run = {"conclusion": end, "run_attempt": attempt}
                    wakes = answer(condition, {"event_name": "workflow_run", "event": {"workflow_run": run}})
                    self.assertIs(wakes, ENDED.ended_badly(run))


if __name__ == "__main__":
    unittest.main()

"""What a newer run is to one that has to start again, from sweep to sweep (scripts/ci_run_awaited.py, ADR-0061).

A workflow lets the newer run of a pull request cancel the older one. GitHub writes in a run of the Pipeline for which
pull request it is, and not in every one. The older run is replaced by one that is known to be of its own pull request.
One of which GitHub does not say it replaces nothing for sure: it is waited for while it goes on, since the older run,
started again, could cancel it, and counts for nothing once it has ended."""

import json
import re
import sys
import unittest
from datetime import datetime
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(SCRIPTS), str(SCRIPTS / "tests")]
import ci_ended_runs as ENDED  # noqa: E402, N812
import ci_job_retry as RETRY  # noqa: E402, N812
from test_ci_job_retry import REPO, SHA, GitHub, job_of, lost, next_from, of_a_pull, pull, ran, run_of  # noqa: E402

PIPELINE = ".github/workflows/pipeline.yml"
CODEQL = ".github/workflows/codeql.yml"
NO_MACHINE = "run 5: GitHub gave a job no machine: "
AGAIN = ["jobs/410/rerun"]
# The last line of a sweep that held no run.
NEXT = next_from("01:00:09")


def pipeline_of(number, identity, ended="success", **changed):
    """A Pipeline of this pull request, or one in which GitHub names none; `ended` is None while it goes on."""
    call = {"path": f"{REPO}/.github/workflows/rattle-proof.yml@{SHA}", "sha": SHA, "ref": f"refs/pull/{number}/merge"}
    named = {"path": PIPELINE, "referenced_workflows": [call] if number else []}
    return of_a_pull(**{**named, "id": identity, "conclusion": ended, **changed})


class Sweeps(GitHub):
    """A GitHub that keeps what each sweep of job-retry.yml leaves for the next one: when it began, and what it wrote on
    its job, once it succeeded."""

    def __init__(self, *runs, jobs=None, pulls=None):
        jobs = [job_of(run=5)] if jobs is None else jobs
        super().__init__(list(runs), jobs, [pull(SHA), pull(SHA, number=8)] if pulls is None else pulls)

    def sweep(self, now, day=20, woken_by=None):
        """What the sweep that begins at that time says, started by the end of that attempt of that run."""
        told = list(RETRY.sweep(self, REPO, datetime.fromisoformat(f"2026-12-{day}T{now}+00:00"), woken_by))
        lines = [line for _, line in told]
        # A run that waits is dealt with: the sweep that ends in red would look at everything again.
        self.ended = {done for done, _ in told}
        if all(done for done, _ in told):
            self.last = f"2026-12-{day}T{now}Z"
            found = (re.fullmatch(r"::notice title=(.+?)::(.+)", line) for line in lines)
            self.said = [{"title": note[1], "message": note[2], "path": ".github"} for note in found if note]
        return lines

    def change(self, identity, **changed):
        [run] = [run for run in self.runs if run["id"] == identity]
        run.update(changed)


class WhatANewerRunIs(unittest.TestCase):
    def test_one_that_ended_without_a_number_stands_for_none(self):
        """The run 5 is of the pull request 7. The run 9 is of the same branch, opened into another base too: it ended,
        and GitHub does not say of which pull request it was. The numbers give a group to each, so it cancelled
        nothing, and the job without a machine is of an open pull request."""
        for ended in ("success", "failure", "cancelled"):
            with self.subTest(ended):
                github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, ended))
                self.assertIn(NO_MACHINE + "attempt 2 started", github.sweep("01:00:09"))
                self.assertEqual(github.started, AGAIN)

    def test_one_of_the_same_pull_request_stands_for_it_dead_or_alive(self):
        for ended in ("success", "failure", "cancelled", None):
            with self.subTest(ended):
                # The run 9 failed for its own reason.
                jobs = [job_of(run=5), ran(490, "failure", run=9)]
                github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(7, 9, ended), jobs=jobs)
                self.assertEqual((github.sweep("01:00:09"), github.started), ([NEXT], []))

    def test_one_of_another_pull_request_stands_for_none_dead_or_alive(self):
        for ended in ("success", None):
            with self.subTest(ended):
                github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(8, 9, ended))
                self.assertEqual(github.sweep("01:00:09"), [NO_MACHINE + "attempt 2 started", NEXT])

    def test_the_run_itself_can_be_the_one_without_a_number(self):
        for ended, started in (("success", AGAIN), (None, [])):
            with self.subTest(ended):
                github = Sweeps(pipeline_of(None, 5, "failure"), pipeline_of(7, 9, ended))
                github.sweep("01:00:09")
                self.assertEqual(github.started, started)

    def test_a_workflow_whose_runs_have_no_number_is_judged_so_too(self):
        """CodeQL calls no workflow, so none of its runs has one."""
        named = {"path": CODEQL, "referenced_workflows": []}
        for ended, started in (("success", AGAIN), (None, [])):
            with self.subTest(ended):
                github = Sweeps(pipeline_of(None, 5, "failure", **named), pipeline_of(None, 9, ended, **named))
                github.sweep("01:00:09")
                self.assertEqual(github.started, started)

    def test_on_main_the_branch_says_it_and_no_number_is_looked_for(self):
        named = {"path": CODEQL, "event": "push"}
        for ended in ("success", None):
            with self.subTest(ended):
                github = Sweeps(run_of(**named, id=5), run_of(**named, id=9, conclusion=ended))
                self.assertEqual((github.sweep("01:00:09"), github.started), ([NEXT], []))

    def test_of_two_that_ended_the_older_one_starts_first(self):
        """The newer one, started after it, stops it if both have one group. The other way round it would stop the one
        that stands for both."""
        named = {"path": CODEQL, "referenced_workflows": []}
        older = pipeline_of(None, 5, "cancelled", run_attempt=2, **named)
        for runs in (
            (older, pipeline_of(None, 9, "failure", **named)),
            (pipeline_of(None, 9, "failure", **named), older),
        ):
            github = Sweeps(*runs, jobs=[job_of(run=5), job_of(run=9, id=490)])
            github.sweep("01:00:09")
            self.assertEqual(github.started, ["jobs/410/rerun", "jobs/490/rerun"])


class ARunThatWaitsForAnother(unittest.TestCase):
    """The run 9 goes on, and nobody knows whether it is of the same pull request."""

    WAITS = NO_MACHINE + "waits for the end of run 9, which may be of the same pull request"
    BACK = next_from("01:00:00")

    def test_it_waits_whatever_that_one_still_waits_for(self):
        """A run that has not ended goes on: one in the queue too, or behind another of its group, or for an approval.
        GitHub has a word for each. Started again, the run 5 would stop it in any of them."""
        # source: https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run, `status`
        for status in ("in_progress", "queued", "requested", "waiting", "pending"):
            with self.subTest(status):
                github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None, status=status))
                self.assertEqual((github.sweep("01:00:09"), github.started), ([self.WAITS, self.BACK], []))

    def test_it_is_looked_at_again_until_that_one_ends(self):
        """However many sweeps come between. The end of the run 9 wakes no sweep when it succeeded, so the one that
        starts the run 5 can come late."""
        for ended in ("success", "cancelled"):
            with self.subTest(ended):
                github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None))
                for now in ("01:00:09", "01:10:00", "03:00:00", "09:00:00"):
                    self.assertEqual((github.sweep(now), github.started), ([self.WAITS, self.BACK], []))
                    self.assertEqual(github.ended, {True})
                github.change(9, conclusion=ended, updated_at="2026-12-20T09:20:00Z")
                self.assertEqual(github.sweep("15:00:00"), [NO_MACHINE + "attempt 2 started", next_from("15:00:00")])
                self.assertEqual(github.started, AGAIN)

    def test_it_is_dropped_as_soon_as_that_one_is_known_to_stand_for_it(self):
        """A precaution: GitHub names the pull request from the queue on, and no run was seen to get its number later."""
        github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None))
        github.sweep("01:00:09")
        github.change(9, referenced_workflows=pipeline_of(7, 9)["referenced_workflows"])
        for now in ("01:10:00", "01:20:00"):
            self.assertEqual((github.sweep(now), github.started), ([next_from(now)], []))

    def test_it_starts_as_soon_as_that_one_is_known_to_be_of_another(self):
        """The same precaution, for the number of another pull request."""
        github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None))
        github.sweep("01:00:09")
        github.change(9, referenced_workflows=pipeline_of(8, 9)["referenced_workflows"])
        self.assertEqual(github.sweep("01:10:00"), [NO_MACHINE + "attempt 2 started", next_from("01:10:00")])

    def test_it_waits_for_nothing_when_nobody_waits_for_it(self):
        """Its pull request is closed, or the newer run of it is known beside the one that is not."""
        named = pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None)
        for github in (Sweeps(*named, pulls=[pull(SHA, state="closed")]), Sweeps(*named, pipeline_of(7, 10))):
            self.assertEqual((github.sweep("01:00:09"), github.last), ([NEXT], "2026-12-20T01:00:09Z"))
            self.assertEqual(github.started, [])

    def test_every_run_that_it_waits_for_is_named(self):
        github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None), pipeline_of(None, 10, None))
        [told, _] = github.sweep("01:00:09")
        self.assertIn("waits for the end of run 10, run 9, which may be", told)

    def test_the_sweeps_look_back_to_the_first_end_of_those_that_wait(self):
        other = {"head_branch": "claude/y", "updated_at": "2026-12-20T00:40:00Z"}
        github = Sweeps(
            pipeline_of(7, 5, "failure"),
            pipeline_of(None, 9, None),
            pipeline_of(6, 3, "failure", **other),
            pipeline_of(None, 4, None, **other),
            jobs=[job_of(run=5), job_of(run=3, id=430)],
            pulls=[pull(SHA), pull(SHA, "claude/y", number=6)],
        )
        github.last = "2026-12-20T00:30:00Z"
        self.assertEqual(github.sweep("01:00:09")[-1], next_from("00:40:00"))
        # The one that ended last goes on waiting, and the other one is over.
        github.change(4, conclusion="success")
        self.assertEqual(github.sweep("01:10:00")[-1], self.BACK)
        self.assertEqual(github.started, ["jobs/430/rerun"])

    def test_a_run_that_ended_after_the_sweep_began_is_not_lost_by_it(self):
        """The next sweep reads the time at which GitHub made this one, a few seconds before it asks for the runs."""
        github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None))
        github.sweep("01:00:09")
        github.last = "2026-12-20T00:59:58Z"
        late = pipeline_of(6, 3, "failure", head_branch="claude/z", updated_at="2026-12-20T00:59:59Z")
        github.runs.append(late)
        github.jobs.append(job_of(run=3, id=430))
        github.pulls.append(pull(SHA, "claude/z", number=6))
        github.sweep("01:10:00")
        self.assertEqual(github.started, ["jobs/430/rerun"])

    def test_the_wait_for_an_answer_comes_first(self):
        """The run lost a job for the second time: it waits as long as it lasted, and then for the other one."""
        github = Sweeps(pipeline_of(7, 5, "failure", run_attempt=2), pipeline_of(None, 9, None), jobs=[lost(run=5)])
        lost_again = "run 5: GitHub lost a job again: "
        self.assertEqual(github.sweep("01:00:09"), [lost_again + "runs again after 2026-12-20T02:00:00Z", NEXT])
        waits = lost_again + "waits for the end of run 9, which may be of the same pull request"
        for now in ("02:00:09", "02:10:00"):
            self.assertEqual(github.sweep(now), [waits, self.BACK])
        github.change(9, conclusion="success")
        self.assertEqual(github.sweep("02:20:00"), [lost_again + "attempt 3 started", next_from("02:20:00")])

    def test_the_end_that_github_sets_is_said_without_a_wait(self):
        github = Sweeps(pipeline_of(7, 5, "failure", run_attempt=51), pipeline_of(None, 9, None))
        self.assertEqual(github.sweep("01:00:09"), [NO_MACHINE + RETRY.NO_MORE, NEXT])


class WhatASweepRemembers(unittest.TestCase):
    def test_it_is_read_on_its_job_with_the_whole_commands(self):
        asked = []

        def answers(arguments):
            asked.append(arguments)
            if "/runs?" in arguments[0]:
                number, event = (51, "schedule") if "schedule" in arguments[0] else (50, "workflow_run")
                ours = {"event": event, "conclusion": "success", "head_branch": "main", "head_repository": REPO}
                return json.dumps({"id": number, "created_at": "2026-12-20T01:00:09Z", **ours})
            if arguments[0].startswith("repos/o/r/actions/runs/"):
                return '{"id": 510}'
            told = '{"title": "Next sweep looks back to", "message": "2026-12-19T23:00:00Z"}'
            return '{"title": "Job retry", "message": "2026-12-18T00:00:00Z"}\n' + told

        self.assertEqual(ENDED.last_sweep(answers, REPO), datetime.fromisoformat("2026-12-19T23:00:00+00:00"))
        runs = "repos/o/r/actions/workflows/job-retry.yml/runs?branch=main&event={}&status=success&per_page=1"
        fields = "{id, created_at, event, conclusion, head_branch, head_repository: .head_repository.full_name}"
        self.assertEqual(
            asked,
            [
                [runs.format("schedule"), "--jq", f".workflow_runs[] | {fields}"],
                [runs.format("workflow_run"), "--jq", f".workflow_runs[] | {fields}"],
                ["repos/o/r/actions/runs/51/jobs?filter=latest&per_page=100", "--jq", ".jobs[] | {id}"],
                ["repos/o/r/check-runs/510/annotations", "--jq", ".[] | {title, message, path, start_line}"],
            ],
        )

    def test_a_sweep_that_failed_leaves_nothing(self):
        """The one before it is still the last that succeeded, with what it wrote."""
        broken = pipeline_of(6, 3, "failure", head_branch="claude/z", head_sha="x")
        github = Sweeps(pipeline_of(7, 5, "failure"), pipeline_of(None, 9, None), broken)
        github.jobs.append(job_of(run=3, id=430, note=None))
        github.change(3, updated_at=None)
        github.sweep("01:00:09")
        self.assertEqual((github.last, github.said), ("2026-12-20T00:59:59Z", None))


if __name__ == "__main__":
    unittest.main()

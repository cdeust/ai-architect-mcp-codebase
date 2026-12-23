"""A job GitHub had no machine for is run again, against a GitHub in memory (scripts/ci_job_retry.py, ADR-0061)."""

import importlib.util
import json
import re
import subprocess
import unittest
from datetime import datetime, timezone
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
_SPEC = importlib.util.spec_from_file_location("ci_job_retry", ROOT / "scripts" / "ci_job_retry.py")
RETRY = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(RETRY)

REPO = "o/r"
SHA = "a" * 40
NOTE = "The job was not acquired by Runner of type hosted even after multiple attempts"


def at(time):
    return datetime.fromisoformat(f"2026-12-20T{time}+00:00")


def run_of(**changed):
    run = {
        "id": 41,
        "event": "workflow_run",
        "conclusion": "failure",
        "run_attempt": 1,
        "created_at": "2026-12-20T00:00:00Z",
        "updated_at": "2026-12-20T01:00:00Z",
        "head_sha": SHA,
        "head_repository": REPO,
    }
    return {**run, **changed}


def job_of(**changed):
    return {"id": 410, "conclusion": "cancelled", "runner_id": 0, "steps": 0, "note": NOTE, **changed}


class GitHub:
    """Answers what `gh api` would; `asked` keeps the calls, `started` what was asked to run again."""

    def __init__(self, runs, jobs, pulls=(), last="2026-12-20T00:59:59Z", refused=()):
        self.runs, self.jobs, self.pulls, self.last = runs, jobs, pulls, last
        self.refused, self.asked, self.started = refused, [], []

    def __call__(self, arguments):
        path = arguments[0].removeprefix(f"repos/{REPO}/")
        self.asked.append(path)
        if "POST" in arguments:
            if path in self.refused:
                raise subprocess.CalledProcessError(1, "gh")
            self.started.append(path.removeprefix("actions/"))
            return ""
        return "\n".join(json.dumps(row) for row in self.answer(path))

    def answer(self, path):
        if path.startswith("actions/workflows/job-retry.yml/runs"):
            return [{"created_at": self.last}] if self.last else []
        if path.startswith("actions/runs?"):
            since, until = re.search(r"created=([^.]+)\.\.([^&]+)", path).groups()
            found = [run for run in self.runs if since <= run["created_at"] <= until]
            return [len(found)] if "per_page=1&" in path + "&" else found
        if path.startswith("commits/"):
            return list(self.pulls)
        if path.startswith("check-runs/"):
            job = next(job for job in self.jobs if str(job["id"]) == path.split("/")[1])
            return [{"message": job["note"]}]
        number = int(path.split("/")[2])
        return [job for job in self.jobs if job.get("run", 41) == number]


def swept(github, now="01:00:09"):
    return list(RETRY.sweep(github, REPO, at(now)))


class AJobNoMachineRan(unittest.TestCase):
    def test_it_starts_again_alone_with_its_dependents(self):
        for run in (run_of(), run_of(event="push"), run_of(event="workflow_dispatch")):
            with self.subTest(event=run["event"]):
                github = GitHub([run], [job_of(), job_of(id=411, conclusion="success", runner_id=7, steps=3)])
                self.assertEqual(
                    swept(github), [(True, "run 41: attempt 2 started, GitHub gave a job no machine")]
                )
                self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_two_of_them_start_again_together(self):
        github = GitHub([run_of()], [job_of(), job_of(id=411)])
        swept(github)
        self.assertEqual(github.started, ["runs/41/rerun-failed-jobs"])

    def test_on_a_pull_request_it_starts_again_while_that_head_is_open(self):
        run = run_of(event="pull_request", head_repository="fork/r")
        cases = [
            ([{"state": "open", "head": SHA}], ["jobs/410/rerun"]),
            ([{"state": "closed", "head": SHA}], []),
            ([{"state": "open", "head": "b" * 40}], []),
            ([], []),
        ]
        for pulls, started in cases:
            with self.subTest(pulls=pulls):
                github = GitHub([run], [job_of()], pulls)
                swept(github)
                self.assertEqual(github.started, started)

    def test_a_run_of_a_fork_that_is_no_pull_request_is_left_alone(self):
        github = GitHub([run_of(event="push", head_repository="fork/r")], [job_of()])
        self.assertEqual(swept(github), [])

    def test_a_job_that_ran_or_that_someone_cancelled_does_not_start_again(self):
        others = {
            "cancelled in the queue by a person": job_of(note="The run was canceled by @someone."),
            "cancelled on its machine": job_of(runner_id=7, steps=2),
            "cancelled before its first step": job_of(runner_id=7),
            "failed": job_of(conclusion="failure", runner_id=7, steps=2),
            "succeeded": job_of(conclusion="success", runner_id=7, steps=2),
        }
        for what, job in others.items():
            with self.subTest(what):
                github = GitHub([run_of()], [job])
                self.assertEqual(swept(github), [])
                self.assertEqual(github.started, [])


class ASweep(unittest.TestCase):
    def test_a_run_the_last_sweep_saw_is_not_read_again(self):
        github = GitHub([run_of()], [job_of()], last="2026-12-20T01:17:00Z")
        self.assertEqual(swept(github, "02:17:00"), [])
        self.assertEqual([path for path in github.asked if "/jobs" in path], [])

    def test_the_first_sweep_reads_the_whole_period(self):
        github = GitHub([run_of(created_at="2026-11-25T00:00:00Z")], [job_of()], last=None)
        swept(github)
        self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_the_end_is_the_one_of_github_and_is_said(self):
        for attempt, started in ((50, ["jobs/410/rerun"]), (51, [])):
            with self.subTest(attempt=attempt):
                github = GitHub([run_of(run_attempt=attempt)], [job_of()])
                told = swept(github)
                self.assertEqual(github.started, started)
                self.assertEqual("a person starts a new run" in told[0][1], not started)

    def test_thousands_of_other_failures_cost_no_call_each(self):
        others = [
            run_of(id=number, created_at=f"2026-12-{day:02}T00:00:00Z", updated_at=f"2026-12-{day:02}T00:10:00Z")
            for day in range(1, 20)
            for number in range(day * 1000, day * 1000 + 263)
        ]
        github = GitHub([*others, run_of()], [job_of()])
        swept(github)
        self.assertEqual(github.started, ["jobs/410/rerun"])
        self.assertLess(len(github.asked), 40)

    def test_a_run_github_refuses_holds_back_no_other_and_the_sweep_fails(self):
        runs = [run_of(id=number) for number in range(1, 1001)]
        jobs = [job_of(id=number * 10, run=number) for number in range(1, 1001)]
        github = GitHub(runs, jobs, refused={"actions/jobs/10/rerun"})
        told = swept(github)
        self.assertEqual(len(github.started), 999)
        self.assertEqual(
            [line for done, line in told if not done], ["::error title=Job retry::run 1: CalledProcessError"]
        )


class TheWorkflow(unittest.TestCase):
    def setUp(self):
        self.workflow = yaml.safe_load((WORKFLOWS / "job-retry.yml").read_text(encoding="utf-8"))
        # YAML 1.1 reads the key `on` as true.
        self.events = self.workflow[True]

    def test_it_listens_to_every_workflow_that_asks_for_a_macos_or_windows_machine(self):
        texts = {path.name: path.read_text(encoding="utf-8") for path in WORKFLOWS.glob("*.yml")}
        code = {name: re.sub(r"(?m)(^|\s)#.*$", "", text) for name, text in texts.items()}
        asks = {name for name, text in code.items() if re.search(r"\b(macos|windows)-", text)}
        # The events of a called workflow are those of its caller.
        asks |= {name for name, text in code.items() for called in asks if f"uses: ./.github/workflows/{called}" in text}
        names = {
            yaml.safe_load(texts[name])["name"] for name in asks if "workflow_call" not in yaml.safe_load(texts[name])[True]
        }
        self.assertEqual(set(self.events["workflow_run"]["workflows"]), names)
        self.assertEqual(self.events["workflow_run"]["types"], ["completed"])

    def test_it_runs_the_default_branch_alone_with_the_permissions_it_needs(self):
        self.assertEqual(set(self.events), {"workflow_run", "schedule"})
        self.assertEqual(self.workflow["permissions"], {})
        job = self.workflow["jobs"]["retry"]
        self.assertEqual(
            job["permissions"],
            {"contents": "read", "actions": "write", "checks": "read", "pull-requests": "read"},
        )
        self.assertEqual(job["steps"][0]["with"]["ref"], "${{ github.sha }}")
        self.assertNotIn("secrets.", (WORKFLOWS / "job-retry.yml").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()

"""The binary a release takes from main's pipeline: only one that main built, tested and left unchanged."""

import hashlib
import io
import json
import re
import sys
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_gh_rest  # noqa: E402
import ci_tested_binary  # noqa: E402

REPOSITORY = "owner/repository"
COMMIT = "a" * 40
RUNNER = "ubuntu-latest"
NAME = "ai-architect-mcp-codebase"


def archive(content=b"program", name=NAME, extra=()):
    packed = io.BytesIO()
    with zipfile.ZipFile(packed, "w") as file:
        for entry in (name, *extra):
            file.writestr(entry, content)
    return packed.getvalue()


class GitHub:
    """GitHub as the script sees it: artifacts, runs, jobs and archives by path."""

    def __init__(self):
        self.artifacts, self.runs, self.jobs, self.archives, self.calls = [], {}, {}, {}, []

    def add(self, number, run=None, jobs=None, content=None, **artifact):
        content = archive() if content is None else content
        self.runs[number] = {
            "id": number,
            "html_url": f"https://github.com/{REPOSITORY}/actions/runs/{number}",
            "path": ".github/workflows/pipeline-after-merge.yml",
            "event": "workflow_run",
            "head_branch": "main",
            "head_repository": {"full_name": REPOSITORY},
            **(run or {}),
        }
        self.jobs[number] = [("pipeline / environment (ubuntu-latest)", "success")] if jobs is None else jobs
        self.archives[number] = content
        digest = "sha256:" + hashlib.sha256(content).hexdigest()
        row = {"id": number, "expired": False, "digest": digest, "workflow_run": {"id": number}}
        self.artifacts.append({**row, **artifact})

    def __call__(self, arguments):
        path = arguments[0]
        self.calls.append(path)
        page = int(match.group(1)) if (match := re.search(r"[?&]page=(\d+)", path)) else 1
        first = (page - 1) * ci_gh_rest.PER_PAGE
        if f"/artifacts?name=tested-binary-{RUNNER}-{COMMIT}&" in path:
            return json.dumps({"artifacts": self.artifacts[first : first + ci_gh_rest.PER_PAGE]}).encode()
        if match := re.search(r"/runs/(\d+)/jobs\?", path):
            rows = [{"name": name, "conclusion": end} for name, end in self.jobs[int(match.group(1))]]
            return json.dumps({"jobs": rows[first : first + ci_gh_rest.PER_PAGE]}).encode()
        if match := re.search(r"/runs/(\d+)$", path):
            return json.dumps(self.runs[int(match.group(1))]).encode()
        if match := re.search(r"/artifacts/(\d+)/zip$", path):
            return self.archives[int(match.group(1))]
        raise AssertionError(path)


def take(github):
    return ci_tested_binary.tested(github, REPOSITORY, COMMIT, RUNNER, NAME)


class TestedBinaryTests(unittest.TestCase):
    def refused(self, reason, **change):
        github = GitHub()
        github.add(7, **change)
        content, why = take(github)
        self.assertIsNone(content)
        self.assertIn(reason, why)
        self.assertFalse([call for call in github.calls if call.endswith("/zip")], "it was downloaded all the same")

    def test_the_binary_that_main_tested_is_taken_with_the_run_that_built_it(self):
        for run in ({}, {"path": ".github/workflows/pipeline.yml", "event": "push"}):
            with self.subTest(run=run):
                github = GitHub()
                github.add(7, run=run, jobs=[("environment (ubuntu-latest)", "success")])
                self.assertEqual(take(github), (b"program", f"https://github.com/{REPOSITORY}/actions/runs/7"))

    def test_a_commit_without_a_tested_binary_is_built(self):
        content, why = take(GitHub())
        self.assertIsNone(content)
        self.assertEqual(why, f"no artifact tested-binary-{RUNNER}-{COMMIT}")

    def test_what_a_pull_request_uploads_is_never_taken(self):
        pipeline = {"path": ".github/workflows/pipeline.yml", "event": "pull_request"}
        self.refused("keeps no tested binary", run=pipeline)

    def test_another_workflow_another_branch_or_another_repository_is_refused(self):
        self.refused("keeps no tested binary", run={"path": ".github/workflows/other.yml"})
        self.refused("not on this main", run={"head_branch": "topic"})
        self.refused("not on this main", run={"head_repository": {"full_name": "fork/repository"}})
        self.refused("not on this main", run={"head_repository": None})

    def test_a_runner_whose_tests_did_not_succeed_is_refused(self):
        for jobs in ([], [("environment (ubuntu-latest)", "failure")], [("environment (macos-latest)", "success")]):
            with self.subTest(jobs=jobs):
                self.refused("did not succeed", jobs=jobs)

    def test_an_expired_artifact_is_refused(self):
        self.refused("past its retention", expired=True)

    def test_a_later_artifact_serves_when_the_first_does_not(self):
        github = GitHub()
        github.add(7, expired=True)
        github.add(8, content=archive(b"second"))
        self.assertEqual(take(github)[0], b"second")

    def test_every_page_of_the_jobs_and_of_the_artifacts_is_read(self):
        github = GitHub()
        for number in range(1, ci_gh_rest.PER_PAGE + 1):
            github.add(number, expired=True)
        others = [(f"unit-suite ({number})", "success") for number in range(ci_gh_rest.PER_PAGE)]
        github.add(1000, jobs=[*others, ("environment (ubuntu-latest)", "success")])
        self.assertEqual(take(github)[0], b"program")

    def test_an_archive_that_is_not_the_recorded_one_stops_the_release(self):
        github = GitHub()
        github.add(7, digest="sha256:" + "0" * 64)
        with self.assertRaisesRegex(SystemExit, "GitHub recorded"):
            take(github)

    def test_an_archive_with_anything_else_stops_the_release(self):
        for content in (archive(name="other"), archive(extra=["more"])):
            github = GitHub()
            github.add(7, content=content)
            with self.assertRaisesRegex(SystemExit, "alone"):
                take(github)


class WorkflowTests(unittest.TestCase):
    """The two sides name the same file: what the pipeline keeps is what a release asks for."""

    def read(self, name):
        return (ROOT / ".github/workflows" / name).read_text()

    def test_both_pipelines_keep_the_binary_they_tested_and_not_for_a_pull_request(self):
        for name in ("pipeline.yml", "pipeline-post-merge.yml"):
            job = self.read(name).split("\n  environment:\n")[1].split("\n  install:\n")[0]
            step = job.split("- name: Keep the tested binary for a release of this commit\n")[1]
            self.assertIn("if: github.event_name != 'pull_request'\n", step)
            self.assertIn("name: tested-binary-${{ matrix.os }}-${{ needs.contract.outputs.tested_sha }}\n", step)
            self.assertGreater(job.index("Keep the tested binary"), job.index("Run the environment command"))

    def test_a_release_leg_builds_only_what_it_did_not_find(self):
        build = self.read("release.yml").split("\n  build:\n")[1].split("\n  sbom:\n")[0]
        self.assertIn("python3 -I scripts/ci_start.py scripts/ci_tested_binary.py ${{ matrix.runner }}", build)
        self.assertIn("actions: read", build)
        for step in build.split("      - name: ")[1:]:
            compiles = "cargo build" in step or "apt-get install" in step or "rust-toolchain@" in step
            asks = "steps.tested.outputs.found == 'false'" in step.split("run:")[0]
            self.assertEqual(asks, compiles or "SHIM" in step, step)


if __name__ == "__main__":
    unittest.main()

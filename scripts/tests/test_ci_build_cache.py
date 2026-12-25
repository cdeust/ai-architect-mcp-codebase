"""The caches that the Pipeline reads and build-cache.yml writes: the workflow and scripts/ci_cache.sh (ADR-0061).

GitHub finds an entry by its key and by the list of its paths, and says nothing when one of them differs: the job
compiles everything again. So the two workflows are compared here, job by job. The script is held to the calls it makes,
with every tool replaced by a recorder.
"""

import json
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

import yaml

from silence_played import ASKS
from test_ci_stages import run_main

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
# The files with the jobs of the Pipeline: for a pull request and a push, and for the run after a merge.
READERS = ("pipeline.yml", "pipeline-post-merge.yml")


def document(name):
    return yaml.safe_load((WORKFLOWS / name).read_text(encoding="utf-8"))


def cached(steps):
    """The steps of a list that use the cache, by what they do: `restore`, `save`, or both in one."""
    for step in steps:
        action = re.match(r"actions/cache(?:/(\w+))?@", step.get("uses", ""))
        if action:
            yield action[1] or "both", step


def entry(step, runner, job):
    """What GitHub finds an entry by, once the names of the job are written in it. The action is a part of it: its
    version decides how the archive is packed."""
    key = step["with"]["key"]
    for name in ("github.job", "matrix.job"):
        key = key.replace(f"${{{{ {name} }}}}", job)
    return step["uses"].partition("@")[2], runner, key, step["with"]["path"]


def read_entries(files):
    """The entry of each job that restores one, by the name of the job."""
    found = {}
    for name in files:
        for identity, job in document(name)["jobs"].items():
            for does, step in cached(job.get("steps", [])):
                if does != "restore":
                    raise AssertionError(f"{name}: {identity}: only build-cache.yml writes a cache")
                found.setdefault(identity, set()).add(entry(step, job["runs-on"], identity))
    return found


class TheWorkflow(unittest.TestCase):
    def setUp(self):
        self.workflow = document("build-cache.yml")
        self.job = self.workflow["jobs"]["write"]
        self.steps = self.job["steps"]

    def test_it_writes_the_very_entry_that_each_job_of_the_pipeline_reads(self):
        look, _ = (step for _, step in cached(self.steps))
        written = {name: {entry(look, self.job["runs-on"], name)} for name in self.job["strategy"]["matrix"]["job"]}
        self.assertEqual(written, read_entries(READERS))

    def test_what_it_saves_is_what_it_looked_for(self):
        (does, look), (then, save) = cached(self.steps)
        self.assertEqual((does, then), ("restore", "save"))
        self.assertEqual(save["with"]["key"], "${{ steps.cargo_cache.outputs.cache-primary-key }}")
        self.assertEqual(look["id"], "cargo_cache")
        self.assertEqual(save["with"]["path"], look["with"]["path"])
        self.assertEqual(save["uses"].partition("@")[2], look["uses"].partition("@")[2])

    def test_it_ends_after_a_lookup_when_the_entry_is_there(self):
        checkout, look, *others = self.steps
        self.assertTrue(checkout["uses"].startswith("actions/checkout@"))
        # Downloaded, an entry of this size costs minutes; and one restored from another key is saved with what it held.
        self.assertIs(look["with"]["lookup-only"], True)
        self.assertNotIn("restore-keys", look["with"])
        self.assertEqual(len(others), 2)
        self.assertEqual({step["if"] for step in others}, {"steps.cargo_cache.outputs.cache-hit != 'true'"})

    def test_only_the_schedule_of_main_starts_it(self):
        # GitHub serves a schedule from the default branch only, and lets it write the caches of that branch. Nothing
        # else is asked for: a person who started it from another branch would write entries that nobody reads.
        self.assertEqual(set(self.workflow[True]), {"schedule"})
        self.assertEqual(self.workflow["permissions"], {})
        self.assertEqual(self.job["permissions"], {"contents": "read"})
        self.assertNotIn("ref", self.steps[0]["with"])
        self.assertNotIn("secrets.", (WORKFLOWS / "build-cache.yml").read_text(encoding="utf-8"))

    def test_two_runs_do_not_write_one_entry_at_once_and_one_failure_holds_back_no_other(self):
        self.assertEqual(self.job["concurrency"], {"group": "build-cache-${{ matrix.job }}"})
        self.assertIs(self.job["strategy"]["fail-fast"], False)

    def test_it_looks_several_times_a_day_off_the_hour(self):
        # An entry that GitHub evicted, after 7 days without a reader, is missing for hours and not for days.
        (moment,) = self.workflow[True]["schedule"]
        minute, hour, *every_day = moment["cron"].split()
        self.assertEqual(every_day, ["*", "*", "*"])
        self.assertLess(int(re.fullmatch(r"\*/(\d+)", hour)[1]), 24)
        self.assertNotIn(int(minute), (0, 30))


class TheScript(unittest.TestCase):
    """In a repository of its own: the script removes files under target/."""

    CALLS = {
        "unit-build": ["bash scripts/ci_unit.sh build", "cargo clean --workspace [Z=]"],
        "regression": [
            f"{ASKS} cargo fetch --locked --manifest-path ./Cargo.toml",
            f"{ASKS} cargo fetch --locked --manifest-path fuzz/Cargo.toml",
        ],
        "e2e": ["bash scripts/ci_e2e.sh compile", "cargo clean --workspace --release [Z=]"],
    }

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        for lock in ("Cargo.lock", "fuzz/Cargo.lock"):
            (self.root / lock).parent.mkdir(exist_ok=True)
            (self.root / lock).write_text("")
        subprocess.run(["git", "init", "--quiet"], cwd=self.root, check=True)
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)

    def cache(self, *arguments, **variables):
        return run_main("ci_cache.sh", *arguments, cwd=self.root, **variables)

    def test_each_job_of_the_matrix_is_filled_by_its_own_commands(self):
        matrix = document("build-cache.yml")["jobs"]["write"]["strategy"]["matrix"]
        self.assertEqual(set(self.CALLS), set(matrix["job"]))
        stages = json.loads((ROOT / "ci.json").read_text(encoding="utf-8"))
        # The stages call these scripts: what is cached is what they compile.
        self.assertEqual((stages["unit"], stages["e2e"]), ("bash scripts/ci_unit.sh", "bash scripts/ci_e2e.sh"))
        for job, expected in self.CALLS.items():
            with self.subTest(job):
                result, calls = self.cache(job)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(calls, expected)

    def test_the_package_of_tests_and_the_profiles_are_not_cached(self):
        target = self.root / "target"
        for name in ("ci-unit/tests.tar.zst", "one.profraw", "debug/deps/libserde.rlib", "ci-tools/bin/cargo-llvm-cov"):
            (target / name).parent.mkdir(parents=True, exist_ok=True)
            (target / name).write_text("")
        self.assertEqual(self.cache("unit-build")[0].returncode, 0)
        left = {str(path.relative_to(target)) for path in target.rglob("*") if path.is_file()}
        self.assertEqual(left, {"debug/deps/libserde.rlib", "ci-tools/bin/cargo-llvm-cov"})

    def test_a_command_that_fails_leaves_no_entry_to_save(self):
        for job, expected in self.CALLS.items():
            for index, call in enumerate(expected):
                with self.subTest(call):
                    result, calls = self.cache(job, FAIL_ON=call)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(calls, expected[: index + 1])

    def test_a_job_without_a_cache_is_refused(self):
        for arguments in ((), ("merge",)):
            with self.subTest(arguments):
                result, calls = self.cache(*arguments)
                self.assertEqual((result.returncode, calls), (2, []))


if __name__ == "__main__":
    unittest.main()

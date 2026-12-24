"""The run after a merge tests the merge, which it takes from the history of main (scripts/ci_merged_commit.sh)."""

import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci_merged_commit.sh"
WORKFLOWS = ROOT / ".github/workflows"


def git(folder, *arguments):
    said = ("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false")
    done = subprocess.run(["git", "-C", folder, *said, *arguments], check=True, capture_output=True, text=True)
    return done.stdout.strip()


class MergedCommitTests(unittest.TestCase):
    """GitHub gives the run the commit that main had before the merge. Its checkout holds that one alone."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.origin, self.checkout = Path(folder.name) / "origin", Path(folder.name) / "checkout"
        git(folder.name, "init", "--quiet", "--initial-branch=main", str(self.origin))
        self.first, self.before = self.commit("first"), self.commit("before", SCRIPT.read_text(encoding="utf-8"))
        # As actions/checkout leaves it: the commit of the run, without its history.
        origin = self.origin.as_uri()
        git(folder.name, "clone", "--quiet", "--depth=1", "--branch=main", origin, str(self.checkout))
        git(self.origin, "checkout", "--quiet", "-b", "other")
        self.other = self.commit("other")
        git(self.origin, "checkout", "--quiet", "main")
        self.merged = self.commit("merged")

    def commit(self, text, script="echo another\n" * 200):
        """The commits to take have another script, as when the merge changes it."""
        (self.origin / "file").write_text(text)
        (self.origin / "scripts").mkdir(exist_ok=True)
        (self.origin / "scripts" / SCRIPT.name).write_text(script)
        git(self.origin, "add", ".")
        git(self.origin, "commit", "--quiet", "--message", text)
        return git(self.origin, "rev-parse", "HEAD")

    def take(self, merge):
        script = self.checkout / "scripts" / SCRIPT.name
        environment = {"PATH": "/usr/bin:/bin", "MERGE": merge}
        done = subprocess.run(["bash", script], cwd=self.checkout, env=environment, capture_output=True, text=True)
        return done, git(self.checkout, "rev-parse", "HEAD")

    def test_the_merge_is_taken_from_main(self):
        done, head = self.take(self.merged)
        self.assertEqual((done.returncode, done.stdout, head), (0, "", self.merged), done.stderr)
        self.assertEqual((self.checkout / "file").read_text(), "merged")

    def test_an_older_commit_of_main_is_taken_too(self):
        done, head = self.take(self.first)
        self.assertEqual((done.returncode, head), (0, self.first), done.stderr)

    def test_a_commit_of_another_branch_is_not(self):
        done, head = self.take(self.other)
        self.assertEqual((done.returncode != 0, head), (True, self.before))

    def test_what_names_no_commit_is_refused(self):
        for named in ("", "main", "origin/other", self.merged[:12], f"{self.merged} --force"):
            with self.subTest(named):
                done, head = self.take(named)
                self.assertEqual((done.returncode, head), (1, self.before))


class NoJobIsToldWhatToTestTests(unittest.TestCase):
    """What a checkout takes is the commit of the run, or main. A job that got a commit from another job, or from its
    caller, would run whatever that one names (ADR-0062, point 21)."""

    ALLOWED = ("${{ github.sha }}", "refs/heads/main")
    # The release is made of a tag, which `Resolve the tag` reads and checks.
    TAGGED = {"release.yml": 1}

    def test_each_checkout_takes_the_commit_of_the_run_or_main(self):
        for workflow in sorted(WORKFLOWS.glob("*.yml")):
            named = re.findall(r"^ +ref: (.+)$", workflow.read_text(encoding="utf-8"), re.MULTILINE)
            others = [ref for ref in named if ref not in self.ALLOWED]
            with self.subTest(workflow.name):
                self.assertEqual(len(others), self.TAGGED.get(workflow.name, 0), others)


if __name__ == "__main__":
    unittest.main()

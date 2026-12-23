"""The step that writes the input of a review: what it tells its job, and how it fails (ADR-0065)."""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import json
import os
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402


@unittest.skipUnless(shutil.which("jq"), "jq is not installed")
class StepTests(unittest.TestCase):
    def setUp(self):
        self.ns = fixture.load()
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.tmp = Path(scratch.name)
        self.origin = fixture.Origin(self.tmp)
        self.base = self.origin.commit({"a.rs": "one\n"})
        self.head = self.origin.commit({"a.rs": "two\n", "b.rs": "new\n"})
        self.last = {"head": self.base, "complete": True, "lost": [], "files": []}
        self.reviews = fixture.reviews((self.base, fixture.REVIEW_RUN))

    def step(self, gh, **more):
        """Runs `main` as the job does, in a directory of its own; its exit code, its outputs and what it printed."""
        work = Path(tempfile.mkdtemp(dir=self.tmp))
        env = {
            "GH_REPO": fixture.REPO,
            "PR": str(fixture.PR),
            "HEAD_SHA": self.head,
            "GH_TOKEN": "a-token",
            "GITHUB_SERVER_URL": self.origin.server,
            "RUNNER_TEMP": str(work),
            "GITHUB_OUTPUT": str(work / "output"),
            "GITHUB_STEP_SUMMARY": str(work / "summary"),
            **more,
        }
        printed, before = StringIO(), Path.cwd()
        os.chdir(work)
        try:
            with mock.patch.dict(os.environ, env), mock.patch.object(self.ns, "gh_api", gh), redirect_stdout(printed):
                code = self.ns.main()
        finally:
            os.chdir(before)
        output = (work / "output").read_text() if (work / "output").exists() else ""
        return code, dict(line.split("=", 1) for line in output.splitlines()), printed.getvalue(), work

    def test_a_whole_input_says_so_and_hands_the_earlier_blockers_over(self):
        gh = fixture.FakeGh(self.origin, self.base, self.head)
        blocker = {"file": "a.rs", "line": 1, "title": "t", "description": "d"}
        gh.kept[fixture.REVIEW_RUN] = {**self.last, "blockers": [blocker]}
        code, said, printed, work = self.step(gh, REVIEWS=self.reviews)
        self.assertEqual((code, printed), (0, ""))
        self.assertEqual(said, {
            "base": self.base, "complete": "true", "cut": "", "refused": "false", "parts": "[1]", "lost": "[]",
        })
        kept = json.loads((work / "review-earlier/earlier.json").read_text())
        self.assertEqual(kept, [{"id": 1, **blocker, "part": 1}])
        shown = json.loads((work / "review-earlier/files.json").read_text())
        self.assertEqual([(one["path"], one["status"], one["shown"]) for one in shown], [("a.rs", "M", True), ("b.rs", "A", True)])

    def test_a_cut_is_said_and_fails_nothing(self):
        gh = fixture.FakeGh(self.origin, self.base, self.head)
        gh.only = {"a.rs"}
        code, said, printed, work = self.step(gh)
        self.assertEqual((code, said["complete"]), (0, "false"))
        self.assertIn("review input incomplete: the diff and the list of github differ in 1 file", printed)
        self.assertIn("review input incomplete", (work / "summary").read_text())
        self.assertEqual(json.loads((work / "review-earlier/earlier.json").read_text()), [])

    def test_a_refused_pull_request_still_answers_for_the_earlier_blockers(self):
        self.head = self.origin.commit({"a.rs": "\x1b[2J\n"})
        gh = fixture.FakeGh(self.origin, self.base, self.head)
        gh.kept[fixture.REVIEW_RUN] = {**self.last, "blockers": [{"file": "a.rs", "line": 1, "title": "t", "description": "d"}]}
        code, said, _, work = self.step(gh, REVIEWS=self.reviews)
        self.assertEqual((code, said["refused"], said["parts"]), (0, "true", "[]"))
        self.assertEqual(len(json.loads((work / "review-earlier/earlier.json").read_text())), 1)
        self.assertEqual(json.loads((work / "review-earlier/files.json").read_text()), [], "nothing was shown")

    def test_a_failure_names_its_program_and_shows_nothing_else(self):
        def gone(args):
            raise self.ns.Failed("gh", 1)

        code, said, printed, _ = self.step(gone)
        self.assertEqual((code, said), (1, {}))
        self.assertEqual(printed, "::error title=Claude review input::CI_REVIEW_GH_FAILED: gh exited 1\n")
        gh = fixture.FakeGh(self.origin, self.base, self.head)
        code, said, printed, _ = self.step(gh, GITHUB_SERVER_URL=f"file://{self.tmp}/nowhere")
        self.assertEqual((code, said), (1, {}))
        self.assertRegex(printed, r"^::error title=Claude review input::CI_REVIEW_GIT_FAILED: git exited \d+\n$")

    def test_the_output_file_must_sit_inside_the_runner_temp(self):
        with self.assertRaisesRegex(SystemExit, "outside RUNNER_TEMP"):
            self.step(fixture.FakeGh(self.origin, self.base, self.head), GITHUB_OUTPUT=str(self.tmp / "elsewhere"))


class EarlierTests(unittest.TestCase):
    """What is kept of a review is believed only in the shape its publisher writes."""

    HEAD = "a" * 40

    def setUp(self):
        self.ns = fixture.load("ci_review_earlier")

    def read(self, listed, archive=b""):
        def gh(args):
            return archive if args[0].endswith("/zip") else "".join(json.dumps(row) + "\n" for row in listed).encode()

        return self.ns.read(gh, "o/r", "41", self.HEAD)

    def test_an_artifact_that_is_absent_expired_or_no_archive_is_no_result(self):
        row = {"id": 5, "name": "claude-review-result", "expired": False}
        self.assertIsNone(self.read([]))
        self.assertIsNone(self.read([{**row, "expired": True}]))
        self.assertIsNone(self.read([{**row, "name": "claude-review-result-2"}]))
        self.assertIsNone(self.read([row], b"not a zip"))

    def test_the_shape_is_the_one_the_publisher_writes(self):
        blocker = {"file": "a", "line": 1, "title": "t", "description": "d"}
        names = ("path", "was", "status", "mode", "blob", "old_mode", "old_blob")
        file = {**dict.fromkeys(names, "a"), "shown": True}
        whole = {"head": self.HEAD, "complete": True, "blockers": [blocker], "lost": [41], "files": [file]}
        self.assertTrue(self.ns.valid(whole, self.HEAD))
        for wrong in (
            [], {**whole, "files": None}, {key: whole[key] for key in whole if key != "files"},
            *({**whole, "files": [file, {**file, name: None}]} for name in file), {**whole, "files": [{**file, "shown": 1}]},
            {**whole, "head": "b" * 40}, {**whole, "complete": "true"}, {**whole, "blockers": None},
            {**whole, "blockers": ["x"]}, {**whole, "blockers": [{**blocker, "line": "1"}]},
            {**whole, "blockers": [{**blocker, "line": True}]}, {**whole, "blockers": [{"file": "a"}]},
            {**whole, "lost": None}, {**whole, "lost": [True]}, {key: whole[key] for key in whole if key != "lost"},
        ):
            with self.subTest(wrong=str(wrong)[:60]):
                self.assertFalse(self.ns.valid(wrong, self.HEAD))


if __name__ == "__main__":
    unittest.main()

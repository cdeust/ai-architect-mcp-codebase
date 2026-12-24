"""The step that writes the input of a review: what it tells its job, and how it fails (ADR-0065)."""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402
from ci_github import SILENCE  # noqa: E402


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
        self.last = {"head": self.base, "complete": True, "taken": [], "told": [], "files": []}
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
            "base": self.base, "complete": "true", "cut": "", "refused": "false", "parts": "[1]",
        })
        kept = json.loads((work / "review-earlier/earlier.json").read_text())
        self.assertEqual(kept, [{"id": 1, **blocker, "part": 1}])
        reviews = json.loads((work / "review-earlier/reviews.json").read_text())
        self.assertEqual(reviews, {"taken": fixture.named(fixture.REVIEW_RUN), "told": [], "lost": []})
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
            raise self.ns.Failed("gh", 1, answered=True)

        code, said, printed, _ = self.step(gone)
        self.assertEqual((code, said), (1, {}))
        self.assertEqual(printed, "::error title=Claude review input::CI_REVIEW_GH_FAILED: gh exited 1\n")
        gh = fixture.FakeGh(self.origin, self.base, self.head)
        # The first is not there, whatever the wait. Nothing listens on the port of the second.
        for server, silence in ((f"file://{self.tmp}/nowhere", ""), ("http://127.0.0.1:9", SILENCE + "\n")):
            with self.subTest(server):
                code, said, printed, _ = self.step(gh, GITHUB_SERVER_URL=server)
                self.assertEqual((code, said), (1, {}))
                failed = "::error title=Claude review input::CI_REVIEW_GIT_FAILED: git exited 128\n"
                self.assertEqual(printed, failed + silence)

    def test_a_machine_without_git_is_no_silence(self):
        """No wait brings the program, so the job does not start again by itself."""
        gh = fixture.FakeGh(self.origin, self.base, self.head)
        with mock.patch.object(self.ns.Git, "__init__", self.nowhere):
            code, said, printed, _ = self.step(gh)
        self.assertEqual((code, said), (1, {}))
        self.assertEqual(printed, "::error title=Claude review input::CI_REVIEW_GIT_FAILED: git exited -1\n")

    def test_a_machine_without_gh_is_no_silence_and_one_that_waits_for_it_is(self):
        """What a program writes may hold a byte that is no text."""
        late = subprocess.TimeoutExpired("gh", 60)
        refused = mock.Mock(returncode=1, stderr=b"\xff gh: Not Found (HTTP 404)")
        failed = mock.Mock(returncode=4, stderr=b"\xff gh: HTTP 502")
        for ends, said in (
            ({"side_effect": FileNotFoundError("gh")}, ("gh", -1, True)),
            ({"side_effect": late}, ("gh", -1, False)),
            ({"return_value": refused}, ("gh", 1, True)),
            ({"return_value": failed}, ("gh", 4, False)),
        ):
            with self.subTest(said), mock.patch("subprocess.run", **ends) as ran:
                with self.assertRaises(self.ns.Failed) as caught:
                    self.ns.gh_api(["repos/o/r"])
                self.assertEqual((caught.exception.program, caught.exception.code, caught.exception.answered), said)
                ran.assert_called_once_with(["gh", "api", "repos/o/r"], capture_output=True, timeout=120)

    def test_a_byte_that_is_no_text_hides_nothing_of_what_git_says(self):
        """The name of a branch may hold one."""
        git = SimpleNamespace(directory=self.tmp, env={})
        for said, answered in (("The requested URL returned error: 503", False), ("couldn't find remote ref", True)):
            ends = mock.Mock(returncode=128, stderr=b"\xff fatal: unable to access 'https://x/': " + said.encode())
            with self.subTest(said), mock.patch("subprocess.run", return_value=ends):
                with self.assertRaises(self.ns.Failed) as caught:
                    self.ns.Git.run(git, "fetch")
                self.assertEqual((caught.exception.code, caught.exception.answered), (128, answered))

    @staticmethod
    def nowhere(git, directory):
        git.directory, git.env = directory, {"PATH": str(directory)}

    def test_the_output_file_must_sit_inside_the_runner_temp(self):
        with self.assertRaisesRegex(SystemExit, "outside RUNNER_TEMP"):
            self.step(fixture.FakeGh(self.origin, self.base, self.head), GITHUB_OUTPUT=str(self.tmp / "elsewhere"))


class EarlierTests(unittest.TestCase):
    """What is kept of a review is believed only in the shape its publisher writes."""

    HEAD = "a" * 40
    NAMED = {"taken": fixture.named(41), "told": fixture.named((40, 2))}

    def setUp(self):
        self.ns = fixture.load("ci_review_earlier")

    @unittest.skipUnless(shutil.which("jq"), "jq is not installed")
    def test_the_result_of_each_attempt_is_found_by_its_name(self):
        asked = []

        def gh(args):
            asked.append(args)
            return fixture.jq(args[args.index("--jq") + 1], {"artifacts": listed})

        row = {"id": 5, "name": "claude-review-result-1", "expired": False}
        listed = [
            row, {**row, "id": 6, "name": "claude-review-result-12"}, {**row, "id": 7, "name": "claude-review-result-3", "expired": True},
            {**row, "id": 8, "name": "claude-review-result"}, {**row, "id": 9, "name": "claude-review-result-"},
            {**row, "id": 10, "name": "claude-review-result-x"}, {**row, "id": 11, "name": "claude-review-input-41-4"},
            # Any run can name one so.
            *({**row, "id": 12, "name": f"claude-review-result-{end}"} for end in "\u2028\u2029\u0085"),
        ]
        self.assertEqual(self.ns.kept(gh, "o/r", 41), {1: 5, 12: 6})
        self.assertIn("--paginate", asked[0], "a review of many parts keeps many artifacts")
        listed = []
        self.assertEqual(self.ns.kept(gh, "o/r", 41), {})

    def test_an_artifact_that_is_no_archive_of_a_result_is_none(self):
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as made:
            made.writestr("other.json", "{}")
        for content in (b"", b"not a zip", archive.getvalue()):
            self.assertIsNone(self.ns.read(lambda args: content, "o/r", 5, self.HEAD))

    def test_the_shape_is_the_one_the_publisher_writes(self):
        blocker = {"file": "a", "line": 1, "title": "t", "description": "d"}
        names = ("path", "was", "status", "mode", "blob", "old_mode", "old_blob")
        file = {**dict.fromkeys(names, "a"), "shown": True}
        whole = {"attempts": [1, 2], "head": self.HEAD, "complete": True, "blockers": [blocker], "files": [file], **self.NAMED}
        self.assertTrue(self.ns.valid(whole, self.HEAD))
        for wrong in (
            [], {**whole, "files": None}, {key: whole[key] for key in whole if key != "files"},
            *({**whole, "files": [file, {**file, name: None}]} for name in file), {**whole, "files": [{**file, "shown": 1}]},
            *({**whole, "attempts": attempts} for attempts in (None, 1, ["1"], [True], [1, None])),
            {key: whole[key] for key in whole if key != "attempts"}, {**whole, "head": "b" * 40}, {**whole, "complete": "true"}, {**whole, "blockers": None},
            {**whole, "blockers": ["x"]}, {**whole, "blockers": [{**blocker, "line": "1"}]},
            {**whole, "blockers": [{**blocker, "line": True}]}, {**whole, "blockers": [{"file": "a"}]},
            *({**whole, name: rows} for name in self.NAMED for rows in (None, [41], [{"run": 41}], [{"run": 41, "attempt": "1"}])),
            *({key: whole[key] for key in whole if key != name} for name in self.NAMED),
        ):
            with self.subTest(wrong=str(wrong)[:60]):
                self.assertFalse(self.ns.valid(wrong, self.HEAD))


if __name__ == "__main__":
    unittest.main()

"""A program that GitHub leaves without an answer says so in one fixed line (scripts/ci_github.py, ADR-0061).

scripts/ci_job_retry.py reads that line and runs the job again. A refusal, which a wait does not change, says nothing.
"""

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_github as github  # noqa: E402
import ci_job_retry  # noqa: E402
import ci_review_input as review_input  # noqa: E402
import ci_review_runs as runs  # noqa: E402
import ci_review_security as security  # noqa: E402

# What `gh` writes when GitHub refuses, and when no answer about the thing comes back.
REFUSED = ("gh: Not Found (HTTP 404)", "gh: Reference exists (HTTP 422)", "gh: Conflict (HTTP 409)")
SILENT = (
    "gh: HTTP 502",
    "gh: Server Error (HTTP 500)",
    "gh: API rate limit exceeded (HTTP 403)",
    "HTTP 429: too many requests, asked for HTTP 404 (https://api.github.com/graphql)\nHTTP 504",
    "error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com",
    "",
)


class WhatGhSays(unittest.TestCase):
    def test_a_status_of_a_thing_that_is_not_there_is_an_answer(self):
        self.assertEqual([github.silent(message) for message in REFUSED], [False] * len(REFUSED))
        self.assertEqual([github.silent(message) for message in SILENT], [True] * len(SILENT))

    def test_the_line_is_the_one_that_starts_the_job_again(self):
        title, word = ci_job_retry.UNREACHED[-1]
        self.assertEqual(github.SILENCE, f"::notice title={title}::{word}")

    def test_a_call_that_was_refused_is_told_from_one_without_an_answer(self):
        refused = [(one, subprocess.CalledProcessError) for one in REFUSED]
        for message, raised in (*refused, (SILENT[0], github.Unanswered)):
            failed = subprocess.CalledProcessError(1, "gh", stderr=message)
            with self.subTest(message), mock.patch("subprocess.run", side_effect=failed), self.assertRaises(raised):
                runs.gh_api(["repos/o/r"])
        late = subprocess.TimeoutExpired("gh", 60)
        silent = self.assertRaisesRegex(github.Unanswered, "^gh was silent$")
        with mock.patch("subprocess.run", side_effect=late), silent:
            runs.gh_api(["repos/o/r"])
        with mock.patch("subprocess.run", side_effect=late), self.assertRaises(review_input.Failed) as caught:
            review_input.gh_api(["repos/o/r"])
        self.assertEqual((caught.exception.program, caught.exception.answered), ("gh", False))


class AProgramOfTheReviews(unittest.TestCase):
    """The programs as the workflows start them, with a `gh` that fails each call with one message."""

    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def gh_that_says(self, message):
        """The PATH of a `gh` that fails with this message."""
        gh = self.folder / "gh"
        # What it writes may hold a byte that is no text.
        lines = ["import sys", f"sys.stderr.buffer.write(b'\\xff ' + {message!r}.encode())", "sys.exit(1)"]
        gh.write_text("\n".join([f"#!{sys.executable}", *lines, ""]))
        gh.chmod(0o755)
        return f"{self.folder}:{os.environ['PATH']}"

    def start(self, program, message, **env):
        (self.folder / "output").write_text("")
        given = {"PATH": self.gh_that_says(message), "RUNNER_TEMP": str(self.folder), "GH_TOKEN": "t"}
        given |= {"GITHUB_OUTPUT": str(self.folder / "output"), "GITHUB_REPOSITORY": "o/r", "GH_REPO": "o/r"}
        given |= {"HEAD_SHA": "a" * 40, "GITHUB_SERVER_URL": "https://github.com", "PR": "7"} | env
        command = [sys.executable, "-I", str(ROOT / "scripts/ci_start.py"), f"scripts/{program[0]}", *program[1:]]
        done = subprocess.run(command, cwd=self.folder, env=given, capture_output=True, text=True)
        return done.returncode, [line for line in done.stdout.splitlines() if line == github.SILENCE]

    def test_the_budget_and_the_writer_of_the_input_say_it(self):
        budget = {"REVIEW_FILE": "claude-review.yml", "RUN_ID": "1", "RUN_ATTEMPT": "1"}
        budget |= {"REQUEST_ID": "2", "REQUEST_ATTEMPT": "1"}
        written = {"REVIEWS": "[]", "HEAD_FILES": "1"}
        for program, env in ((["ci_review_budget.py"], budget), (["ci_review_input.py"], written)):
            for message, said in ((SILENT[0], [github.SILENCE]), (REFUSED[0], [])):
                with self.subTest(program, message=message):
                    self.assertEqual(self.start(program, message, **env), (1, said))

    def test_so_does_what_posts_a_comment(self):
        env = {"GH_TOKEN": "t", "PR": "7", "GITHUB_REPOSITORY": "o/r", "GITHUB_STEP_SUMMARY": os.devnull}
        for message, said in ((SILENT[0], github.SILENCE + "\n"), (REFUSED[0], "")):
            env["PATH"], out = self.gh_that_says(message), io.StringIO()
            with self.subTest(message), mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                self.assertEqual(security.post("text"), 3)
                self.assertEqual(out.getvalue(), said)


class TheResolver(unittest.TestCase):
    def test_it_says_it_for_github_and_for_git_and_for_nothing_else(self):
        import ci_git
        import ci_resolver

        for raised, said in (
            (github.Unanswered("GitHub GET /x: HTTP 502"), github.SILENCE + "\n"),
            (ci_git.GitFailed("git fetch exited 128"), github.SILENCE + "\n"),
            (github.PostMergeError("source run must identify exactly one PR"), ""),
            (ValueError("not JSON"), ""),
        ):
            event, out = Path(self.enterContext(tempfile.TemporaryDirectory()), "event.json"), io.StringIO()
            event.write_text(json.dumps({}))
            env = {"GITHUB_EVENT_NAME": "workflow_run", "GITHUB_EVENT_PATH": str(event), "GITHUB_REPOSITORY": "o/r"}
            env |= {"GITHUB_RUN_ATTEMPT": "1", "GH_TOKEN": "t", "GITHUB_OUTPUT": os.devnull}
            with (
                self.subTest(raised),
                mock.patch.dict(os.environ, env),
                mock.patch.object(ci_resolver, "resolve", side_effect=raised),
                contextlib.redirect_stdout(out),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                self.assertEqual((ci_resolver.main(), out.getvalue()), (1, said))


if __name__ == "__main__":
    unittest.main()

"""A program that GitHub leaves without an answer says so in one fixed line (scripts/ci_no_answer.py, ADR-0061).

scripts/ci_job_retry.py reads that line and runs the job again. A refusal, which a wait does not change, says nothing.
"""

import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from email.message import Message
from pathlib import Path
from unittest import mock
from urllib.error import HTTPError, URLError

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_github as github  # noqa: E402
import ci_job_retry  # noqa: E402
import ci_review_input as review_input  # noqa: E402
import ci_review_runs as runs  # noqa: E402
import ci_review_security as security  # noqa: E402

# What `gh` writes when GitHub refuses, and when no answer about the thing comes back.
REFUSED = (
    "gh: Not Found (HTTP 404)",
    "gh: Reference exists (HTTP 422)",
    "gh: Conflict (HTTP 409)",
    "gh: Problems parsing JSON (HTTP 400)",
    "gh: Bad credentials (HTTP 401)",
    "gh: Resource not accessible by integration (HTTP 403)",
    "gh: Pull Request is not mergeable (HTTP 405)",
    "gh: Required status check \"merge\" is failing. (HTTP 405)",
    "gh: 7 of 11 required status checks have not succeeded: 5 expected and 1 failing. (HTTP 405)",
    "gh: 2 of 3 required status checks are expected.\nRequired status check \"merge\" is failing. (HTTP 405)",
    "HTTP 499: no name (https://api.github.com/x)",
    "GraphQL: Could not resolve to a PullRequest with the number of 7. (repository.pullRequest)",
    "GraphQL: Resource not accessible by integration (addComment)",
    # source: gh 2.89.0 in a job that gives it no token
    "gh: To use GitHub CLI in a GitHub Actions workflow, set the GH_TOKEN environment variable. Example:\n  env:",
)
SILENT = (
    "gh: HTTP 502",
    "gh: Server Error (HTTP 500)",
    "gh: API rate limit exceeded for installation ID 7. (HTTP 403)",
    "gh: You have exceeded a secondary rate limit. Please wait a few minutes before you try again. (HTTP 403)",
    "gh: Base branch was modified. Review and try the merge again. (HTTP 405)",
    "gh: HTTP 408",
    "gh: Too Many Requests (HTTP 429)",
    "gh: Moved (HTTP 399)",
    "GraphQL: API rate limit already exceeded for user ID 7.",
    "GraphQL: Something went wrong while executing your query on 2026-12-24T10:00:00Z.",
    "GraphQL: was submitted too quickly (addComment)",
    "gh: Required status check \"merge\" is expected. (HTTP 405)",
    "gh: Required status check \"merge\" is pending. (HTTP 405)",
    "gh: 2 of 2 required status checks are expected. (HTTP 405)",
    "gh: Repository rule violations found\n\n2 of 3 required status checks are expected.\n\n (HTTP 405)",
    "gh: 11 of 12 required status checks have not succeeded: 10 expected and 1 pending. (HTTP 405)",
    "gh: Head branch was modified. Review and try the merge again. (HTTP 409)",
    "gh: Merge already in progress (HTTP 405)",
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


class WhatTheApiSays(unittest.TestCase):
    """The same, for the programs that ask it without `gh`."""

    def asked(self, status, body, **headers):
        """What a request raises that is answered so. In the name of a header, `_` stands for `-`."""
        given = Message()
        for name, value in headers.items():
            given[name.replace("_", "-")] = value
        answer = HTTPError("https://api.github.com/x", status, "x", given, io.BytesIO(body))
        with mock.patch.object(github, "urlopen", side_effect=answer), self.assertRaises(github.PostMergeError) as it:
            github.GitHub("t").request("GET", "/x")
        self.assertEqual(str(it.exception), f"GitHub GET /x: HTTP {status}")
        # A merge that GitHub still works on has no answer yet, whatever the status of this one.
        self.assertEqual(it.exception.status, None if b"in progress" in body else status)
        return type(it.exception)

    def test_a_refusal_is_an_answer_and_a_limit_is_none(self):
        no_right, limit = b"Resource not accessible by integration", b"API rate limit exceeded for installation ID 7."
        moved = b"Base branch was modified. Review and try the merge again."
        for status, message, raised in (
            (401, b"Bad credentials", github.Refused),
            (403, no_right, github.Refused),
            (404, b"Not Found", github.Refused),
            (405, b"Pull Request is not mergeable", github.Refused),
            (403, limit, github.Unanswered),
            (405, moved, github.Unanswered),
            (405, b"Merge already in progress", github.Unanswered),
            (405, b"Required status check 'merge' is expected.", github.Unanswered),
            (403, b"You have exceeded a secondary rate limit.", github.Unanswered),
            (403, b"was submitted too quickly", github.Unanswered),
            (429, b"", github.Unanswered),
            (502, b"Server Error", github.Unanswered),
            # Of the 500s, these two refuse the method and the version of the request.
            (501, b"", github.Refused),
            (505, b"", github.Refused),
        ):
            with self.subTest(status, message=message):
                self.assertIs(self.asked(status, b'{"message": "%s"}' % message), raised)

    def test_the_headers_of_a_limit_say_it_too(self):
        """GitHub gives no words with some, and a proxy can take them. A 404 whose question was the last of the quota
        is an answer, and so is a permission that is missing while some is left."""
        # source: https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api#exceeding-the-rate-limit
        left, spent = {"x_ratelimit_remaining": "1"}, {"x_ratelimit_remaining": "0", "x_ratelimit_reset": "1798207200"}
        for status, headers, raised in (
            (403, spent, github.Unanswered),
            (403, {"Retry_After": "60"}, github.Unanswered),
            (403, left, github.Refused),
            (404, spent, github.Refused),
            (404, {"Retry_After": "60"}, github.Refused),
        ):
            with self.subTest(status, headers=headers):
                self.assertIs(self.asked(status, b"", **headers), raised)

    def test_a_server_that_is_not_github_is_no_silence(self):
        certificate = "[SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed: self-signed certificate"
        nobody = "[Errno 111] Connection refused"
        for why, raised in ((certificate, github.PostMergeError), (nobody, github.Unanswered)):
            failed = mock.patch.object(github, "urlopen", side_effect=URLError(why))
            with self.subTest(why), failed, self.assertRaises(github.PostMergeError) as caught:
                github.GitHub("t").request("GET", "/x")
            self.assertIs(type(caught.exception), raised)

    def test_a_body_that_is_not_read_says_nothing(self):
        for body in (b"", b"<html>rate limit</html>", b'["rate limit"]', b"{}", b'"rate limit"', b"\xff"):
            for status, raised in ((403, github.Refused), (502, github.Unanswered)):
                with self.subTest(body, status=status):
                    self.assertIs(self.asked(status, body), raised)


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
        given |= {"HEAD_BRANCH": "feat/x", "HEAD_SHA": "a" * 40, "GITHUB_SERVER_URL": "https://github.com", "PR": "7"} | env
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

    def test_and_what_waits_for_gh_past_its_time(self):
        late, out = subprocess.TimeoutExpired("gh", 60), io.StringIO()
        summary = self.folder / "summary"
        env = {"GH_TOKEN": "t", "PR": "7", "GITHUB_REPOSITORY": "o/r", "GITHUB_STEP_SUMMARY": str(summary)}
        with mock.patch.dict(os.environ, env), mock.patch("subprocess.run", side_effect=late):
            with contextlib.redirect_stdout(out):
                self.assertEqual(security.post("text"), 3)
        self.assertEqual(out.getvalue(), github.SILENCE + "\n")
        self.assertEqual(summary.read_text(), "The findings could not be posted (gh was silent).\n")


class ACommentPostedOnce(unittest.TestCase):
    """The job starts again when an answer was lost: what GitHub took before stays, and is not posted twice."""

    GH = """import json, os, sys
place = {place!r}
kept = json.loads(open(place).read())
if sys.argv[1] == "api":
    kept["asked"].append(sys.argv[2:])
    open(place, "w").write(json.dumps(kept))
    import subprocess
    answer = [{{"user": {{"login": who}}, "body": body}} for who, body in kept["there"]]
    filter = sys.argv[sys.argv.index("--jq") + 1]
    sys.exit(subprocess.run(["{jq}", "-r", filter], input=json.dumps(answer), text=True).returncode)
assert sys.argv[1:-1] == ["pr", "comment", "7", "--repo", "o/r", "--body-file"], sys.argv
kept["there"].append(["github-actions[bot]", open(sys.argv[-1]).read()])
kept["posts"] += 1
open(place, "w").write(json.dumps(kept))
if kept["posts"] == kept["lost"]:
    sys.stderr.write("gh: HTTP 502")
    sys.exit(1)
"""

    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.place, gh = self.folder / "kept.json", self.folder / "gh"
        jq = shutil.which("jq")
        gh.write_text(f"#!{sys.executable}\n" + self.GH.format(place=str(self.place), jq=jq), encoding="utf-8")
        gh.chmod(0o755)

    def post(self, attempt, *bodies):
        env = {"GH_TOKEN": "t", "PR": "7", "GITHUB_REPOSITORY": "o/r", "GITHUB_STEP_SUMMARY": os.devnull}
        env |= {"PATH": str(self.folder), **({"GITHUB_RUN_ATTEMPT": attempt} if attempt else {})}
        with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(io.StringIO()):
            if attempt is None:
                os.environ.pop("GITHUB_RUN_ATTEMPT", None)
            code = security.post(*bodies)
        return code, json.loads(self.place.read_text())

    def kept(self, *there):
        """What the pull request has, and nothing is lost."""
        self.place.write_text(json.dumps({"there": list(there), "asked": [], "posts": 0, "lost": 0}))

    def test_the_comment_whose_answer_was_lost_is_not_posted_again(self):
        self.place.write_text(json.dumps({"there": [], "asked": [], "posts": 0, "lost": 2}))
        bodies = tuple(f"## Of this head\n\nPart {part} of 3.\n\nWhat é it says.\u2028\n" for part in (1, 2, 3))
        code, kept = self.post("1", *bodies)
        self.assertEqual((code, len(kept["there"]), kept["asked"]), (3, 2, []))
        code, kept = self.post("2", *bodies)
        self.assertEqual((code, [body for _, body in kept["there"]]), (0, list(bodies)))
        self.assertEqual(kept["asked"][0][0], "repos/o/r/issues/7/comments?per_page=100")
        self.assertIn("--paginate", kept["asked"][0])

    def test_the_same_text_of_another_author_does_not_count(self):
        self.kept(["someone", "text\n"])
        code, kept = self.post("2", "text\n")
        self.assertEqual((code, kept["posts"]), (0, 1))

    def test_what_is_all_there_is_not_posted_again(self):
        """An answer that is lost after the last one, or a job that is started again for another reason. A comment under
        another title came since: it says nothing of this review."""
        bodies = [f"## Of this head\n\nPart {part} of 2.\n" for part in (1, 2)]
        for since in ([], [["github-actions[bot]", "### Claude review\n\nIt approves.\n"]]):
            for before in ([], [["github-actions[bot]", "## Of this head\n\nOf a run before.\n"]]):
                for count in (1, 2):
                    with self.subTest(since=len(since), before=len(before), count=count):
                        mine = [["github-actions[bot]", body] for body in bodies[:count]]
                        self.kept(*before, *mine, *since)
                        code, kept = self.post("2", *bodies[:count])
                        self.assertEqual((code, kept["posts"], len(kept["asked"])), (0, 0, 1))

    def test_a_first_attempt_asks_for_nothing(self):
        """Nor does one that nothing counts: a person started it, outside of a run."""
        for attempt in ("1", None):
            with self.subTest(attempt):
                self.kept()
                code, kept = self.post(attempt, "text\n")
                self.assertEqual((code, kept["posts"], kept["asked"]), (0, 1, []))


class TheResolver(unittest.TestCase):
    def test_it_says_it_for_github_and_for_git_and_for_nothing_else(self):
        import ci_git
        import ci_resolver

        for raised, said in (
            (github.Unanswered("GitHub GET /x: HTTP 502"), github.SILENCE + "\n"),
            (ci_git.GitUnanswered("git fetch exited 128"), github.SILENCE + "\n"),
            (ci_git.GitFailed("git fetch exited 128"), ""),
            (github.Refused("GitHub GET /x: HTTP 404", 404), ""),
            (github.PostMergeError("source run must identify exactly one PR"), ""),
            (ValueError("not JSON"), ""),
        ):
            event, out = Path(self.enterContext(tempfile.TemporaryDirectory()), "event.json"), io.StringIO()
            event.write_text(json.dumps({}))
            env = {"GITHUB_EVENT_NAME": "workflow_run", "GITHUB_EVENT_PATH": str(event), "GITHUB_REPOSITORY": "o/r"}
            env |= {"GITHUB_RUN_ID": "77", "GITHUB_RUN_ATTEMPT": "1", "GH_TOKEN": "t", "GITHUB_OUTPUT": os.devnull}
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

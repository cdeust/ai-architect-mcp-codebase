"""Why a Claude session failed, in one word read from its trace (scripts/ci_session_failure.py, ADR-0061).

From 13 to 15 December 2026 every review of architect-os ended in one second, at no cost, on a refused request: the
trace held no assistant message, only a result with `is_error`. The word is read, in this order, from the error of the
last assistant message, then the HTTP status of the last result, then, unless that result succeeded, the error of the
last `api_retry` after the last assistant message: a retry that was answered explains nothing of the end of the run.
"""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import yaml

SCRIPTS = Path(__file__).resolve().parents[1]
PROGRAM = SCRIPTS / "ci_session_failure.py"
CLAUDE = SCRIPTS.parent / ".github/workflows/claude.yml"
SECRET = "a key and the prompt"


def said(error=None):
    """An assistant message, with the error it ended on."""
    return {"type": "assistant", "error": error, "message": SECRET}


def retried(error):
    return {"type": "system", "subtype": "api_retry", "error": error}


def result(status=None, **changed):
    return {"type": "result", "subtype": "success", "is_error": True, "api_error_status": status, **changed}


IDLE = "::notice title=Claude session work::NONE\n"


def written(trace):
    """What the program writes of the end of that trace, without a word on what the session did."""
    out, err = whole(trace)
    return out.replace(IDLE, ""), err


def whole(trace):
    """What the program writes of that trace, a text or messages; None when the action left no file."""
    with tempfile.TemporaryDirectory() as temp:
        if trace is not None:
            text = trace if isinstance(trace, str) else json.dumps(trace)
            Path(temp, "claude-execution-output.json").write_text(text, encoding="utf-8")
        done = subprocess.run(
            [sys.executable, "-I", str(SCRIPTS / "ci_start.py"), str(PROGRAM)],
            capture_output=True,
            text=True,
            check=True,
            env={**os.environ, "RUNNER_TEMP": temp},
        )
    return done.stdout, done.stderr


def notices(category, status=None):
    lines = [f"::notice title=Claude session failure::{category}\n"]
    if status is not None:
        lines.append(f"::notice title=Claude session status::{status}\n")
    return "".join(lines), ""


class AFailedSession(unittest.TestCase):
    def test_the_last_thing_that_failed_is_the_reason(self):
        for messages, category, status in (
            ([said("rate_limit"), result()], "RATE_LIMIT", None),
            ([said("billing_error"), result()], "ACCOUNT", None),
            ([said("verification_required"), result()], "ACCOUNT", None),
            ([said("max_output_tokens"), result()], "OUTPUT", None),
            ([said("server_error"), said("authentication_failed"), result(429)], "AUTH", 429),
            ([said("a word nobody knows"), result()], "UNCLASSIFIED", None),
            ([said(["rate_limit"]), result()], "UNCLASSIFIED", None),
            ([said("rate_limit"), said(), result()], "UNCLASSIFIED", None),
            ([retried("rate_limit"), result()], "RATE_LIMIT", None),
            ([retried("rate_limit")], "RATE_LIMIT", None),
            ([retried("rate_limit"), {"type": "result"}], "RATE_LIMIT", None),
            ([retried("rate_limit"), result(is_error=False)], "UNCLASSIFIED", None),
            ([retried("overloaded"), retried("rate_limit"), result()], "RATE_LIMIT", None),
            ([retried("overloaded"), result(429)], "RATE_LIMIT", 429),
            ([retried(7), result()], "UNCLASSIFIED", None),
            ([retried("rate_limit"), said(), result(400)], "REQUEST", 400),
            ([retried("rate_limit"), said(), result()], "UNCLASSIFIED", None),
            ([said(), retried("rate_limit"), result()], "RATE_LIMIT", None),
            ([said("rate_limit"), retried("overloaded"), result()], "RATE_LIMIT", None),
            ([None, "x", 7, retried("rate_limit"), "y"], "RATE_LIMIT", None),
            # Only a result has a status, only an api_retry has the error of one, and each is a word that is known.
            ([result(429), {"type": "system", "subtype": "end", "api_error_status": 500}], "RATE_LIMIT", 429),
            ([{"type": "system", "subtype": "init", "error": "rate_limit"}, result()], "UNCLASSIFIED", None),
            ([retried(["rate_limit"]), result()], "UNCLASSIFIED", None),
            ([retried("a word nobody knows"), result()], "UNCLASSIFIED", None),
            ([], "UNCLASSIFIED", None),
        ):
            with self.subTest(messages=messages):
                self.assertEqual(written(messages), notices(category, status))

    def test_a_request_refused_before_any_message_leaves_its_status(self):
        for status, category in (
            (400, "REQUEST"),
            (401, "AUTH"),
            (402, "ACCOUNT"),
            (403, "AUTH"),
            (404, "MODEL"),
            (413, "REQUEST"),
            (418, "UNCLASSIFIED"),
            (422, "REQUEST"),
            (429, "RATE_LIMIT"),
            (499, "UNCLASSIFIED"),
            (500, "PROVIDER"),
            (529, "PROVIDER"),
            (599, "PROVIDER"),
            (100, "UNCLASSIFIED"),
        ):
            with self.subTest(status=status):
                self.assertEqual(written([result(status)]), notices(category, status))
        for other in ("429", True, 99, 600, 429.0):
            with self.subTest(status=other):
                self.assertEqual(written([result(other)]), notices("UNCLASSIFIED"))
        self.assertEqual(written([result(401), result(429)]), notices("RATE_LIMIT", 429))

    def test_a_trace_that_cannot_be_read_is_said(self):
        for trace in (None, "{", "[" * 200_000, {"type": "assistant", "error": "rate_limit"}):
            with self.subTest(trace=str(trace)[:9]):
                self.assertEqual(written(trace), notices("UNAVAILABLE"))

    def test_the_log_holds_the_two_notices_and_nothing_of_the_trace(self):
        out, err = whole([said("invalid_request"), result(400, result=SECRET, errors=[SECRET])])
        self.assertEqual((out, err), notices("REQUEST", 400))

    def test_a_session_that_used_no_tool_is_said_to_have_done_nothing(self):
        def answered(*blocks):
            return {"type": "assistant", "message": {"content": [{"type": kind, "text": SECRET} for kind in blocks]}}

        text, tool = answered("text", "thinking"), answered("text", "tool_use")
        user = {"type": "user", "message": {"content": [{"type": "tool_result"}]}}
        for what, trace, idle in (
            ("refused before any message", [{"type": "system", "subtype": "init"}, result(429)], True),
            ("stopped after a text", [text, result(429)], True),
            ("stopped after a tool", [text, tool, user, result(429)], False),
            ("stopped after a tool, then a text", [tool, user, text, result(429)], False),
            ("a tool that the API runs", [answered("server_tool_use"), result(429)], False),
            ("no end", [text], False),
            ("nothing", [], False),
            ("no list of messages", {"type": "result"}, False),
            ("a message of no known shape", ["x", text, result(429)], False),
            ("an answer of no known shape", [said(), result(429)], False),
            ("a content of no known shape", [{"type": "assistant", "message": {"content": SECRET}}, result()], False),
            ("a block of no known shape", [{"type": "assistant", "message": {"content": [SECRET]}}, result()], False),
            ("no trace", None, False),
        ):
            with self.subTest(what):
                self.assertEqual(whole(trace)[0].count(IDLE), int(idle))

    def test_a_session_that_writes_in_its_checkout_changes_nothing_of_the_program(self):
        # claude.yml keeps the text before the session, and runs what it kept. In between, the session wrote one of its
        # own at that place, and a module where the step runs.
        steps = yaml.safe_load(CLAUDE.read_text(encoding="utf-8"))["jobs"]["claude"]["steps"]
        at = next(index for index, step in enumerate(steps) if step.get("id") == "claude")
        keep, say = steps[at - 1], steps[at + 1]
        self.assertEqual((keep["id"], say["env"]), ("kept", {"PROGRAM": "${{ steps.kept.outputs.program }}"}))
        with tempfile.TemporaryDirectory() as folder:
            here, outputs = Path(folder), Path(folder, "outputs")
            (here / "scripts").mkdir()
            (here / "claude-execution-output.json").write_text(json.dumps([result(429)]), encoding="utf-8")
            program = here / "scripts/ci_session_failure.py"
            program.write_bytes(PROGRAM.read_bytes())

            def run(step, **env):
                env = {**os.environ, "GITHUB_OUTPUT": str(outputs), "RUNNER_TEMP": folder, **env}
                command = ["bash", "-e", "-c", step["run"]]
                done = subprocess.run(command, cwd=folder, env=env, capture_output=True, text=True, check=True)
                return done.stdout, done.stderr

            self.assertEqual(run(keep), ("", ""))
            for path in (program, here / "json.py", here / "scripts/json.py"):
                path.write_text("raise SystemExit('of the session')", encoding="utf-8")
            name, _, kept = outputs.read_text(encoding="utf-8").rstrip("\n").partition("=")
            self.assertEqual(name, "program")
            out, err = notices("RATE_LIMIT", 429)
            self.assertEqual(run(say, PROGRAM=kept), (out + IDLE, err))

    def test_each_error_that_the_sdk_names_has_its_word(self):
        # The list of its type SDKAssistantMessageError, without `unknown`.
        for error, category in {
            "authentication_failed": "AUTH",
            "oauth_org_not_allowed": "AUTH",
            "cloud_credential_error": "AUTH",
            "account_on_hold": "ACCOUNT",
            "billing_error": "ACCOUNT",
            "verification_required": "ACCOUNT",
            "model_not_found": "MODEL",
            "rate_limit": "RATE_LIMIT",
            "overloaded": "PROVIDER",
            "server_error": "PROVIDER",
            "invalid_request": "REQUEST",
            "max_output_tokens": "OUTPUT",
            "unknown": "UNCLASSIFIED",
        }.items():
            with self.subTest(error):
                self.assertEqual(written([said(error), result()]), notices(category))


if __name__ == "__main__":
    unittest.main()

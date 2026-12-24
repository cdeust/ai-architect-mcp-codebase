"""The answer of a session goes to the job that publishes it as a file, whole whatever its size (ADR-0065)."""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import json
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ci_review_answer  # noqa: E402


class AnswerTests(unittest.TestCase):
    def keep(self, *messages, part="3", attempt="2"):
        """Runs the script on the messages of a session; what it kept, its output and what it printed."""
        with tempfile.TemporaryDirectory() as tmp:
            session, output, printed = Path(tmp) / "session.json", Path(tmp) / "output", StringIO()
            session.write_text(json.dumps(list(messages)))
            env = {"EXECUTION_FILE": str(session), "RUNNER_TEMP": tmp, "GITHUB_OUTPUT": str(output), "PART": part, "ATTEMPT": attempt}
            with mock.patch.dict(os.environ, env), redirect_stdout(printed):
                ci_review_answer.main()
            self.assertEqual(output.read_text(), f"file={tmp}/model-answer/{part}-{attempt}.json\n")
            [file] = Path(tmp).glob("model-answer/*")
            self.assertEqual(file.name, f"{part}-{attempt}.json")
            return file.read_text(), printed.getvalue()

    def test_the_last_structured_output_is_kept_whole(self):
        large = {"findings": [{"description": "x" * 400_000}]}  # past the 128 KiB of one environment variable
        kept, printed = self.keep({"type": "system"}, {"structured_output": {"findings": []}}, {"structured_output": large})
        self.assertEqual((json.loads(kept), printed), (large, ""))

    def test_a_session_without_an_answer_hands_an_empty_one_over(self):
        # Without a file of its own, the answer of the attempt before would be published as the one of this attempt.
        kept, printed = self.keep({"type": "result", "result": "text"})
        self.assertEqual(kept, "")
        self.assertIn("no structured output", printed)

    def test_an_answer_with_a_credential_is_withheld_and_not_shown(self):
        token = "ghp_" + "A1" * 20
        for answer in ({"a": [token]}, {token: 1}, {"a": token[:6] + "\u200b" + token[6:]}):
            kept, printed = self.keep({"structured_output": answer})
            self.assertEqual(kept, "")
            self.assertIn("withheld", printed)
            self.assertNotIn(token, printed)


if __name__ == "__main__":
    unittest.main()

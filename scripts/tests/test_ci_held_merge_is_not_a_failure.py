"""A merge that waits ends the resolver green, with a notice (ADR-1128)."""

import contextlib
import io
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import unittest
import unittest.mock

ROOT = Path(__file__).resolve().parents[2]
ENGINE = ROOT / ".github/workflows/pipeline-post-merge.yml"
sys.path.insert(0, str(ROOT / "scripts"))
import ci_resolver  # noqa: E402


def run_main(outcome):
    """Exit code, stdout, stderr and outputs of main() when resolve() ends in outcome."""

    def resolve(*_):
        if isinstance(outcome, str):
            raise ci_resolver.PostMergeError(outcome)
        return outcome

    with tempfile.TemporaryDirectory() as tmp:
        event, output = Path(tmp) / "event.json", Path(tmp) / "output"
        event.write_text(json.dumps({}))
        output.write_text("")
        env = {
            "GITHUB_EVENT_NAME": "workflow_run",
            "GITHUB_EVENT_PATH": str(event),
            "GITHUB_REPOSITORY": "o/r",
            "GH_TOKEN": "t",
            "GITHUB_OUTPUT": str(output),
        }
        out, err = io.StringIO(), io.StringIO()
        with (
            unittest.mock.patch.dict(os.environ, env),
            unittest.mock.patch.object(ci_resolver, "resolve", resolve),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(err),
        ):
            code = ci_resolver.main()
        return code, out.getvalue(), err.getvalue(), output.read_text()


WAITS = (
    "merge held: Pipeline has not succeeded on this head",
    "merge held: no Claude review ran on this head",
    "merge held: Claude has not posted a verdict on this head",
    "merge held: Claude review verdict is block",
    "merge held: the Claude review of this run gave no verdict",
    "PR head advanced after testing",
)


class HeldMergeTests(unittest.TestCase):
    def test_a_waiting_merge_is_green_and_writes_no_output(self):
        for reason in WAITS:
            with self.subTest(reason=reason):
                code, out, err, outputs = run_main(reason)
                self.assertEqual(code, 0)
                self.assertIn(f"::notice title=Merge not made::{reason}", out)
                self.assertEqual((err, outputs), ("", ""))

    def test_every_waiting_reason_of_the_resolver_is_covered(self):
        source = "".join((ROOT / "scripts" / name).read_text() for name in ("ci_resolver.py", "ci_merge_policy.py"))
        for reason in WAITS:
            self.assertIn(f'"{reason}"', source)
        held = set(re.findall(r'"(merge held: [^"]+)"', source))
        # The one reason that quotes what holds the merge: where the open threads are.
        quoted = {"merge held: {len(found)} open review thread(s): "}
        self.assertEqual(held - quoted, {r for r in WAITS if r.startswith("merge held:")})
        self.assertLessEqual(quoted, held)

    def test_a_path_in_the_reason_cannot_start_a_workflow_command(self):
        code, out, _, _ = run_main("merge held: 1 open review thread(s): a%\n::add-mask::b:3")
        self.assertEqual((code, out.count("\n")), (0, 1))
        self.assertIn("a%25%0A::add-mask::b:3", out)

    def test_any_other_refusal_still_fails(self):
        for reason in (
            "PR label holds merge",
            "source merge gate requires completed unit",
            "GitHub did not confirm a completed merge",
            "PR is closed or draft",
        ):
            with self.subTest(reason=reason):
                code, out, err, outputs = run_main(reason)
                self.assertEqual(code, 1)
                self.assertIn(f"post-merge: {reason}", err)
                self.assertEqual(outputs, "")

    def test_a_merge_still_writes_its_outputs(self):
        result = {
            "tested_sha": "c" * 40,
            "run_tests": "true",
            "pr_number": "7",
            "reason": "x",
        }
        code, _, _, outputs = run_main(result)
        self.assertEqual(code, 0)
        self.assertIn("pr_number=7\n", outputs)

    def test_no_job_runs_after_a_waiting_resolver(self):
        text = ENGINE.read_text()
        closer = text.split("\n  close-issues:\n", 1)[1].split("\n    runs-on:", 1)[0]
        self.assertIn("needs.resolve.outputs.pr_number != ''", closer)
        contract = text.split("\n  contract:\n", 1)[1].split("\n    runs-on:", 1)[0]
        self.assertIn("needs.resolve.outputs.run_tests == 'true'", contract)


if __name__ == "__main__":
    unittest.main()

"""Every workflow that runs Claude runs the same one, with the model and the effort written down.

The Claude workflows of a repository are bumped together: a pin left behind runs an
older Claude Code, which may not know the model. The effort is written because a default
belongs to the model and to the Claude Code that runs it: a bump of either could move the
depth of a review without a line of diff saying so.
"""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"
ACTION = "anthropics/claude-code-action@"
# workflow -> (model, effort)
EXPECTED = {
    "claude.yml": ("claude-sonnet-5-6", "medium"),
    "claude-review.yml": ("claude-sonnet-5-6", "medium"),
    "claude-dependabot-review.yml": ("claude-sonnet-5-6", "medium"),
    "claude-security-review.yml": ("claude-opus-5-6", "medium"),
}


def claude_workflows():
    return {p.name: p.read_text() for p in sorted(WORKFLOWS.glob("*.yml")) if ACTION in p.read_text()}


class ClaudeRuntimeTests(unittest.TestCase):
    def test_no_claude_workflow_is_left_out(self):
        self.assertEqual(set(claude_workflows()), set(EXPECTED))

    def test_one_action_commit_everywhere(self):
        pins = {pin for text in claude_workflows().values() for pin in re.findall(ACTION + r"(\S+)", text)}
        self.assertEqual(len(pins), 1, pins)
        self.assertRegex(pins.pop(), r"^[0-9a-f]{40}$")

    def test_the_model_and_the_effort_are_written(self):
        for name, text in claude_workflows().items():
            with self.subTest(workflow=name):
                self.assertEqual(
                    (re.findall(r'^ +--model "([^"]+)"$', text, re.M), re.findall(r"^ +--effort (\S+)$", text, re.M)),
                    ([EXPECTED[name][0]], [EXPECTED[name][1]]),
                )


if __name__ == "__main__":
    unittest.main()

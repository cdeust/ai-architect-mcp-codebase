"""What a workflow quotes in its log starts no line of it: the runner takes one that starts with `::` for a command.

The resolver's own reasons are in test_ci_held_merge_is_not_a_failure.py, and the names of files in
test_ci_review_judges.py. Here, the two other texts nobody of this repository wrote: the author of a commit, and what
the MCP registry answers.
source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-commands
"""

from pathlib import Path
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest

import yaml

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github/workflows"
COMMAND = "::add-mask::a"


def script(file, job, step):
    steps = yaml.safe_load((WORKFLOWS / file).read_text())["jobs"][job]["steps"]
    return next(one["run"] for one in steps if one.get("name") == step)


def commands(log):
    """The lines the runner takes for a command: it ends a line at either end."""
    return [line for line in re.split(r"[\r\n]", log) if line.lstrip().startswith("::")]


class LogLinesTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.tmp = Path(folder.name)

    def git(self, *args, name="t"):
        who = {f"GIT_{role}_{what}": value for role in ("AUTHOR", "COMMITTER") for what, value in (("NAME", name), ("EMAIL", "t@t"))}
        env = {"PATH": os.environ["PATH"], "HOME": str(self.tmp), "GIT_CONFIG_NOSYSTEM": "1", **who}
        return subprocess.run(["git", *args], cwd=self.tmp, env=env, capture_output=True, check=True).stdout.decode().strip()

    def test_the_name_of_an_author_is_no_command(self):
        self.git("init", "--quiet", "-b", "main")
        self.git("commit", "--quiet", "--allow-empty", "-m", "base")
        base, name = self.git("rev-parse", "HEAD"), f"a%0A\r{COMMAND}"
        self.git("commit", "--quiet", "--allow-empty", "-m", "c", name=name)
        self.assertIn(f"\r{COMMAND}", self.git("show", "-s", "--format=%an"), "git keeps it in the name")
        check = script("dco.yml", "dco", "Check Signed-off-by on each commit of the PR")
        for signed, code in ((False, 1), (True, 0)):
            if signed:
                self.git("commit", "--quiet", "--amend", "--allow-empty", "--signoff", "-m", "c", name=name)
            env = {"PATH": os.environ["PATH"], "BASE_SHA": base, "HEAD_SHA": "HEAD", "PR_AUTHOR": "someone"}
            done = subprocess.run(["bash", "-c", check], cwd=self.tmp, env=env, capture_output=True)
            log = done.stdout.decode()
            with self.subTest(signed=signed):
                self.assertEqual(done.returncode, code, log)
                self.assertIn(f"a%250A%0D{COMMAND} <t@t>", log)
                self.assertEqual([line for line in commands(log) if not line.startswith("::error::commit ")], [])

    def test_the_answer_of_the_registry_is_no_command(self):
        step = script("release.yml", "publish_registry", "Verify the registry now serves the published version")
        program = step.split("LATEST_PY='\n", 1)[1].split("\n'\n", 1)[0]
        for version, said in (("0.9.1", "0.9.1"), ("1.0.0-rc.1+b2", "1.0.0-rc.1+b2"), (f"0.9.1\n{COMMAND}", "unreadable")):
            server = {"name": "io.github.cdeust/ai-architect-mcp-codebase", "version": version}
            latest = {"io.modelcontextprotocol.registry/official": {"isLatest": True}}
            body = self.tmp / "body.json"
            body.write_text(json.dumps({"servers": [{"server": server, "_meta": latest}]}))
            done = subprocess.run([sys.executable, "-I", "-c", program, str(body)], capture_output=True, text=True, check=True)
            with self.subTest(version=version):
                self.assertEqual(done.stdout, f"{said}\n")


if __name__ == "__main__":
    unittest.main()

"""A step fails when any program of a pipe does.

GitHub starts a step without a shell of its own as `bash -e`, which takes the end of a pipe for that of its last
program: `python3 -m unittest … | tail -5` ends well whatever the tests say. With `shell: bash` it is
`bash --noprofile --norc -eo pipefail`.
source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idstepsshell
"""

import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from shell_read import marks_of  # noqa: E402

GITHUB = ROOT / ".github"
BASH = shutil.which("bash")
# What GitHub starts, by the shell that the step has.
STARTS = {None: [BASH, "-e"], "bash": [BASH, "--noprofile", "--norc", "-eo", "pipefail"]}
# `||` is no pipe.
PIPE = re.compile(r"(?<!\|)\|(?!\|)")


def shell_of(*places):
    """The shell of a step: its own, that of its job, or that of its file."""
    return next((shell for shell in places if shell), None)


def default(of):
    return ((of.get("defaults") or {}).get("run") or {}).get("shell")


def steps():
    """Each step that runs a program, by its file and its name, with its shell."""
    for file in sorted(GITHUB.rglob("*.yml")):
        read = yaml.safe_load(file.read_text(encoding="utf-8"))
        if "jobs" not in read and "runs" not in read:
            continue
        jobs = read["jobs"].values() if "jobs" in read else [read["runs"]]
        for job in jobs:
            for step in job.get("steps") or ():
                if "run" in step:
                    name = str(step.get("name") or step.get("id"))
                    yield f"{file.name}: {name}", step, shell_of(step.get("shell"), default(job), default(read))


def hides(step, shell):
    """Whether a program of a pipe can fail unseen. A step that runs after a failure alone hides none, for its job is
    red."""
    piped = PIPE.search(marks_of(step["run"]))
    sets = re.search(r"^\s*set -\w*o pipefail", step["run"], re.M)
    return bool(piped and shell != "bash" and not sets and "failure()" not in str(step.get("if")))


class PipeTests(unittest.TestCase):
    def test_no_step_hides_the_failure_of_a_program_in_a_pipe(self):
        found = list(steps())
        self.assertGreater(len(found), 50)
        self.assertEqual([name for name, step, shell in found if hides(step, shell)], [])

    def test_what_is_a_pipe_that_hides(self):
        for run, shell, hidden in (
            ("make | tail -5", None, True),
            ("make 2>&1 |\n  tail -5", None, True),
            ("make |& tail -5", "sh", True),
            ("make | tail -5", "bash", False),
            ("set -euo pipefail\nmake | tail -5", None, False),
            ("make || true", None, False),
            ("grep 'a|b' \"c|d\" file # e | f", None, False),
            # A command between quotes is one, and what is quoted inside it is none.
            ('last="$(make | tail -1)"', None, True),
            ('echo "made: $(make \"a b\" | tail -1) of $n"', None, True),
            ('last="$(grep \'a|b\' "c|d" file)"', None, False),
            ('last="$(make | tail -1)"', "bash", False),
            ("echo it\\'s | tail -1", None, True),
            ('echo "it\'s" | tail -1', None, True),
        ):
            with self.subTest(run, shell=shell):
                self.assertEqual(hides({"run": run}, shell), hidden)
        self.assertFalse(hides({"run": "make | tail -5", "if": "failure() && steps.a.outcome == 'failure'"}, None))

    def test_the_tests_of_the_pins_stop_their_job(self):
        """The step is played as GitHub starts it, with a Python whose tests fail, then with one whose tests pass."""
        [(step, shell)] = [
            (step, shell) for name, step, shell in steps() if name.startswith("marketplace-pins.yml: Unit tests")
        ]
        with tempfile.TemporaryDirectory() as place:
            python = Path(place) / "python3"
            for code in (1, 0):
                python.write_text(f"#!/bin/sh\necho 'FAILED (failures={code})' >&2\nexit {code}\n", encoding="utf-8")
                python.chmod(0o755)
                path = f"{place}:{os.environ['PATH']}"
                done = subprocess.run(
                    [*STARTS[shell], "-c", step["run"]],
                    env={**os.environ, "PATH": path},
                    capture_output=True,
                    text=True,
                    timeout=60,
                )
                with self.subTest(code):
                    self.assertEqual(done.returncode, code)
                    self.assertIn(f"FAILED (failures={code})", done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main()

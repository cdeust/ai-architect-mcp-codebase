"""scripts/ci_rattle.sh with Bazel, Rattle, git and curl replaced (ADR-0059).

The real proof takes minutes and runs in the `regression` stage. Here a stand-in
for Bazel plays each answer the script must act on, so that a script which
ignores a failed proof, a table that differs or a checker that accepts the
weakened program fails a test. Nothing is fetched.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
TABLE = "src/simplification/verify_verdict.tsv"
COMMIT = "a" * 40

# Bazel's three answers: the build of the workspace, the build of the weakened
# program, and the shutdown. PROOF and WEAKENED choose how each build ends.
BAZEL = """#!/usr/bin/env bash
printf 'bazel %s\\n' "$*" >> "$TOOL_LOG"
case " $* " in *" shutdown "*) exit 0 ;; esac
if [ ! -x ../build/rattle-upstream/rattle/build/rattle ]; then echo "no compiler" >&2; exit 7; fi
theorem="Checking the theorem of //verify_verdict:verify_verdict failed: (Exit 1)"
case " $* " in
  *" //... "*)
    if [ "${PROOF:-holds}" = fails ]; then echo "$theorem" >&2; exit 1; fi
    mkdir -p bazel-bin/verify_verdict
    printf '#!/bin/sh\\nprintf "%s"\\n' "${PRINTS:-the table}" > bazel-bin/verify_verdict/verify_verdict
    chmod +x bazel-bin/verify_verdict/verify_verdict ;;
  *" //verify_verdict "*)
    grep -q 'return Verdict::Block;' verify_verdict/src/main.rt && exit 8
    case "${WEAKENED:-refused}" in
      refused) echo "$theorem" >&2; exit 1 ;;
      accepted) exit 0 ;;
      crashes) echo "error: no space left on device" >&2; exit 1 ;;
    esac ;;
esac
"""

GIT = """#!/usr/bin/env bash
printf 'git %s\\n' "$*" >> "$TOOL_LOG"
if [ "$1" = init ]; then mkdir -p "${@: -1}"; fi
"""

CURL = """#!/usr/bin/env bash
for last; do :; done
while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done
cp "$BODIES/${last##*/}" "$out"
"""

ZSTD = """#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done
echo compiler > "$out"
"""


def sha(body):
    return hashlib.sha256(body.encode()).hexdigest()


class ProofScriptTests(unittest.TestCase):
    def play(self, program="return Verdict::Block;", compiler="packed", **environment):
        """The script in a copy of the repository that holds only what it reads."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "repository"
            (root / "scripts" / "lib").mkdir(parents=True)
            shutil.copy(SCRIPTS / "ci_rattle.sh", root / "scripts")
            shutil.copy(SCRIPTS / "lib" / "pinned-fetch.sh", root / "scripts" / "lib")
            pins = {
                "bazel": {"url": "https://example.test/bazel", "sha256": sha(BAZEL)},
                "rattle": {
                    "source": "https://example.test/rattle.git",
                    "commit": COMMIT,
                    "url": "https://example.test/rattle.zst",
                    "sha256": sha("packed"),
                },
            }
            (root / "scripts" / "rattle-tools.json").write_text(json.dumps(pins))
            source = root / "rattle" / "verify_verdict" / "src" / "main.rt"
            source.parent.mkdir(parents=True)
            source.write_text(program)
            (root / TABLE).parent.mkdir(parents=True)
            (root / TABLE).write_text("the table")
            tools, bodies = Path(directory) / "bin", Path(directory) / "bodies"
            scratch = Path(directory) / "scratch"
            for folder in (tools, bodies, scratch):
                folder.mkdir()
            (bodies / "bazel").write_text(BAZEL)
            (bodies / "rattle.zst").write_text(compiler)
            for name, body in (("git", GIT), ("curl", CURL), ("zstd", ZSTD)):
                (tools / name).write_text(body)
                (tools / name).chmod(0o755)
            log = Path(directory) / "tools.log"
            result = subprocess.run(
                ["bash", str(root / "scripts" / "ci_rattle.sh")],
                capture_output=True,
                text=True,
                env={
                    **os.environ,
                    "PATH": f"{tools}:{os.environ['PATH']}",
                    "TMPDIR": str(scratch),
                    "BODIES": str(bodies),
                    "TOOL_LOG": str(log),
                    **environment,
                },
            )
            result.calls = log.read_text().splitlines() if log.exists() else []
            result.left = list(scratch.iterdir())
            result.program = source.read_text()
            return result

    def test_a_proved_program_that_prints_the_table_passes(self):
        result = self.play()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("verify_verdict proved, its table compared", result.stdout)
        self.assertTrue(any(COMMIT in call and "fetch" in call for call in result.calls))
        self.assertEqual(
            [call.split()[2] for call in result.calls if call.startswith("bazel")],
            ["build", "build", "shutdown"],
        )
        self.assertEqual(result.left, [])
        self.assertEqual(result.program, "return Verdict::Block;")

    def test_every_other_answer_stops_the_stage(self):
        cases = {
            "the proof fails": ({"PROOF": "fails"}, "Checking the theorem"),
            "the table differs": ({"PRINTS": "another table"}, "commit its output"),
            "the weakened program is accepted": ({"WEAKENED": "accepted"}, "did not refuse"),
            "the weakened build fails elsewhere": ({"WEAKENED": "crashes"}, "did not refuse"),
            "nothing is left to weaken": ({"program": "Verdict::Pass"}, "to weaken"),
            "the compiler is not the pinned one": ({"compiler": "other"}, "pinned body changed"),
        }
        for name, (change, message) in cases.items():
            with self.subTest(name):
                result = self.play(**change)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(message, result.stderr)
                self.assertNotIn("proved, its table compared", result.stdout)
                self.assertEqual(result.left, [])


class PinTests(unittest.TestCase):
    def test_the_release_is_the_one_of_the_pinned_commit(self):
        pins = json.loads((SCRIPTS / "rattle-tools.json").read_text())
        rattle = pins["rattle"]
        self.assertRegex(rattle["commit"], r"^[0-9a-f]{40}$")
        self.assertEqual(rattle["source"], "https://github.com/anthropics/rattle.git")
        self.assertIn(f"/rattle-toolchain-{rattle['commit'][:8]}/", rattle["url"])
        for pin in pins.values():
            self.assertRegex(pin["sha256"], r"^[0-9a-f]{64}$")

    def test_bazel_is_the_version_the_workspace_names(self):
        version = (ROOT / "rattle" / ".bazelversion").read_text().strip()
        url = json.loads((SCRIPTS / "rattle-tools.json").read_text())["bazel"]["url"]
        self.assertTrue(re.search(rf"/{re.escape(version)}/bazel-{re.escape(version)}-", url))


if __name__ == "__main__":
    unittest.main()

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

UNAME = """#!/usr/bin/env bash
case "$1" in -s) echo "${SYSTEM:-Linux}" ;; -m) echo "${MACHINE:-x86_64}" ;; esac
"""

# The sed of macOS takes the word after -i for a suffix: the script edits
# nothing in place, so that a developer can run this file there.
SED = """#!/usr/bin/env bash
case " $* " in *" -i"*) echo "sed: edits in place" >&2; exit 1 ;; esac
exec "$REAL_SED" "$@"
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
            stand_ins = {"git": GIT, "curl": CURL, "sed": SED, "zstd": ZSTD, "uname": UNAME}
            for name, body in stand_ins.items():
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
                    "REAL_SED": shutil.which("sed"),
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
        builds = [call for call in result.calls if " build " in call]
        self.assertTrue(all("--lockfile_mode=error" in call for call in builds))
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
            "the system is not Linux": ({"SYSTEM": "Darwin"}, "not Darwin x86_64"),
            "the machine is not x86-64": ({"MACHINE": "aarch64"}, "not Linux aarch64"),
        }
        for name, (change, message) in cases.items():
            with self.subTest(name):
                result = self.play(**change)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(message, result.stderr)
                self.assertNotIn("proved, its table compared", result.stdout)
                self.assertEqual(result.left, [])


GH = """#!/usr/bin/env bash
printf 'gh %s\\n' "$*" >> "$TOOL_LOG"
case "$2" in
  */compare/*) [ "$STATE" = unknown ] && exit 1; echo "$STATE" ;;
  */git/matching-refs/tags/*) echo "$TAGS" ;;
esac
"""


class AdmissionTests(unittest.TestCase):
    """Which commit rattle-toolchain.yml builds, with GitHub replaced."""

    def admit(self, commit=COMMIT, state="ahead", tags="0"):
        with tempfile.TemporaryDirectory() as directory:
            tool = Path(directory) / "gh"
            tool.write_text(GH)
            tool.chmod(0o755)
            log = Path(directory) / "tools.log"
            result = subprocess.run(
                ["bash", str(SCRIPTS / "admit_rattle_toolchain.sh"), commit],
                capture_output=True,
                text=True,
                env={
                    **os.environ,
                    "PATH": f"{directory}:{os.environ['PATH']}",
                    "GITHUB_REPOSITORY": "owner/server",
                    "TOOL_LOG": str(log),
                    "STATE": state,
                    "TAGS": tags,
                },
            )
            result.calls = log.read_text().splitlines() if log.exists() else []
            return result

    def test_a_commit_of_rattle_that_is_not_pinned_yet_is_admitted(self):
        for state in ("ahead", "identical"):
            result = self.admit(state=state)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "tag=rattle-toolchain-aaaaaaaa\n")
            self.assertEqual(
                [call.split()[2] for call in result.calls],
                [
                    f"repos/anthropics/rattle/compare/{COMMIT}...main",
                    "repos/owner/server/git/matching-refs/tags/rattle-toolchain-aaaaaaaa",
                ],
            )

    def test_anything_else_stops_before_the_build(self):
        cases = {
            "a branch": ({"commit": "main"}, "a full commit"),
            "a short commit": ({"commit": COMMIT[:8]}, "a full commit"),
            "a commit of a fork": ({"state": "diverged"}, "not on the main branch"),
            "a commit ahead of the main branch": ({"state": "behind"}, "not on the main branch"),
            "a commit GitHub does not know": ({"state": "unknown"}, ""),
            "a tag that exists": ({"tags": "1"}, "exists already"),
        }
        for name, (change, message) in cases.items():
            with self.subTest(name):
                result = self.admit(**change)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout, "")
                self.assertIn(message, result.stderr)

    def test_the_workflow_builds_the_commit_it_admitted(self):
        workflow = (ROOT / ".github/workflows/rattle-toolchain.yml").read_text()
        self.assertEqual(workflow.count("COMMIT: ${{ inputs.commit }}"), 1)
        self.assertEqual(workflow.count("          commit: ${{ inputs.commit }}"), 2)
        leg = (ROOT / ".github/actions/rattle-leg/action.yml").read_text()
        self.assertNotIn("rattle commit", leg)


class BootstrapTests(unittest.TestCase):
    def test_another_bootstrap_than_the_copied_one_stops_at_once(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "rattle"
            source.mkdir()
            (source / "bootstrap.sh").write_text("another\n")
            result = subprocess.run(
                ["bash", str(SCRIPTS / "rattle_bootstrap.sh"), directory],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 1)
            self.assertIn("not the one copied here", result.stderr)
            self.assertEqual([path.name for path in source.iterdir()], ["bootstrap.sh"])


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

    def test_a_release_restores_no_cache(self):
        self.assertNotIn("actions/cache", (ROOT / ".github/workflows/release.yml").read_text())


if __name__ == "__main__":
    unittest.main()

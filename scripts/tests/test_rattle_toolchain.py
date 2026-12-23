"""Where the Rattle compiler comes from: rattle-toolchain.yml and the pins of scripts/rattle-tools.json (ADR-0059)."""

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
COMMIT = "a" * 40

COMPARE = """#!/usr/bin/env bash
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
            tool.write_text(COMPARE)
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

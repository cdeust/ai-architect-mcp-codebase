"""Where the Rattle compiler comes from: rattle-toolchain.yml and the pins of scripts/rattle-tools.json (ADR-0059)."""

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))
from silence_played import SAID, SILENCE  # noqa: E402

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


# The releases of a repository. A draft has no tag in git, so a second one of the same name can be made.
# source: https://github.com/cli/cli, pkg/cmd/release/create/create.go: a release with files is made as a draft, gets
# them, and is published.
RELEASES = """import json, os, re, subprocess, sys
place, args = os.environ["PLACE"], sys.argv[1:]
kept = json.loads(open(place).read())
cut = False
if args[:3] == os.environ["AT"].split():
    sys.exit(os.environ["SAYS"])
if args[:3] == ["api", "--method", "DELETE"]:
    kept = [one for one in kept if args[3] != f"repos/owner/server/releases/{one['id']}"]
elif args[0] == "api":
    assert args[1:3] == ["repos/owner/server/releases?per_page=100", "--paginate"], args
    done = subprocess.run(["jq", "-r", args[args.index("--jq") + 1]], input=json.dumps(kept), text=True)
    sys.exit(done.returncode)
else:
    assert args[:2] == ["release", "create"], args
    tag, files = args[2], [one for one in args[3:] if one.startswith("release/")]
    if any(one["tag_name"] == tag and not one["draft"] for one in kept):
        sys.exit("a release with the same tag name already exists: " + tag)
    cut = os.environ["CUT"] == "1"
    kept.append({"id": 100 + len(kept), "tag_name": tag, "draft": cut, "files": files[:1] if cut else files})
open(place, "w").write(json.dumps(kept))
sys.exit("the machine is lost" if cut else 0)
"""


@unittest.skipUnless(shutil.which("jq"), "jq is not installed")
class PublicationTests(unittest.TestCase):
    """The job that publishes, started again after it was cut (scripts/ci_job_retry.py)."""

    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        workflow = yaml.safe_load((ROOT / ".github/workflows/rattle-toolchain.yml").read_text())
        [self.step] = [
            step for job in workflow["jobs"].values() for step in job["steps"] if step.get("name") == "Publish the prerelease"
        ]
        (self.folder / "release").mkdir()
        for name in ("SHA256SUMS", "rattle"):
            (self.folder / "release" / name).write_text("x\n")
        gh = self.folder / "gh"
        gh.write_text(f"#!{sys.executable}\n{RELEASES}")
        gh.chmod(0o755)
        (self.folder / "scripts").symlink_to(SCRIPTS)

    def publish(self, *before, cut=False, at="nowhere", says=""):
        """The exit code of the step, and the releases after it. `at`: the first words of the call that fails, with what
        gh `says` then."""
        place = self.folder / "kept.json"
        if before:
            place.write_text(json.dumps(before))
        env = {
            "AT": at, "SAYS": says,
            "PATH": f"{self.folder}:{os.environ['PATH']}", "PLACE": str(place), "CUT": str(int(cut)), "GH_TOKEN": "t",
            "GITHUB_REPOSITORY": "owner/server", "GITHUB_SHA": COMMIT, "GITHUB_RUN_ID": "1", "TAG": "rattle-aaa",
            "GITHUB_STEP_SUMMARY": str(self.folder / "summary"),
        }  # fmt: skip
        # How GitHub starts a step of bash.
        # source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idstepsshell
        command = ["bash", "-e", "-c", self.step["run"]]
        done = subprocess.run(command, cwd=self.folder, env=env, capture_output=True, text=True)
        self.said = SILENCE in done.stderr.splitlines()
        return done.returncode, json.loads(place.read_text())

    def test_a_publication_that_was_cut_leaves_one_release_once_it_runs_again(self):
        others = (
            {"id": 1, "tag_name": "rattle-bbb", "draft": True},
            {"id": 2, "tag_name": "v1.0.0", "draft": False},
        )
        code, kept = self.publish(*others, cut=True)
        self.assertEqual((code, [one["draft"] for one in kept]), (1, [True, False, True]))
        code, kept = self.publish()
        self.assertEqual((code, kept[:2]), (0, list(others)))
        [made] = kept[2:]
        self.assertEqual((made["tag_name"], made["draft"]), ("rattle-aaa", False))
        self.assertEqual(made["files"], ["release/SHA256SUMS", "release/rattle"])

    def test_a_release_that_is_public_is_not_touched(self):
        """An attempt whose answer was lost made it, or somebody else did. A person looks at which."""
        public = {"id": 1, "tag_name": "rattle-aaa", "draft": False}
        self.assertEqual((self.publish(public), self.said), ((1, [public]), False))

    def test_a_call_that_got_no_answer_starts_the_job_again_and_one_that_was_refused_does_not(self):
        draft = {"id": 1, "tag_name": "rattle-aaa", "draft": True}
        list_them = "api repos/owner/server/releases?per_page=100 --paginate"
        cut = 'Post "https://uploads.github.com/": unexpected EOF'
        for at, left in ((list_them, [draft]), ("api --method DELETE", [draft]), ("release create rattle-aaa", [])):
            for says, silent in (*zip(SAID["gh"], (True, False)), (cut, True)):
                with self.subTest(at, says=says):
                    self.assertEqual((self.publish(draft, at=at, says=says), self.said), ((1, left), silent))
                    # The next attempt makes the one release, whatever the first one did before.
                    code, kept = self.publish()
                    self.assertEqual((code, [one["draft"] for one in kept]), (0, [False]))


if __name__ == "__main__":
    unittest.main()

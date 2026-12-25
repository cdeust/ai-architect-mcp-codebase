"""A draft release is published once each of its assets is whole, comes from this workflow, and belongs to a release.

`gh` is played by a program that keeps each call and serves the assets from a folder.
"""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from silence_played import SAID, SILENCE  # noqa: E402

VERSION = json.loads((ROOT / ".claude-plugin/plugin.json").read_text())["version"]
REPOSITORY = "cdeust/ai-architect-mcp-codebase"
TARBALLS = [
    f"ai-architect-mcp-codebase-{platform}.tar.gz"
    for platform in ("macos-aarch64", "linux-x86_64", "linux-aarch64", "windows-x86_64")
]
OTHERS = ["ai-architect-mcp-codebase.mcpb", "ai-architect-mcp-codebase.cdx.json", "mcp-contract.json"]
GH = """#!/usr/bin/env python3
import json, os, shutil, sys
from pathlib import Path
said, release = sys.argv[1:], Path(os.environ["RELEASE"])
with open(os.environ["CALLS"], "a") as calls:
    calls.write(json.dumps(said) + "\\n")
if " ".join(said).startswith(os.environ.get("FAILS", " ")):
    sys.exit(os.environ["SAYS"])
if said[:2] == ["release", "download"]:
    for name in (after for word, after in zip(said, said[1:]) if word == "--pattern"):
        if not (release / name).is_file():
            sys.exit("no assets match the file pattern")
        shutil.copy(release / name, name)
elif said[:2] == ["release", "view"]:
    print(*sorted((path.name for path in release.iterdir()), reverse=True), sep="\\n")
elif said[2] == os.environ.get("FORGED"):
    sys.exit("no attestation")
"""


class Release(unittest.TestCase):
    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.release, self.checkout = self.folder / "release", self.folder / "checkout"
        for made in (self.release, self.checkout / ".claude-plugin", self.folder / "bin"):
            made.mkdir(parents=True)
        (self.checkout / "scripts").symlink_to(ROOT / "scripts")
        (self.checkout / ".claude-plugin/plugin.json").write_text(json.dumps({"version": VERSION}))
        gh = self.folder / "bin/gh"
        gh.write_text(GH)
        gh.chmod(0o755)
        self.sums = {}
        for name in (*TARBALLS, *OTHERS):
            (self.release / name).write_text(f"the bytes of {name}\n")
            self.sums[name] = hashlib.sha256((self.release / name).read_bytes()).hexdigest()
            (self.release / f"{name}.sha256").write_text(f"{self.sums[name]}  {name}\n")
            (self.release / f"{name}.sigstore.json").write_text("{}\n")

    def start(self, script, tag=f"v{VERSION}", **env):
        output, calls = self.folder / "output", self.folder / "calls"
        output.write_text("")
        calls.write_text("")
        given = {"PATH": f"{self.folder / 'bin'}:{os.environ['PATH']}", "RELEASE": str(self.release), "TAG": tag}
        given |= {"CALLS": str(calls), "GITHUB_OUTPUT": str(output), "REPOSITORY": REPOSITORY, **env}
        done = subprocess.run(["bash", script], cwd=self.checkout, env=given, capture_output=True, text=True)
        return done, output.read_text(), [json.loads(line) for line in calls.read_text().splitlines()]


class VerifyTests(Release):
    def verify(self, **env):
        return self.start("scripts/verify_staged_release.sh", **env)

    def refused(self, says="", **env):
        done, output, calls = self.verify(**env)
        self.assertNotEqual(done.returncode, 0, done.stdout)
        self.assertEqual(output, "")
        self.assertIn(says, done.stdout + done.stderr)
        return calls

    def test_a_whole_release_gives_its_checksums_and_its_inventory(self):
        done, output, calls = self.verify()
        self.assertEqual(done.returncode, 0, done.stderr)
        said = dict(line.split("=", 1) for line in output.splitlines())
        self.assertEqual(json.loads(said["checksums"]), self.sums)
        # `sort` compares bytes here: this gives it no locale.
        inventory = "".join(f"{name}\n" for name in sorted(os.listdir(self.release)))
        self.assertEqual(said["inventory_sha"], hashlib.sha256(inventory.encode()).hexdigest())
        signed = ["--signer-workflow", f"{REPOSITORY}/.github/workflows/release.yml"]
        signed += ["--source-ref", f"refs/tags/v{VERSION}"]
        asked = [call for call in calls if call[0] == "attestation"]
        self.assertEqual(
            asked,
            [
                ["attestation", "verify", name, "--repo", REPOSITORY, *signed, "--bundle", f"{name}.sigstore.json"]
                for name in (*TARBALLS, *OTHERS)
            ],
        )

    def test_an_asset_that_is_not_whole_or_not_there_is_refused(self):
        for name in (TARBALLS[3], OTHERS[1]):
            whole = (self.release / name).read_text()
            (self.release / name).write_text("other bytes\n")
            with self.subTest(changed=name):
                self.refused(f"{name}: FAILED")
            (self.release / name).write_text(whole)
            for end in ("", ".sha256", ".sigstore.json"):
                taken = (self.release / f"{name}{end}").rename(self.folder / "taken")
                with self.subTest(absent=f"{name}{end}"):
                    self.refused("no assets match")
                taken.rename(self.release / f"{name}{end}")

    def test_an_asset_that_this_workflow_did_not_build_is_refused(self):
        for name in (TARBALLS[0], OTHERS[2]):
            with self.subTest(name):
                self.refused("no attestation", FORGED=name)

    def test_an_asset_that_no_release_has_is_refused(self):
        (self.release / "extra.zip").write_text("\n")
        self.refused()

    def test_a_question_that_got_no_answer_is_told_from_one_that_was_refused(self):
        """And the check of an attestation judges what came: whatever it says is a refusal."""
        silence, refusal = SAID["gh"]
        for call, asks in (("release download", True), ("release view", True), ("attestation verify", False)):
            for says, silent in ((silence, asks), (refusal, False)):
                with self.subTest(call, says=says):
                    done = self.verify(FAILS=call, SAYS=says)[0]
                    self.assertNotEqual(done.returncode, 0)
                    self.assertIn(says, done.stderr)
                    self.assertIs(SILENCE in done.stderr.splitlines(), silent)

    def test_nothing_is_asked_of_a_release_whose_tag_is_of_another_version(self):
        self.assertEqual(self.refused("tag v0.0.0 does not match plugin version", tag="v0.0.0"), [])


class TagTests(Release):
    def test_a_tag_is_the_version_or_a_candidate_of_it(self):
        for tag, code in (
            (f"v{VERSION}", 0), (f"v{VERSION}-rc1", 0), (f"v{VERSION}-rc12", 0), (f"v{VERSION}-rc", 1),
            (VERSION, 1), (f"v{VERSION}.1", 1), ("v0.0.0-rc1", 1), (f"v{VERSION}-rc1x", 1), ("", 1),
        ):  # fmt: skip
            with self.subTest(tag):
                done = self.start("scripts/check_release_tag.sh", tag=tag)[0]
                self.assertEqual(done.returncode, code)
                said = f"tag {tag} does not match plugin version {VERSION}\n" if code else ""
                self.assertEqual((done.stdout, done.stderr), ("", said))

    def test_a_version_that_is_no_stable_one_is_refused(self):
        (self.checkout / ".claude-plugin/plugin.json").write_text('{"version": "1.2.3-beta"}')
        done = self.start("scripts/check_release_tag.sh", tag="v1.2.3-beta")[0]
        self.assertEqual((done.returncode, done.stderr), (1, "plugin version 1.2.3-beta is not stable SemVer\n"))


class WorkflowTests(unittest.TestCase):
    def test_a_release_is_created_and_published_only_after_them(self):
        jobs = yaml.safe_load((ROOT / ".github/workflows/release.yml").read_text())["jobs"]
        creating = jobs["create_release"]["steps"]
        asked = [step.get("run") for step in creating].index("bash scripts/check_release_tag.sh")
        made = [step.get("uses", "").startswith("softprops/action-gh-release@") for step in creating].index(True)
        self.assertLess(asked, made)
        staged = jobs["verify_staged_assets"]
        verify = staged["steps"][-1]
        self.assertEqual((verify["id"], verify["run"]), ("verify", "bash scripts/verify_staged_release.sh"))
        self.assertEqual({*verify["env"]}, {"GH_TOKEN", "TAG", "REPOSITORY"})
        self.assertEqual({*staged["outputs"]}, {"checksums", "inventory_sha"})
        self.assertEqual(jobs["publish_verified_release"]["needs"], "verify_staged_assets")


if __name__ == "__main__":
    unittest.main()

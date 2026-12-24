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


# The releases of a repository, as the calls of the API that publish make them. A draft has no tag in git, so a second
# one of the same name can be made. The call that begins with AT fails with SAYS, after GitHub did it when its answer is
# LOST.
# source: https://docs.github.com/en/rest/releases/releases and .../assets; an asset of a name that is there is refused
# with 422
RELEASES = """import hashlib, json, os, subprocess, sys
place, args = os.environ["PLACE"], sys.argv[1:]
kept, all_of_them = json.loads(open(place).read()), "repos/owner/server/releases"
fails = " ".join(args).startswith(os.environ["AT"])
if fails and os.environ["LOST"] == "0":
    sys.exit(os.environ["SAYS"])
assert args.pop(0) == "api", args
method = args.pop(0) and args.pop(0) if args[0] == "--method" else "GET"
path, given = args.pop(0), {}
while args:
    option = args.pop(0)
    value = None if option in ("--silent", "--paginate") else args.pop(0)
    if option in ("-f", "-F"):
        name, _, text = value.partition("=")
        given[name] = {"true": True, "false": False}[text] if option == "-F" else text
    else:
        given[option] = value
fields = {key: value for key, value in given.items() if key[0] != "-"}
of = {f"{all_of_them}/{one['id']}": one for one in kept}
if (method, path) == ("GET", f"{all_of_them}?per_page=100"):
    assert "--paginate" in given
    answer = kept
elif (method, path) == ("POST", all_of_them):
    identity = 1 + max([99, *(one["id"] for one in kept)])
    answer = {"id": identity, "assets": [], **fields}
    kept.append(answer)
elif method == "POST":
    held = of[path.partition("https://uploads.github.com/")[2].partition("/assets?name=")[0]]
    name, content = path.partition("?name=")[2], open(given["--input"], "rb").read()
    if name in [one["name"] for one in held["assets"]]:
        sys.exit("gh: Validation Failed (HTTP 422)")
    answer = {"name": name, "digest": "sha256:" + hashlib.sha256(content).hexdigest()}
    held["assets"].append(answer)
elif method == "DELETE":
    kept.remove(of[path])
elif method == "PATCH":
    of[path].update(fields)
else:
    answer = of[path]
open(place, "w").write(json.dumps(kept))
if fails:
    sys.exit(os.environ["SAYS"])
if "--jq" in given:
    sys.exit(subprocess.run(["jq", "-r", given["--jq"]], input=json.dumps(answer), text=True).returncode)
"""


@unittest.skipUnless(shutil.which("jq"), "jq is not installed")
class PublicationTests(unittest.TestCase):
    """The job that publishes, started again after it was cut (scripts/ci_job_retry.py)."""

    ALL = "repos/owner/server/releases"
    NAMES = ["LICENSE", "SHA256SUMS", "rattle"]
    # Each call that changes something, by its first words.
    CREATE, UPLOAD, PUBLISH = (
        f"api --method POST {ALL} ",
        f"api --method POST https://uploads.github.com/{ALL}/100/assets?name=SHA256SUMS ",
        f"api --method PATCH {ALL}/100 ",
    )

    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        workflow = yaml.safe_load((ROOT / ".github/workflows/rattle-toolchain.yml").read_text())
        steps = workflow["jobs"]["publish"]["steps"]
        [self.step] = [step for step in steps if step.get("name") == "Publish the prerelease"]
        (self.folder / "release").mkdir()
        for name in self.NAMES:
            (self.folder / "release" / name).write_text(f"{name}\n")
        gh = self.folder / "gh"
        gh.write_text(f"#!{sys.executable}\n{RELEASES}")
        gh.chmod(0o755)
        (self.folder / "scripts").symlink_to(SCRIPTS)
        self.place = self.folder / "kept.json"
        self.place.write_text("[]")

    def publish(self, *before, at="nowhere", says="", lost=False):
        """The exit code of the step, and the releases after it. `before`: the releases that there are, in place of
        those of the attempt before."""
        if before:
            self.place.write_text(json.dumps(before))
        env = {
            "AT": at, "SAYS": says, "LOST": str(int(lost)), "PLACE": str(self.place), "GH_TOKEN": "t",
            "PATH": f"{self.folder}:{os.environ['PATH']}", "GITHUB_REPOSITORY": "owner/server", "GITHUB_SHA": COMMIT,
            "GITHUB_RUN_ID": "1", "TAG": "rattle-toolchain-aaa", "GITHUB_STEP_SUMMARY": str(self.folder / "summary"),
        }  # fmt: skip
        # How GitHub starts a step of bash.
        # source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idstepsshell
        command = ["bash", "-e", "-c", self.step["run"]]
        done = subprocess.run(command, cwd=self.folder, env=env, capture_output=True, text=True)
        self.said, self.why = SILENCE in done.stderr.splitlines(), done.stderr
        return done.returncode, json.loads(self.place.read_text())

    def one(self, kept, *others):
        """That beside the others there is one release, whole and public."""
        self.assertEqual(kept[: len(others)], list(others))
        [made] = kept[len(others) :]
        self.assertEqual([one["name"] for one in made["assets"]], self.NAMES)
        self.assertEqual(
            {key: value for key, value in made.items() if key not in ("id", "assets", "body")},
            {"tag_name": "rattle-toolchain-aaa", "target_commitish": COMMIT, "draft": False, "prerelease": True}
            | {"name": "Rattle compiler aaa", "make_latest": "false"},
        )

    def test_it_makes_one_release_and_leaves_the_others(self):
        others = (
            {"id": 1, "tag_name": "rattle-toolchain-bbb", "draft": True, "assets": []},
            {"id": 2, "tag_name": "v1.0.0", "draft": False, "assets": []},
        )
        code, kept = self.publish(*others)
        self.assertEqual((code, self.said), (0, False), self.why)
        self.one(kept, *others)
        self.assertEqual((self.folder / "summary").read_text(), "SHA256SUMS\n")

    def test_a_call_that_got_no_answer_starts_the_job_again_and_one_that_was_refused_does_not(self):
        """GitHub did what was asked, or did not: the next attempt makes the one release in both cases."""
        assets = [{"name": "rattle", "digest": "x"}]
        draft = {"id": 7, "tag_name": "rattle-toolchain-aaa", "draft": True, "assets": assets}
        silence, refusal = SAID["gh"]
        first = (f"api {self.ALL}?per_page=100", f"api --method DELETE {self.ALL}/7")
        for at in (*first, self.CREATE, self.UPLOAD, self.PUBLISH):
            cut = 'Post "https://uploads.github.com/": unexpected EOF'
            for says, lost, silent in ((silence, False, True), (cut, True, True), (refusal, False, False)):
                # The number that the call names is that of a release made beside no other.
                before = [draft] if "DELETE" in at else [{**draft, "id": 99}]
                with self.subTest(at, says=says, lost=lost):
                    code, _ = self.publish(*before, at=at, says=says, lost=lost)
                    self.assertEqual((code, self.said), (1, silent), self.why)
                    self.assertIn(says, self.why)
                    code, kept = self.publish()
                    self.assertEqual((code, self.said), (0, False), self.why)
                    self.one(kept)

    def test_a_release_that_is_public_is_not_changed(self):
        """With these files an attempt made it whose last answer was lost: the job is done. With others a person
        looks."""
        code, kept = self.publish(at=self.PUBLISH, says="gh: HTTP 502", lost=True)
        self.assertEqual((code, self.said, kept[0]["draft"]), (1, True, False), self.why)
        self.assertEqual((self.publish(), self.said), ((0, kept), False), self.why)
        [made] = kept
        for assets in ([], made["assets"][:-1], [{**one, "digest": "sha256:0"} for one in made["assets"]]):
            other = {**made, "assets": assets}
            with self.subTest(len(assets)):
                self.assertEqual((self.publish(other), self.said), ((1, [other]), False))
                self.assertIn("is public with other files", self.why)

    def test_no_step_of_the_leg_asks_for_an_artifact(self):
        """The steps of an action are one step for GitHub, and that one builds: a silence in it would wait for a person
        (scripts/ci_job_retry.py, asking_steps). The jobs hand the state over by themselves."""
        leg = yaml.safe_load((ROOT / ".github/actions/rattle-leg/action.yml").read_text())
        self.assertEqual([step["uses"] for step in leg["runs"]["steps"] if "uses" in step], [])
        jobs = yaml.safe_load((ROOT / ".github/workflows/rattle-toolchain.yml").read_text())["jobs"]
        made, resumed = {}, {}
        for name in ("first", "second"):
            steps = jobs[name]["steps"]
            [at] = [index for index, step in enumerate(steps) if step.get("uses") == "./.github/actions/rattle-leg"]
            resumed[name] = steps[at]["with"].get("resume", leg["inputs"]["resume"]["default"])
            made[name] = [
                (step["uses"].partition("@")[0], step["with"]["name"], step["with"].get("path"))
                for step in (steps[at - 1], steps[at + 1])
                if "artifact" in step.get("uses", "")
            ]
        send, take = "actions/upload-artifact", "actions/download-artifact"
        state = "state.tar.zst"
        self.assertEqual(resumed, {"first": "false", "second": "true"})
        self.assertEqual(made["first"], [(send, "rattle-state-1", state)])
        self.assertEqual(made["second"], [(take, "rattle-state-1", None), (send, "rattle-state-2", state)])


if __name__ == "__main__":
    unittest.main()

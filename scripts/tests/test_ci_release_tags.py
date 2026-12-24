"""The tag of a release goes on the commit that was tested, and the program that puts it there is the one of the
workflow. The two steps of the job `tag` run here as the workflows have them, against a server of git."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
PROGRAM = "scripts/ci_release_tags.py"
OWN = (ROOT / PROGRAM).read_text()
OTHER = 'raise SystemExit("the program of the tested commit ran beside the key")\n'
WORKFLOWS = ("pipeline.yml", "pipeline-post-merge.yml")
WHO = {f"GIT_{role}_{what}": "t@t" for role in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")}


def steps(workflow):
    job = yaml.safe_load((ROOT / ".github/workflows" / workflow).read_text())["jobs"]["tag"]
    return {step["name"]: step for step in job["steps"]}


class TagJob(unittest.TestCase):
    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.temp, self.origin = self.folder / "temp", self.folder / "origin"
        self.temp.mkdir()
        (self.folder / "bin").mkdir()
        gh = self.folder / "bin/gh"
        gh.write_text("#!/bin/sh\necho 'github.com ssh-ed25519 AAAA'\n")
        gh.chmod(0o755)
        # The step asks GitHub by its address over SSH: git takes the folder in its place.
        config = self.folder / "gitconfig"
        config.write_text(f'[url "file://{self.origin}"]\n\tinsteadOf = git@github.com:owner/name.git\n')
        self.env = {"PATH": f"{gh.parent}:{os.environ['PATH']}", "HOME": str(self.folder), "GIT_CONFIG_NOSYSTEM": "1"}
        self.env |= {"GIT_CONFIG_GLOBAL": str(config), "GITHUB_REPOSITORY": "owner/name", "RUNNER_TEMP": str(self.temp)}
        self.env |= {"GITHUB_ENV": str(self.folder / "env"), "GITHUB_STEP_SUMMARY": str(self.folder / "summary"), **WHO}
        subprocess.run(["git", "init", "--quiet", "-b", "main", self.origin], env=self.env, check=True)
        self.git("config", "uploadpack.allowAnySHA1InWant", "true")
        self.workflow = self.commit(OWN)
        self.tested = self.commit(OTHER)

    def git(self, *args):
        done = subprocess.run(["git", *args], cwd=self.origin, env=self.env, capture_output=True, text=True, check=True)
        return done.stdout.strip()

    def commit(self, program):
        path = self.origin / PROGRAM
        path.parent.mkdir(exist_ok=True)
        path.write_text(program)
        self.git("add", PROGRAM)
        self.git("commit", "--quiet", "--allow-empty", "-m", "c")
        return self.git("rev-parse", "HEAD")

    def start(self, workflow, name, folder, **env):
        step = steps(workflow)[name]
        self.assertLessEqual({*env}, {*step["env"]})
        command = ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step["run"]]
        return subprocess.run(command, cwd=folder, env=self.env | env, capture_output=True, text=True)

    def tag(self, workflow, tags, of=None, tested=None):
        """What the job does for these tags, with the workflow of one commit and another that was tested."""
        subprocess.run(["rm", "-rf", self.temp / "release-repo"], check=True)
        (self.folder / "summary").write_text("")
        of, tested = of or self.workflow, tested or self.tested
        fetch = "Fetch the tested commit into a bare repository"
        given = {"SSH_KEY": "k", "TESTED_SHA": tested, "WORKFLOW_SHA": of, "GH_TOKEN": "t"}
        fetched = self.start(workflow, fetch, self.folder, **given)
        self.assertEqual(fetched.returncode, 0, fetched.stderr)
        publish = "Publish declared package tags"
        given = {"RELEASE_TAGS": json.dumps(tags), "TESTED_SHA": tested}
        done = self.start(workflow, publish, self.temp / "release-repo", **given)
        return done, (self.folder / "summary").read_text()

    def tagged(self):
        said = self.git("for-each-ref", "--format=%(refname:short) %(*objectname)%(contents:subject)", "refs/tags")
        return dict(line.split(" ", 1) for line in said.splitlines())

    def test_the_tested_commit_is_tagged_by_the_program_of_the_workflow(self):
        for number, workflow in enumerate(WORKFLOWS):
            with self.subTest(workflow):
                tag = f"v1.0.{number}"
                done, summary = self.tag(workflow, [tag])
                self.assertEqual((done.returncode, done.stderr), (0, ""))
                self.assertEqual(self.tagged()[tag], f"{self.tested}Release {tag}")
                self.assertEqual(summary, f"Published {tag} at {self.tested}\n")
                # What the two are told apart by: the other program does not publish.
                done, _ = self.tag(workflow, ["v9"], of=self.tested)
                self.assertEqual((done.returncode, "v9" in self.tagged()), (1, False))
                self.assertIn("the program of the tested commit ran", done.stderr)

    def test_one_commit_can_be_both(self):
        # A push to main: the run is of the commit that it tests.
        done, _ = self.tag("pipeline.yml", ["v2.0.0"], of=self.workflow, tested=self.workflow)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.tagged(), {"v2.0.0": f"{self.workflow}Release v2.0.0"})

    def test_a_tag_that_is_there_keeps_its_commit(self):
        self.tag("pipeline.yml", ["a-v1"], tested=self.workflow)
        done, summary = self.tag("pipeline.yml", ["a-v1", "b-v1"])
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.tagged(), {"a-v1": f"{self.workflow}Release a-v1", "b-v1": f"{self.tested}Release b-v1"})
        self.assertEqual(summary, f"Published b-v1 at {self.tested}\nExisting a-v1: target preserved\n")

    def test_tags_that_git_or_the_plan_cannot_hold_publish_nothing(self):
        for tags in ([], ["a b"], ["v1", "v1"], ["v1", "v1/x"], [""], [1], "v1"):
            with self.subTest(tags):
                done, summary = self.tag("pipeline.yml", tags)
                self.assertEqual((done.returncode, summary, self.tagged()), (1, "", {}))

    def test_the_program_is_named_by_the_commit_of_the_workflow(self):
        for workflow in WORKFLOWS:
            step = steps(workflow)["Fetch the tested commit into a bare repository"]
            self.assertEqual(step["env"]["WORKFLOW_SHA"], "${{ github.workflow_sha }}")


if __name__ == "__main__":
    unittest.main()

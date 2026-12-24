"""The run after a merge tests the merge, which it takes from the history of main (scripts/ci_merged_commit.sh)."""

import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from private_server import TOKEN, gh, private  # noqa: E402
from silence_played import put_beside  # noqa: E402

SCRIPT = ROOT / "scripts/ci_merged_commit.sh"
CORPORA = "source scripts/lib/pinned-corpora.sh && pinned_corpora"
WORKFLOWS = ROOT / ".github/workflows"


def git(folder, *arguments):
    said = ("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false")
    done = subprocess.run(["git", "-C", folder, *said, *arguments], check=True, capture_output=True, text=True)
    return done.stdout.strip()


class MergedCommitTests(unittest.TestCase):
    """GitHub gives the run the commit that main had before the merge. Its checkout holds that one alone."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.origin, self.checkout = Path(folder.name) / "origin", Path(folder.name) / "checkout"
        git(folder.name, "init", "--quiet", "--initial-branch=main", str(self.origin))
        self.first, self.before = self.commit("first"), self.commit("before", SCRIPT.read_text(encoding="utf-8"))
        # As actions/checkout leaves it: the commit of the run, without its history.
        origin = self.origin.as_uri()
        git(folder.name, "clone", "--quiet", "--depth=1", "--branch=main", origin, str(self.checkout))
        git(self.origin, "checkout", "--quiet", "-b", "other")
        self.other = self.commit("other")
        git(self.origin, "checkout", "--quiet", "main")
        self.merged = self.commit("merged")

    def commit(self, text, script="echo another\n" * 200):
        """The commits to take have another script, as when the merge changes it."""
        (self.origin / "file").write_text(text)
        (self.origin / "scripts").mkdir(exist_ok=True)
        (self.origin / "scripts" / SCRIPT.name).write_text(script)
        put_beside(self.origin / "scripts")
        git(self.origin, "add", ".")
        git(self.origin, "commit", "--quiet", "--message", text)
        return git(self.origin, "rev-parse", "HEAD")

    def take(self, merge, **more):
        script = self.checkout / "scripts" / SCRIPT.name
        environment = {"PATH": "/usr/bin:/bin", "MERGE": merge, **more}
        done = subprocess.run(["bash", script], cwd=self.checkout, env=environment, capture_output=True, text=True)
        return done, git(self.checkout, "rev-parse", "HEAD")

    def test_the_merge_is_taken_from_main(self):
        done, head = self.take(self.merged)
        self.assertEqual((done.returncode, done.stdout, head), (0, "", self.merged), done.stderr)
        self.assertEqual((self.checkout / "file").read_text(), "merged")

    def test_an_older_commit_of_main_is_taken_too(self):
        done, head = self.take(self.first)
        self.assertEqual((done.returncode, head), (0, self.first), done.stderr)

    def test_a_private_repository_gives_it_to_the_token_of_the_step(self):
        helper = gh(self.origin.parent / "bin")
        with private(self.origin.parent) as (address, told):
            git(self.checkout, "remote", "set-url", "origin", f"{address}/origin/.git")
            given = {"PATH": f"{helper}:/usr/bin:/bin", "GIT_TERMINAL_PROMPT": "0"}
            refused, head = self.take(self.merged, **given, GH_TOKEN="another")
            self.assertEqual((refused.returncode != 0, head), (True, self.before))
            before = (self.checkout / ".git/config").read_text()
            done, head = self.take(self.merged, **given, GH_TOKEN=TOKEN)
            self.assertEqual((done.returncode, done.stdout, head), (0, "", self.merged), done.stderr)
        # The server asks for it first. Nothing that a later step could read has it.
        self.assertIsNone(told[0])
        self.assertEqual((self.checkout / ".git/config").read_text(), before)

    def test_a_commit_of_another_branch_is_not(self):
        done, head = self.take(self.other)
        self.assertEqual((done.returncode != 0, head), (True, self.before))

    def test_what_names_no_commit_is_refused(self):
        for named in ("", "main", "origin/other", self.merged[:12], f"{self.merged} --force"):
            with self.subTest(named):
                done, head = self.take(named)
                self.assertEqual((done.returncode, head), (1, self.before))


class PinnedCorporaTests(unittest.TestCase):
    """The run of a pull request has one commit, and its tests read another one of this repository."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        origin, self.checkout = self.folder / "origin", self.folder / "checkout"
        git(folder.name, "init", "--quiet", "--initial-branch=main", str(origin))
        self.pinned = self.commit(origin, "pinned")
        self.commit(origin, f'git_rev = "{self.pinned}"')
        git(folder.name, "clone", "--quiet", "--depth=1", origin.as_uri(), str(self.checkout))

    def commit(self, origin, text):
        corpus = origin / "benches/corpora/one/corpus.toml"
        corpus.parent.mkdir(parents=True, exist_ok=True)
        corpus.write_text(text + "\n")
        (origin / "scripts/lib").mkdir(parents=True, exist_ok=True)
        (origin / "scripts/lib/pinned-corpora.sh").write_text((ROOT / "scripts/lib/pinned-corpora.sh").read_text())
        put_beside(origin / "scripts")
        git(origin, "add", ".")
        git(origin, "commit", "--quiet", "--message", text)
        return git(origin, "rev-parse", "HEAD")

    def take(self, **more):
        environment = {"PATH": f"{self.folder}/bin:/usr/bin:/bin", "GIT_TERMINAL_PROMPT": "0", **more}
        command = ["bash", "-e", "-c", CORPORA]
        return subprocess.run(command, cwd=self.checkout, env=environment, capture_output=True, text=True)

    def test_a_private_repository_gives_them_to_the_token_of_the_step_alone(self):
        gh(self.folder / "bin")
        with private(self.folder) as (address, told):
            git(self.checkout, "remote", "set-url", "origin", f"{address}/origin/.git")
            self.assertNotEqual(self.take().returncode, 0)
            before = (self.checkout / ".git/config").read_text()
            done = self.take(GH_TOKEN=TOKEN)
            self.assertEqual((done.returncode, done.stdout), (0, ""), done.stderr)
            asked = len(told)
            # The tests, which come next, have no token and need none.
            self.assertEqual((self.take().returncode, len(told)), (0, asked))
        self.assertEqual(git(self.checkout, "show", f"{self.pinned}:benches/corpora/one/corpus.toml"), "pinned")
        self.assertEqual((self.checkout / ".git/config").read_text(), before)

    def test_each_job_that_reads_them_takes_them_first(self):
        """The run after a merge has the whole history of main, where they are."""
        reads = ("$CI_COMMAND run $SHARD", "$CI_COMMAND")
        found = {}
        jobs = yaml.safe_load((WORKFLOWS / "pipeline.yml").read_text(encoding="utf-8"))["jobs"]
        for name, job in jobs.items():
            steps = job.get("steps", [])
            taking = [place for place, step in enumerate(steps) if "pinned" in step.get("run", "")]
            if taking:
                [place] = taking
                self.assertEqual(steps[place]["run"], CORPORA)
                self.assertEqual(steps[place]["env"], {"GH_TOKEN": "${{ github.token }}"})
                found[name] = steps[place + 1]
        self.assertEqual(sorted(found), ["e2e", "unit-suite"])
        for name, step in found.items():
            with self.subTest(name):
                self.assertIn(step["run"], [f'bash -eo pipefail -c "{command}"' for command in reads])
                self.assertNotIn("GH_TOKEN", step["env"])


class NoJobIsToldWhatToTestTests(unittest.TestCase):
    """What a checkout takes is the commit of the run, or main. A job that got a commit from another job, or from its
    caller, would run whatever that one names (ADR-0062, point 21)."""

    ALLOWED = ("${{ github.sha }}", "refs/heads/main")
    # The release is made of a tag, which `Resolve the tag` reads and checks.
    TAGGED = {"release.yml": 1}

    def test_each_checkout_takes_the_commit_of_the_run_or_main(self):
        for workflow in sorted(WORKFLOWS.glob("*.yml")):
            named = re.findall(r"^ +ref: (.+)$", workflow.read_text(encoding="utf-8"), re.MULTILINE)
            others = [ref for ref in named if ref not in self.ALLOWED]
            with self.subTest(workflow.name):
                self.assertEqual(len(others), self.TAGGED.get(workflow.name, 0), others)

    def test_each_job_that_takes_a_merge_has_the_token_in_that_step_alone(self):
        jobs = yaml.safe_load((WORKFLOWS / "pipeline-post-merge.yml").read_text(encoding="utf-8"))["jobs"]
        taking = "bash scripts/ci_merged_commit.sh"
        steps_of = {name: job.get("steps", []) for name, job in jobs.items()}
        takes = {name: [step for step in steps if step.get("run") == taking] for name, steps in steps_of.items()}
        self.assertGreater(len([name for name, steps in takes.items() if steps]), 5)
        for name, steps in takes.items():
            for step in steps:
                with self.subTest(name):
                    self.assertEqual(step["env"]["GH_TOKEN"], "${{ github.token }}")
                    self.assertEqual(set(step["env"]), {"MERGE", "GH_TOKEN"})
                    self.assertNotIn("GH_TOKEN", jobs[name].get("env", {}))

    def test_no_command_of_the_repository_is_given_a_token(self):
        """Neither by its step, nor by its job or the whole workflow, in any workflow that runs one. What they may be
        given is listed: a token has more spellings than a list of the refused ones would know."""
        may_be_given = re.compile(r"needs\.[\w-]+\.outputs\.[\w-]+|matrix\.[\w-]+|env\.CI_WORK")
        running = set()
        for path in WORKFLOWS.glob("*.yml"):
            flow = yaml.safe_load(path.read_text(encoding="utf-8"))
            for name, job in flow["jobs"].items():
                for step in job.get("steps", ()):
                    if "CI_COMMAND" not in step.get("env", {}):
                        continue
                    running.add(path.name)
                    asked = re.findall(r"\$\{\{\s*(.*?)\s*\}\}", str([flow.get("env"), job.get("env"), step]))
                    with self.subTest(path.name, job=name):
                        self.assertEqual([one for one in asked if not may_be_given.fullmatch(one)], [])
        self.assertGreaterEqual(running, {"pipeline.yml", "pipeline-post-merge.yml"})

    def test_no_other_program_merges_a_pull_request(self):
        """The merge of a job starts no run of main. The resolver tests what it merges, and takes for its own the merge
        that a job made while it ran (ADR-0062, point 15)."""
        asks = re.compile(
            r"pulls/.*/merge\b|\bgh pr\b.*\bmerge\b|\bpulls\.merge\b|auto-?merge|(merge|enqueue)PullRequest|merge_method"
            r"|/merges\b",
            re.IGNORECASE,
        )
        for spelling in (
            'gh api --method PUT "repos/$GITHUB_REPOSITORY/pulls/$PR/merge"', "gh api -X PUT repos/a/b/pulls/7/merge",
            'f"/repos/{repository}/pulls/{number}/merge"', "gh pr merge 7 --squash", "gh pr -R a/b merge 7", "merge_method",
            "github.rest.pulls.merge({", "mutation { mergePullRequest(", "enablePullRequestAutoMerge", "enqueuePullRequest",
            "gh api -X POST repos/a/b/merges",
        ):  # fmt: skip
            self.assertRegex(spelling, asks)
        files = [*(ROOT / ".github").rglob("*"), *(ROOT / "scripts").glob("*"), *(ROOT / "scripts/lib").glob("*")]
        merging = [
            path.relative_to(ROOT).as_posix() for path in files
            if path.is_file() and path.suffix in (".yml", ".yaml", ".py", ".sh", ".mjs", ".js")
            and any(asks.search(line.split("#")[0]) for line in path.read_text(encoding="utf-8").splitlines())
        ]  # fmt: skip
        self.assertEqual(merging, ["scripts/ci_resolver.py"])

    def test_no_checkout_keeps_the_token_of_its_job(self):
        """By default it writes the token in a file that git reads, where every later program of the job can read it: one
        that the pull request wrote, or the build script of a dependency in a job that writes a release.
        source: the log of job 159283975870, `persist-credentials: true`"""
        found = 0
        for path in WORKFLOWS.glob("*.yml"):
            for name, job in yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"].items():
                for step in job.get("steps", ()):
                    if step.get("uses", "").startswith("actions/checkout@"):
                        found += 1
                        with self.subTest(path.name, job=name):
                            self.assertIs(step.get("with", {}).get("persist-credentials"), False)
        self.assertGreater(found, 0)


if __name__ == "__main__":
    unittest.main()

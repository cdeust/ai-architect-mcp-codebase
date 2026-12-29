"""The commits that a merge is about, in a repository of git that stands for GitHub, for the tests of the resolver.

The resolver fetches them and makes the merge as it does on GitHub (scripts/ci_git.py, ADR-0062). Only the server is
another one: a folder that git reaches by `file://`.
"""

import contextlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from unittest import mock
import weakref

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from proof_inputs import LIST, WORKFLOW  # noqa: E402

REPOSITORY = "owner/any-repository"
RULE, OTHER_RULE, TABLE = "rattle/first/src/main.rt", "rattle/second/src/main.rt", "scripts/decisions/first.tsv"
SERVER_TABLE, PINS, READER = "src/decisions/second.tsv", "scripts/rattle-tools.json", "scripts/ci_steps.py"
POLICY, REVIEW_WORKFLOW = "ci.json", ".github/workflows/claude-review.yml"
CODE, PAGE = "src/lib.rs", "docs/page.md"
BESIDE = "another-branch"
HELD = (WORKFLOW, RULE, OTHER_RULE, TABLE, SERVER_TABLE, PINS, READER, POLICY, REVIEW_WORKFLOW, CODE, PAGE)
LISTED = sorted((WORKFLOW, "rattle", "scripts/decisions", "src/decisions", PINS, READER, POLICY, REVIEW_WORKFLOW))
# Each has lines enough for git to know it again when it is moved and changed.
TEXT = "".join(f"line {number}\n" for number in range(10))
# What ci.json tells the resolver, and one of the commands that it gives the tests.
TOLD = {"low_risk_files": ["Cargo.lock", "Cargo.toml"], "docs_paths": ["docs/"], "unit": "cargo test"}


def told(**changes):
    return {POLICY: json.dumps({**TOLD, **changes}, indent=1)}


FILES = {path: f"{path}\n{TEXT}" for path in HELD} | {LIST: json.dumps(LISTED)} | told()


def git(folder, *arguments, given=None):
    environment = {"PATH": os.environ["PATH"], "HOME": str(folder), "GIT_CONFIG_NOSYSTEM": "1"}
    environment |= {f"GIT_{who}_{what}": "a" for who in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")}
    # The same commits each time.
    environment |= {f"GIT_{who}_DATE": "1700000000 +0000" for who in ("AUTHOR", "COMMITTER")}
    command = ["git", *arguments]
    done = subprocess.run(command, cwd=folder, env=environment, input=given, capture_output=True, check=True)
    return done.stdout.decode().strip()


def changed(*paths, by="main"):
    """These files with one line of their own, by whoever changed them."""
    return {path: f"changed by {by}\n{TEXT}" for path in paths}


class StillMain:
    """Git, for the tests of a resolver that asks it for nothing but main: it does not move."""

    MAIN = "d" * 40

    def __init__(self, folder, repository, token):
        pass

    def fetch(self, head):
        return self.MAIN

    @classmethod
    def let_in(cls, pr, merge, *_):
        """Stands in for `_let_in` of the resolver, which makes the merge with main."""
        merge.main = cls.MAIN


def called(commit, workflow=WORKFLOW, ref="refs/pull/7/merge"):
    """What GitHub keeps of a workflow that a run called with `./`, at the commit of the run."""
    return [{"path": f"{REPOSITORY}/{workflow}@{commit}", "sha": commit, "ref": ref}]


class Commits:
    """Main, a pull request into it, and the commit that the run of its head judged.

    The pull request leaves main at a commit with FILES and those of `has`, and `brings` what it changes: the text of
    each path, with its mode before it when that is not the one of a plain file, None for a file that it removes. Main
    takes each of `before`, and then the run judges the merge. Main takes the first of `since` before the resolver reads
    it, and the next ones each time that it moves. With `beside`, the run was of a pull request into another branch: one
    that left main with these changes.
    """

    def __init__(self, brings=(), before=(), since=(), beside=None, has=()):
        folder = tempfile.mkdtemp()
        weakref.finalize(self, shutil.rmtree, folder, ignore_errors=True)
        self.server, self.bare = f"file://{folder}", Path(folder) / REPOSITORY
        self.bare.mkdir(parents=True)
        git(self.bare, "init", "--quiet", "--bare", "--initial-branch=main")
        for name in ("allowFilter", "allowAnySHA1InWant"):
            git(self.bare, "config", f"uploadpack.{name}", "true")
        self.commit("main", FILES | dict(has))
        # What GitHub gives as `base.sha` until the branch is pushed again, wherever main goes: pull requests 641 to 645
        # of cdeust/ai-architect-mcp-codebase have 5b7a23d2 there, and were merged into five later commits of its main.
        self.left = git(self.bare, "rev-parse", "main")
        self.head = self.commit("of-the-pull-request", brings)
        for changes in before:
            self.commit("main", changes)
        if beside is not None:
            self.commit(BESIDE, beside)
        self.judged, self.later = self.merge("main" if beside is None else BESIDE, self.head), list(since)
        self.kept = called(self.judged)
        self.move()

    def commit(self, branch, changes):
        """One more commit of a branch, with these changes. A new branch leaves main where main is."""
        # Its message tells it from one of the other branch with the same changes, which would be the same commit.
        said = [f"commit refs/heads/{branch}\ncommitter a <a> 1700000000 +0000\ndata {len(branch)}\n{branch}\n"]
        there = git(self.bare, "for-each-ref", "--format=%(refname)").split()
        parent = f"refs/heads/{branch}" if f"refs/heads/{branch}" in there else "refs/heads/main"
        said += [f"from {parent}^0\n"] if parent in there else []
        for path, what in dict(changes).items():
            mode, text = what if isinstance(what, tuple) else ("100644", what)
            size = len((text or "").encode())
            said.append(f"D {path}\n" if text is None else f"M {mode} inline {path}\ndata {size}\n{text}\n")
        git(self.bare, "fast-import", "--quiet", given="".join(said).encode())
        return git(self.bare, "rev-parse", branch)

    def merge(self, *parents):
        """The merge of these commits, as GitHub makes it for a pull request, which no branch has."""
        tree = git(self.bare, "merge-tree", "--write-tree", *parents)
        named = [word for parent in parents for word in ("-p", git(self.bare, "rev-parse", parent))]
        return git(self.bare, "commit-tree", tree, *named, "-m", "Merge")

    def take(self, branch):
        """Main takes another branch by a merge, which keeps its commits."""
        git(self.bare, "update-ref", "refs/heads/main", self.merge("main", branch))

    def move(self):
        """Main takes what comes next, if anything does."""
        if self.later:
            self.commit("main", self.later.pop(0))

    @contextlib.contextmanager
    def served(self):
        """Where these commits are GitHub's."""
        with mock.patch.dict(os.environ, {"GITHUB_SERVER_URL": self.server}):
            yield self


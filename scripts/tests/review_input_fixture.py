"""A pull request made of real commits, and a GitHub that answers for it: what the tests of the review input share.

The commits live in a bare repository reached by `file://`, so git fetches, compares and prints them for real. `gh` is
played by this file: it holds the documents of the REST API and applies the `--jq` filter of the caller with jq itself,
so a filter that reads a field that is not there is seen.
"""

from contextlib import redirect_stdout
from pathlib import Path
import importlib.util
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
REPO = "o/r"
PR = 7
REVIEW_RUN = 41  # the run of the review before, where a test has one only


def load(name="ci_review_input"):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def jq(expression, document):
    done = subprocess.run(["jq", "-rc", expression], input=json.dumps(document).encode(), capture_output=True, check=True)
    return done.stdout


class Origin:
    """The repository of the pull request, with a working tree to commit from."""

    def __init__(self, directory):
        self.server = f"file://{directory}/srv"
        self.bare = Path(directory) / "srv" / REPO
        self.tree = Path(directory) / "tree"
        self.git("init", "--quiet", "--bare", "-b", "main", str(self.bare), at=directory)
        self.git("config", "uploadpack.allowAnySHA1InWant", "true", at=self.bare)
        self.git("init", "--quiet", "-b", "main", str(self.tree), at=directory)

    def git(self, *args, at=None):
        env = {
            "PATH": os.environ["PATH"],
            "HOME": str(self.tree),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            **{f"GIT_{who}_{what}": value for who in ("AUTHOR", "COMMITTER") for what, value in (("NAME", "t"), ("EMAIL", "t@t"))},
        }
        done = subprocess.run(["git", *args], cwd=at or self.tree, env=env, capture_output=True, check=True)
        return done.stdout.decode().strip()

    def commit(self, files, removed=()):
        """Writes the files, removes others, commits all of it and gives the commit to the bare repository."""
        for path, content in files.items():
            file = self.tree / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(content if isinstance(content, bytes) else content.encode())
        for path in removed:
            (self.tree / path).unlink()
        self.git("add", "--all", "--force")
        self.git("commit", "--quiet", "--allow-empty", "-m", "c")
        return self.publish()

    def publish(self):
        self.git("push", "--quiet", "--force", str(self.bare), "HEAD:refs/heads/pushed")
        return self.git("rev-parse", "HEAD")


def kept(ns, origin, base, head, *blockers, complete=True, lost=()):
    """The result of a first review of this head: its writer records what the sessions are shown of each file."""
    start = origin.git("merge-base", base, head)
    shown = ns.shown_module.compared(ns.Git(origin.bare), start, head)
    files = ns.later_module.recorded(shown, None)
    return {"head": head, "complete": complete, "blockers": list(blockers), "lost": list(lost), "files": files}


def reviews(*made):
    """What the budget hands over: the head and the run of each review that counts, given here in the order made."""
    return json.dumps([{"head": head, "run": run} for head, run in reversed(made)])


class FakeGh:
    """`gh api` for one pull request. `heads` are the heads it gives, one for each time it is asked, the last for good;
    `branches`, in the same way, the branches it goes to, each with its commit."""

    def __init__(self, origin, base, *heads, title="A title", body="A body"):
        self.origin, self.base, self.heads = origin, base, list(heads)
        self.title, self.body = title, body
        self.only, self.calls, self.kept = None, [], {}  # kept: the result of each run that kept one
        self.branches = [("main", base)]

    def files(self):
        """The list of files GitHub gives; `only` keeps some of them, for a list that differs from the diff."""
        start = self.origin.git("merge-base", self.base, self.heads[-1])
        fields = self.origin.git("diff", "--name-status", "-z", "-M", start, self.heads[-1]).split("\0")
        rows = []
        while fields and fields[0]:
            status = fields.pop(0)
            was = fields.pop(0) if status[0] == "R" else None
            rows.append({"filename": fields.pop(0), **({"previous_filename": was} if was else {})})
        return [row for row in rows if self.only is None or row["filename"] in self.only]

    def document(self, path):
        prefix = f"repos/{REPO}"
        if path == f"{prefix}/pulls/{PR}":
            head, (branch, tip) = (said.pop(0) if len(said) > 1 else said[0] for said in (self.heads, self.branches))
            return {"title": self.title, "body": self.body, "head": {"sha": head}, "base": {"ref": branch, "sha": tip}}
        if path.startswith(f"{prefix}/pulls/{PR}/files"):
            return self.files()
        asked = re.fullmatch(rf"{prefix}/actions/runs/(\d+)/artifacts\?name=claude-review-result", path)
        if asked:
            run = int(asked[1])
            return {"artifacts": [{"id": run, "name": "claude-review-result", "expired": False}] if run in self.kept else []}
        compared = re.fullmatch(rf"{prefix}/compare/(\w+)\.\.\.(\w+)\?per_page=1", path)
        if compared:
            return {"merge_base_commit": {"sha": self.origin.git("merge-base", *compared.groups())}}
        raise AssertionError(f"an endpoint this input does not need: {path}")

    def __call__(self, args):
        self.calls.append(args)
        archived = re.fullmatch(rf"repos/{REPO}/actions/artifacts/(\d+)/zip", args[0])
        if archived:
            archive = io.BytesIO()
            with zipfile.ZipFile(archive, "w") as made:
                made.writestr("result.json", json.dumps(self.kept[int(archived[1])]))
            return archive.getvalue()
        return jq(args[args.index("--jq") + 1], self.document(args[0]))


class InputCase(unittest.TestCase):
    def setUp(self):
        if not shutil.which("jq"):
            self.skipTest("jq is not installed")
        self.ns = load()
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.tmp = Path(scratch.name)
        self.origin = Origin(self.tmp)
        self.out = self.tmp / "review-input"

    def write(self, gh, head, **more):
        env = {
            "GH_REPO": REPO,
            "PR": str(PR),
            "HEAD_SHA": head,
            "GH_TOKEN": "t",
            "GITHUB_SERVER_URL": self.origin.server,
            "HEAD_FILES": "1",
            **more,
        }
        shutil.rmtree(self.out, ignore_errors=True)
        self.printed = io.StringIO()
        # What it prints are commands of a runner: they would mark the run of the tests.
        with redirect_stdout(self.printed):
            return self.ns.write_input(gh, env, self.out)

    def text(self, name):
        return (self.out / name).read_text(encoding="utf-8")

    def parts(self):
        """The diffs of the parts, without their first line."""
        files = sorted((self.out / "parts").glob("*.diff"), key=lambda file: int(file.stem))
        return [file.read_bytes().split(b"\n", 1)[1] for file in files]

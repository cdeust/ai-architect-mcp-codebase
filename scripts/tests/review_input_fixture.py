"""A pull request made of real commits, and a GitHub that answers for it: what the tests of the review input share.

The commits live in a bare repository reached by `file://`, so git fetches, compares and prints them for real. `gh` is
played by this file: it holds the documents of the REST API and applies the `--jq` filter of the caller with jq itself,
so a filter that reads a field that is not there is seen.
"""

from contextlib import redirect_stdout
from pathlib import Path
from importlib import import_module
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
sys.path.insert(0, str(ROOT / "scripts"))
REPO = "o/r"
PR = 7
REVIEW_RUN = 41  # the run of the review before, where a test has one only


def load(name="ci_review_input"):
    return import_module(name)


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


def named(*reviews):
    """Reviews as a result names them, each given as its run, or as its run and its attempt."""
    pairs = [one if isinstance(one, tuple) else (one, 1) for one in reviews]
    return [{"run": run, "attempt": attempt} for run, attempt in pairs]


def kept(ns, origin, base, head, *blockers, complete=True, taken=(), told=(), **more):
    """The result of a review of the whole of this head: its writer records what the sessions are shown of each file."""
    start = origin.git("merge-base", base, head)
    shown = ns.shown_module.compared(ns.Git(origin.bare), start, head)
    files = ns.later_module.recorded(shown, None)
    names = {"taken": named(*taken), "told": named(*told)}
    return {"head": head, "complete": complete, "blockers": list(blockers), **names, "files": files, **more}


def reviews(*made):
    """What the budget hands over: the head of each review that was made, its run and its attempt, the first by
    default."""
    return json.dumps([{"head": head, **named(review)[0]} for head, review in made])


class FakeGh:
    """`gh api` for one pull request. `heads` are the heads it gives, one for each time it is asked, the last for good;
    `branches`, in the same way, the branches it goes to, each with its commit."""

    def __init__(self, origin, base, *heads, title="A title", body="A body"):
        self.origin, self.base, self.heads = origin, base, list(heads)
        self.title, self.body = title, body
        # kept: the result of each review that kept one, by its run, or by its run and its attempt
        self.only, self.calls, self.kept = None, [], {}
        self.branches = [("main", base)]
        self.tags = {}  # the commit of each version of an action, by `owner/name version`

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
        asked = re.fullmatch(rf"{prefix}/actions/runs/(\d+)/artifacts\?per_page=100", path)
        if asked:
            return {"artifacts": [row for run, row, _ in self.artifacts() if run == int(asked[1])]}
        compared = re.fullmatch(rf"{prefix}/compare/(\w+)\.\.\.(\w+)\?per_page=1", path)
        if compared:
            return {"merge_base_commit": {"sha": self.origin.git("merge-base", *compared.groups())}}
        version = re.fullmatch(r"repos/([^/]+/[^/]+)/commits/refs/tags/([^/]+)", path)
        if version and " ".join(version.groups()) in self.tags:
            return {"sha": self.tags[" ".join(version.groups())]}
        if version:
            raise sys.modules["ci_review_git"].Failed("gh", 1, answered=True)
        raise AssertionError(f"an endpoint this input does not need: {path}")

    def artifacts(self):
        """Each artifact of a result as GitHub lists it, after its run and before what it holds: the result of its own
        attempt alone, unless it names others."""
        for number, (review, result) in enumerate(self.kept.items(), 1):
            run, attempt = named(review)[0].values()
            yield run, {"id": number, "name": f"claude-review-result-{attempt}", "expired": False}, {"attempts": [attempt], **result}

    def __call__(self, args):
        self.calls.append(args)
        archived = re.fullmatch(rf"repos/{REPO}/actions/artifacts/(\d+)/zip", args[0])
        if archived:
            archive = io.BytesIO()
            result = next(result for _, row, result in self.artifacts() if row["id"] == int(archived[1]))
            with zipfile.ZipFile(archive, "w") as made:
                made.writestr("result.json", json.dumps(result))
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

"""The merge of a pull request, made by git with main as main is now.

`mergeable` and `merge_commit_sha` of the REST API are of a test merge that GitHub makes later, and that stays the one
with an older main: on 23 December 2026 a pull request of cdeust/ai-architect-mcp-spec said `mergeable: true` with a
merge of a main that had moved since. What decides a merge asks git instead.
"""

from __future__ import annotations

import base64
import os
import subprocess

from ci_github import CALL_SECONDS, PostMergeError, Unanswered, no_service


# source: https://git-scm.com/docs/git-diff-tree. A file that moves differs at both places.
CHANGED = ("diff-tree", "-r", "-z", "--name-only", "--no-renames")


def paths_in(answer):
    """The paths that git writes, each with a NUL after it. A name that is no UTF-8 keeps its bytes."""
    return [name.decode("utf-8", errors="surrogateescape") for name in answer.split(b"\0")[:-1]]


class GitFailed(PostMergeError):
    """Git could not do what it was asked: it was refused, or what it was asked for is not there."""


class GitUnanswered(GitFailed, Unanswered):
    """The server did not answer git."""


class Git:
    """The commits of the repository, in a folder of this run: their trees, and the content of a
    file once it is asked for. Nothing is checked out, so nothing that a pull request holds runs,
    or sets anything. A failure says the command and its exit code, and nothing git printed.
    source: https://git-scm.com/docs/partial-clone"""

    TIP = "refs/heads/tip"

    def __init__(self, folder, repository, token):
        server = os.environ.get("GITHUB_SERVER_URL", "https://github.com")
        basic = base64.b64encode(f"x-access-token:{token}".encode()).decode()
        self.folder = folder
        self.env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": folder,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_TERMINAL_PROMPT": "0",
            # The token goes by the environment, as a header, the way actions/checkout sends it.
            "GIT_CONFIG_COUNT": "3",
            "GIT_CONFIG_KEY_0": f"http.{server}/.extraheader",
            "GIT_CONFIG_VALUE_0": f"AUTHORIZATION: basic {basic}",
            # A server that goes silent ends the command: every merge waits for the one that asks. No time is set for
            # an answer that comes, however long it is.
            # source: https://git-scm.com/docs/git-config, `http.lowSpeedLimit` (bytes a second), `http.lowSpeedTime`
            "GIT_CONFIG_KEY_1": "http.lowSpeedLimit",
            "GIT_CONFIG_VALUE_1": "1",
            "GIT_CONFIG_KEY_2": "http.lowSpeedTime",
            "GIT_CONFIG_VALUE_2": str(CALL_SECONDS),
        }
        self.run("init", "--quiet", "--bare")
        self.run("remote", "add", "origin", f"{server}/{repository}")

    def run(self, *args, ends=(0,)):
        done = subprocess.run(["git", *args], cwd=self.folder, env=self.env, capture_output=True)
        if done.returncode not in ends:
            kind = GitUnanswered if no_service(done.stderr.decode("utf-8", errors="replace")) else GitFailed
            raise kind(f"git {args[0]} exited {done.returncode}")
        return done

    def fetch(self, head):
        self.run(
            "fetch", "--quiet", "--no-tags", "--filter=blob:none", "origin", f"+refs/heads/main:{self.TIP}", head
        )

    def start(self, head):
        """Where the diff of a pull request into main starts: the commit its head left main at."""
        self.fetch(head)
        return self.run("merge-base", self.TIP, head).stdout.decode().strip()

    def merged(self, head):
        """The tree of the merge of a head into main as it is now, None when they conflict: the one
        the merge would commit. On 23 December 2026 it was the same as the tree GitHub committed
        for each of the 370 squash merges of this repository's main, and for each of the 367 of
        cdeust/ai-architect-mcp-spec.
        source: https://git-scm.com/docs/git-merge-tree#_exit_status"""
        _, tree = self.merged_with_base(head)
        return tree

    def merged_with_base(self, head):
        """The merge and its immutable base, read from the same fetch."""
        self.fetch(head)
        base = self.run("rev-parse", self.TIP).stdout.decode().strip()
        done = self.run("merge-tree", "--write-tree", "--no-messages", base, head, ends=(0, 1))
        return base, None if done.returncode else done.stdout.decode().split("\n", 1)[0]

    def changed(self, before, after):
        """The path of each file that differs between two commits or trees, by its content or its mode: all of them,
        however many."""
        return paths_in(self.run(*CHANGED, before, after).stdout)

    def content(self, tree, path):
        """What a file holds in a commit or a tree, None when it is not there."""
        blob = self.run("ls-tree", "-z", "--object-only", tree, "--", path).stdout.decode().rstrip("\0")
        return self.run("cat-file", "blob", blob).stdout if blob else None

    def is_plain(self, tree, path):
        """Whether a commit or a tree has a file there that is neither a program, nor a link, nor another repository.
        source: https://git-scm.com/docs/git-ls-tree#_output_format; git's object model, the mode 100644"""
        return self.run("ls-tree", "-z", tree, "--", path).stdout.startswith(b"100644 blob ")

    def main_was_at(self, commit):
        """Whether main was ever at this commit: its last one, the first parent of that one, and so on. What a merge
        brought is behind the other parents: it is in the history of main, which was never at it.
        source: https://git-scm.com/docs/git-rev-list, `--first-parent`"""
        return commit in self.run("rev-list", "--first-parent", self.TIP).stdout.decode().split()

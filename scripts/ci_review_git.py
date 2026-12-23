#!/usr/bin/env python3
"""Read the commits of a pull request with git, without checking anything of them out (ADR-0064).

GitHub presents no diff over 300 files or 20,000 lines, and gives the content of one file for each request of the
thousand a job may make in an hour. So git reads the change: the commits compared are fetched without their history
into a bare repository outside the checkout. No attribute of the pull request is read, so no `.gitattributes` hides a
file from the diff.

A failure of git keeps the program and its exit code, and no byte of its output. Taken from cdeust/architect-os
scripts/ci_review_input.py, where this was one file with the writer of the input. Only the standard library.

Sources: https://docs.github.com/en/repositories/creating-and-managing-repositories/repository-limits#diff-limits
https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api
"""

from __future__ import annotations

import base64
import os
import re
import subprocess
from pathlib import Path
from typing import NamedTuple

# source: git's object model: the mode of a submodule in a tree, and the tree that holds nothing.
SUBMODULE_MODE = "160000"
EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"


class Failed(Exception):
    """gh or git failed; only the program and its exit code are kept."""

    def __init__(self, program: str, code: int) -> None:
        super().__init__(program, code)
        self.program = program
        self.code = code


class Change(NamedTuple):
    """One file the pull request changes: its path, the one it had, its status, and its version at the head."""

    path: str
    was: str
    status: str
    mode: str
    blob: str


def text_of(data: bytes) -> str:
    """Bytes as text. A byte that is not UTF-8 is no character, so it is never taken for a control."""
    return data.decode("utf-8", errors="surrogateescape")


class Git:
    """A bare repository that holds the two commits compared, and reads no configuration of the machine."""

    def __init__(self, directory: Path) -> None:
        self.directory = directory
        self.env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(directory),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_TERMINAL_PROMPT": "0",
        }
        self.run("init", "--quiet", "--bare", str(directory))

    def run(self, *args: str, given: bytes = b"", **more: str) -> bytes:
        # The attributes of the empty tree, none: those of the pull request would choose what the diff shows.
        command = ["git", f"--git-dir={self.directory}", f"--attr-source={EMPTY_TREE}", *args]
        try:
            done = subprocess.run(command, input=given, capture_output=True, env={**self.env, **more})
        except OSError:
            raise Failed("git", -1) from None
        if done.returncode != 0:
            raise Failed("git", done.returncode)
        return done.stdout

    def fetch(self, server: str, repo: str, token: str, commits: list[str]) -> None:
        """The commits with their files and without their history. The token goes by the environment, as a header."""
        basic = base64.b64encode(f"x-access-token:{token}".encode()).decode()
        header = {
            "GIT_CONFIG_COUNT": "1",
            "GIT_CONFIG_KEY_0": f"http.{server}/.extraheader",
            "GIT_CONFIG_VALUE_0": f"AUTHORIZATION: basic {basic}",
        }
        self.run("fetch", "--quiet", "--no-tags", "--depth=1", f"{server}/{repo}", *commits, **header)

    def changes(self, base: str, head: str) -> list[Change]:
        """The files that differ, in the order of the diff."""
        fields = self.run("diff", "--raw", "--no-abbrev", "-z", "-M", base, head).split(b"\0")[:-1]
        found = []
        while fields:
            _, mode, _, blob, status = fields.pop(0).decode().split(" ")
            was = text_of(fields.pop(0))
            path = text_of(fields.pop(0)) if status[0] == "R" else was
            found.append(Change(path, was, status[0], mode, blob))
        return found

    def diff(self, base: str, head: str) -> bytes:
        shown = ["-M", "--no-color", "--no-ext-diff", "--no-textconv", "--src-prefix=a/", "--dst-prefix=b/"]
        return self.run("-c", "core.quotePath=false", "diff", *shown, base, head)

    def blobs(self, names: list[str]) -> dict[str, bytes]:
        """The content of each blob."""
        answer = self.run("cat-file", "--batch", given="".join(name + "\n" for name in names).encode())
        found, at = {}, 0
        for name in names:
            end = answer.index(b"\n", at)
            size = int(answer[at:end].split(b" ")[2])
            found[name] = answer[end + 1 : end + 1 + size]
            at = end + 1 + size + 1
        return found


def sections(diff: bytes, changes: list[Change]) -> list[bytes]:
    """The diff of each file. A line of a file never begins as the line that opens one: it has its mark before it."""
    found = [section for section in re.split(rb"^(?=diff --git )", diff, flags=re.MULTILINE) if section]
    # A file that changes of type, into a link for instance, is shown as removed, then as added.
    counts = [2 if change.status == "T" else 1 for change in changes]
    if len(found) != sum(counts):
        raise SystemExit("the diff does not have one section for each file it changes")
    return [b"".join(found.pop(0) for _ in range(count)) for count in counts]

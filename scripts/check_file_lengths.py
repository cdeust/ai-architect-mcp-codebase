#!/usr/bin/env python3
"""Refuses a code file that is longer than CONTRIBUTING.md allows (§4.1): it holds more than one concern.

Usage: check_file_lengths.py [REPOSITORY]

Every file that git tracks is looked at, in whatever folder. Its extension says whether it is code, and one without an
extension is code when it begins with `#!`. An extension that is neither in CODE nor in OTHER is refused as well:
someone says which it is, so that a new language is not left out in silence.

A test is as long as its cases, and a fixture as what it stands for: neither has a limit. No other file is let through,
and there is no list of older ones: split what is too long along what it is about.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path, PurePosixPath

# source: CONTRIBUTING.md §4.1, which is "File size: 500 lines max" in §4.1 of rules/coding-standards.md of
# cdeust/zetetic-team-subagents.
LIMIT = 500
CODE = {".antt", ".bazel", ".go", ".mjs", ".py", ".rs", ".rt", ".sh", ".ts"}
# What no module divides: documents and images, data and locks, settings with the workflows of GitHub, and patches.
OTHER = {
    ".conf", ".json", ".lock", ".md", ".patch", ".png", ".sha256", ".svg", ".toml", ".tsv", ".txt", ".yaml", ".yml",
}


def is_test(path: PurePosixPath) -> bool:
    in_a_folder = not {"tests", "fixtures"}.isdisjoint(path.parts[:-1])
    return in_a_folder or path.name == "tests.rs" or path.name.endswith("_tests.rs")


def tracked(repository: Path) -> list[PurePosixPath]:
    """The files of git that are there: neither a link, whose target is looked at by its own name, nor one deleted."""
    command = ["git", "-C", str(repository), "ls-files", "-z"]
    names = os.fsdecode(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout).split("\0")
    there = (name for name in names if name and not (repository / name).is_symlink() and (repository / name).is_file())
    return [PurePosixPath(name) for name in there]


def look(repository: Path) -> tuple[int, list[str]]:
    """How many code files have a limit, and what is wrong."""
    count, faults = 0, []
    for path in tracked(repository):
        if is_test(path) or path.suffix in OTHER:
            continue
        content = (repository / path).read_bytes()
        if path.suffix and path.suffix not in CODE:
            faults.append(f"{str(path)!a}: say in {Path(__file__).name} whether {path.suffix!a} is code")
        elif path.suffix or content.startswith(b"#!"):
            count += 1
            lines = len(content.splitlines())
            if lines > LIMIT:
                faults.append(f"{str(path)!a} has {lines} lines, a code file {LIMIT} at most (CONTRIBUTING.md §4.1)")
    return count, faults


def main(arguments: list[str]) -> int:
    if len(arguments) > 1:
        print(__doc__, file=sys.stderr)
        return 2
    count, faults = look(Path(*arguments) if arguments else Path(__file__).resolve().parent.parent)
    if not count:
        faults.append("no code file is tracked there, so nothing was looked at")
    for fault in faults:
        print(fault, file=sys.stderr)
    if faults:
        return 1
    print(f"each of the {count} code files that are no test has {LIMIT} lines at most")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

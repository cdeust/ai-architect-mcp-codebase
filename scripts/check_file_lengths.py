#!/usr/bin/env python3
"""Refuses a code file that is longer than CONTRIBUTING.md allows (§4.1): it holds more than one concern.

Usage: check_file_lengths.py [REPOSITORY]

Every file that git tracks is looked at, in whatever folder. What begins with `#!` is code. Of any other file the
extension says it, or the whole name of one that has no extension. What is neither in CODE nor in OTHER is refused as
well: someone says which it is, so that a new language, or a Makefile, is not left out in silence.

A workflow of GitHub and an action are settings, and what their steps run is code. A step is as a function and has 50
lines at most (§4.2). Together the steps of one file have as many as a code file: a longer program is one of scripts/,
where the tests load it and the check of its language reads it.

A test is as long as its cases, and a fixture as what it stands for: neither has a limit. No other file is let through,
and there is no list of older ones: split what is too long along what it is about.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path, PurePosixPath

import yaml

# source: CONTRIBUTING.md §4.1 and §4.2, which are "File size: 500 lines max" and "Function/method length: 50 lines max"
# in rules/coding-standards.md of cdeust/zetetic-team-subagents.
LIMIT, STEP_LIMIT = 500, 50
CODE = {
    ".CBL", ".CPY", ".antt", ".bazel", ".cbl", ".cob", ".cpy", ".cs", ".go", ".java", ".jcl", ".mjs", ".py", ".rs", ".rt",
    ".sh", ".ts",
}
# What no module divides: documents and images, data and locks, settings, and patches.
OTHER = {
    ".conf", ".csproj", ".json", ".lock", ".md", ".patch", ".png", ".sha256", ".svg", ".toml", ".tsv", ".txt", ".yaml",
    ".yml", ".zst",  # data that a program of scripts/ writes, compressed
    # Without an extension, by their names.
    ".bazelversion", ".gitattributes", ".gitignore", ".gitkeep", ".mcpbignore", "LICENSE", "allowed_signers",
}


def is_test(path: PurePosixPath) -> bool:
    """What the fuzzer is fed is a fixture too, and each file of it has a digest for a name."""
    in_a_folder = not {"tests", "fixtures"}.isdisjoint(path.parts[:-1]) or path.parts[:2] == ("fuzz", "corpus")
    return in_a_folder or path.name == "tests.rs" or path.name.endswith("_tests.rs")


def has_steps(path: PurePosixPath) -> bool:
    """source: https://docs.github.com/en/actions, workflows in .github/workflows, and action.yml or action.yaml"""
    return path.suffix in (".yml", ".yaml") and (path.parts[:2] == (".github", "workflows") or path.stem == "action")


def programs(value: object) -> list[tuple[str, str]]:
    """The name of each step, and the program in its text: what it runs, or gives actions/github-script to run."""
    if isinstance(value, list):
        return [found for one in value for found in programs(one)]
    if not isinstance(value, dict):
        return []
    options = value.get("with")
    texts = (value.get("run"), options.get("script") if isinstance(options, dict) else None)
    here = [(str(value.get("name", "without a name")), text) for text in texts if isinstance(text, str)]
    return here + [found for one in value.values() for found in programs(one)]


def look_at_steps(path: PurePosixPath, content: bytes) -> list[str]:
    lengths = [(name, len(program.splitlines())) for name, program in programs(yaml.safe_load(content))]
    faults = [
        f"{str(path)!a}: the step {name!a} runs {lines} lines, {STEP_LIMIT} at most (CONTRIBUTING.md §4.2): make it a "
        "program of scripts/" for name, lines in lengths if lines > STEP_LIMIT
    ]  # fmt: skip
    total = sum(lines for _, lines in lengths)
    if total > LIMIT:
        faults.append(f"{str(path)!a}: its steps run {total} lines, {LIMIT} at most (CONTRIBUTING.md §4.1)")
    return faults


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
        if is_test(path):
            continue
        content, kind = (repository / path).read_bytes(), path.suffix or path.name
        if content.startswith(b"#!") or kind in CODE:
            count += 1
            lines = len(content.splitlines())
            if lines > LIMIT:
                faults.append(f"{str(path)!a} has {lines} lines, a code file {LIMIT} at most (CONTRIBUTING.md §4.1)")
        elif kind not in OTHER:
            faults.append(f"{str(path)!a}: say in {Path(__file__).name} whether {kind!a} is code")
        elif has_steps(path):
            faults += look_at_steps(path, content)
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
    print(f"each of the {count} code files that are no test has {LIMIT} lines at most, and each step {STEP_LIMIT}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

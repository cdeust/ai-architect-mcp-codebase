#!/usr/bin/env python3
"""What the proof of rattle/ reads: files of one commit, as git holds them, and the name of its record (ADR-0062).

    proof_inputs.py REPOSITORY FOLDER   writes them below FOLDER and prints that name

The inputs are all that can change the answer of ci_rattle.sh: the programs, the tables, the script with what it reads
and fetches, and the workflow whose job leaves the record. The name is a digest of what git says of each: its mode, its
path and the digest of its bytes. What is proved is written from those same bytes, so that no attribute, filter or file
beside the commit comes between the name and the proof.

It stops when git holds an input as anything but a file, when one differs from the commit, and when rattle/ has a file
that a proof has no use for. Bazel can be told to prove nothing (`proved = False`), to assume (`axioms`), or to patch
Rattle, so the files that it reads as its own are not a program's to write: they have to be the text that is here.
"""

from __future__ import annotations

import hashlib
import os
import re
import runpy
import subprocess
import sys
from collections.abc import Iterable, Iterator
from pathlib import Path
from typing import NamedTuple

# By its path, which is an input: an import would first take a folder or a compiled file of the same name.
decide = runpy.run_path(str(Path(__file__).resolve().parent / "ci_decisions.py"))["decide"]

FILES = (
    ".github/workflows/rattle-proof.yml",
    "scripts/ci_decisions.py",
    "scripts/ci_rattle.sh",
    "scripts/gh_rest.py",
    "scripts/lib/pinned-fetch.sh",
    "scripts/proof_inputs.py",
    "scripts/proof_record.py",
    "scripts/rattle-tools.json",
)
TABLES = ("src/decisions/", "scripts/decisions/")

CRATE = r"rattle/(?!weakened/)[a-z][a-z0-9_]*"
KINDS = re.compile(
    r"rattle/(\.bazelversion|MODULE\.bazel|MODULE\.bazel\.lock|weakened/[a-z-]+\.patch)"
    rf"|{CRATE}/(BUILD\.bazel|src/[a-z][a-z0-9_]*\.rt|(specs|proofs)/([A-Z][A-Za-z0-9]*/)*[A-Z][A-Za-z0-9]*\.antt)"
)
MODULE = """\
bazel_dep(name = "rattle")
local_path_override(
    module_name = "rattle",
    path = "../build/rattle-upstream/rattle",
)
"""
# It holds the digests of Bazel's own modules, and where some of them come from. Bazel writes it from MODULE.bazel and
# the Rattle of rattle-tools.json: a new Rattle needs a new one, and its digest here.
# source: sha256sum rattle/MODULE.bazel.lock, as #653 committed it with Bazel 9.3.1 and Rattle 3237c149.
LOCK = "ab1270dbaae4da1f22824b4839c695249dbcfb6f3d77c4f28d18bc62d2ae35f2"


class Entry(NamedTuple):
    """A path of a commit, as git lists it."""

    path: str
    mode: str
    blob: str


def is_input(path: str) -> bool:
    return path in FILES or path.startswith("rattle/") or (path.startswith(TABLES) and path.endswith(".tsv"))


def git(repository: Path, *arguments: str) -> bytes:
    return subprocess.run(["git", "-C", str(repository), *arguments], stdout=subprocess.PIPE, check=True).stdout


def committed(repository: Path) -> list[Entry]:
    """The inputs at HEAD. Each line of git is `<mode> <type> <digest>`, a tab and the path."""
    rows = os.fsdecode(git(repository, "ls-tree", "-r", "-z", "--full-tree", "HEAD")).split("\0")
    listed = (row.partition("\t") for row in rows if row)
    return [Entry(path, *said.split(" ")[::2]) for said, _, path in listed if is_input(path)]


def name_of(entries: Iterable[Entry]) -> str:
    text = "".join(f"{mode} {blob} {path}\0" for path, mode, blob in sorted(entries))
    return f"rattle-proof-{hashlib.sha256(os.fsencode(text)).hexdigest()}"


def build_file(name: str, libraries: Iterable[str]) -> str:
    """The BUILD.bazel of a crate. A program may name each library of rattle/, and a library none."""
    if name in libraries:
        kind, rest = "library", '    visibility = ["//visibility:public"],\n    deps = ["@rattle//library/std"],\n'
    else:
        named = "".join(f'        "//{library}",\n' for library in sorted(libraries))
        kind, rest = "binary", f'    deps = [\n{named}        "@rattle//library/std",\n    ],\n'
    rule = f"rattle_{kind}"
    return f'load("@rattle//bazel:rules.bzl", "{rule}")\n\n{rule}(\n    name = "{name}",\n{rest})\n'


def faults(files: dict[str, bytes]) -> Iterator[str]:
    """What keeps these files of rattle/ from being those of a proof that nothing turns off."""
    for path in files:
        if path.startswith("rattle/") and not KINDS.fullmatch(path):
            yield f"{path} is no file that a proof reads"
    if files.get("rattle/MODULE.bazel") != MODULE.encode():
        yield "rattle/MODULE.bazel is not the text of scripts/proof_inputs.py"
    if hashlib.sha256(files.get("rattle/MODULE.bazel.lock", b"")).hexdigest() != LOCK:
        yield "rattle/MODULE.bazel.lock is not the one that scripts/proof_inputs.py names"
    crates = sorted({found[0] for path in files if (found := re.match(CRATE + "(?=/)", path))})
    libraries = {crate.removeprefix("rattle/") for crate in crates if f"{crate}/src/lib.rt" in files}
    for crate in crates:
        if (f"{crate}/src/lib.rt" in files) == (f"{crate}/src/main.rt" in files):
            yield f"{crate} has to have one of src/main.rt and src/lib.rt"
        if files.get(f"{crate}/BUILD.bazel") != build_file(crate.removeprefix("rattle/"), libraries).encode():
            yield f"{crate}/BUILD.bazel is not the text of scripts/proof_inputs.py"


def changed(repository: Path) -> list[str]:
    """The inputs that are not as the commit has them. Without renames each line is two letters, a space and a path."""
    status = os.fsdecode(git(repository, "status", "--porcelain", "-z", "--untracked-files=all", "--no-renames"))
    return [f"{line} is not in the commit" for line in status.split("\0") if is_input(line[3:])]


def export(repository: Path, folder: Path) -> str:
    entries = committed(repository)
    found = [
        f"{path} has the mode {mode}, which is not that of a file"
        for path, mode, _ in entries
        if decide("proof_record", "entry", is_file=mode == "100644", is_program=mode == "100755") != "counted"
    ] + changed(repository)
    if not found:
        files = {path: git(repository, "cat-file", "blob", blob) for path, _, blob in entries}
        found = list(faults(files))
    if found:
        sys.exit("\n".join(f"rattle: {fault}" for fault in found))
    for path, content in files.items():
        (folder / path).parent.mkdir(parents=True, exist_ok=True)
        (folder / path).write_bytes(content)
    return name_of(entries)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    print(export(Path(sys.argv[1]), Path(sys.argv[2])))

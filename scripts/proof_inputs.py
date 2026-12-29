#!/usr/bin/env python3
"""What the proof of rattle/ reads: files of one commit, as git holds them, and the manifest that says which (ADR-0062).

    proof_inputs.py REPOSITORY FOLDER   writes them below FOLDER and prints the digest of their manifest

The inputs are all that can change the answer of ci_rattle.sh: the programs, the tables, the script with what it reads
and fetches, and the workflows that start it. The manifest is what git says of each, its path, its mode and the digest
of its bytes, and those bytes are what is proved: no attribute, filter or file beside the commit comes between the two.
Of the other files that rattle/surface.json lists, the proof asks one thing, whether the commit has them, and the
manifest says it.

Whether they are proved at all is a decision of its own (`export` of decisions/proof_record.tsv). Bazel can be told to
prove nothing (`proved = False`), to assume (`axioms`), or to patch Rattle, so the files that it reads as its own are
not a program's to write: they have to be the text that is here. A proof is that of the claim which a program makes, and
a proved program is then run, so its claim has to be one whose digest is here. A weakened set, with which the checker is
tried, may change the sources of the commit and no other file. Each fact is asked of every file, and each file at fault
is named, the ones that are missing too.

rattle/surface.json lists more than the inputs: every file that turns a fact into a decision, with the readers of the
tables, what asks them, and the workflows that call the proof and that merge. `surface_of` is what a commit, or a merge
that git made, has of them. Two of the same surface take the same decisions (scripts/ci_merge_policy.py).
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import runpy
import subprocess
import sys
from collections.abc import Callable, Iterable, Iterator
from functools import partial
from pathlib import Path
from typing import NamedTuple

# What git answers to a command, of one repository.
Git = Callable[..., bytes]
Files = dict[str, bytes]

# By its path, which is an input: an import would first take a folder or a compiled file of the same name.
decide = runpy.run_path(str(Path(__file__).resolve().parent / "ci_decisions.py"))["decide"]

WORKFLOW = ".github/workflows/rattle-proof.yml"
PINS = "scripts/rattle-tools.json"
# What proves, and what says that a proof need not be made.
FILES = (
    ".github/workflows/rattle-record.yml",
    WORKFLOW,
    "scripts/ci_decisions.py",
    "scripts/ci_github.py",
    "scripts/ci_no_answer.py",
    "scripts/ci_rattle.sh",
    "scripts/ci_silence.py",
    "scripts/ci_start.py",
    "scripts/decisions/proof_record.tsv",
    "scripts/lib/pinned-fetch.sh",
    "scripts/proof_inputs.py",
    "scripts/proof_record.py",
    PINS,
)
PROGRAMS = "rattle"
TABLES = ("scripts/decisions/", "src/decisions/")
LIST = "rattle/surface.json"
# A path that git reads as it is written, without the `:(magic)` of a pathspec.
PATH = re.compile(r"[\w.-]+(/[\w.-]+)*", re.ASCII)

TABLE = re.compile(rf"({'|'.join(TABLES)})[a-z][a-z0-9_]*\.tsv")
CRATE = r"rattle/(?!weakened/)[a-z][a-z0-9_]*"
SOURCE = re.compile(rf"{CRATE}/(src/[a-z][a-z0-9_]*\.rt|(specs|proofs)/([A-Z][A-Za-z0-9]*/)*[A-Z][A-Za-z0-9]*\.antt)")
WEAKENED = re.compile(r"rattle/weakened/[a-z-]+\.patch")
OF_BAZEL = re.compile(rf"rattle/(\.bazelversion|MODULE\.bazel|MODULE\.bazel\.lock)|{CRATE}/BUILD\.bazel")
# The parts of each pin, and where the one of Bazel comes from, with its version.
PINNED = {"bazel": ("url", "sha256"), "rattle": ("source", "commit", "url", "sha256")}
BAZEL = re.compile(r"https://github\.com/bazelbuild/bazel/releases/download/([0-9.]+)/bazel-\1-linux-x86_64")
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
# The claim of a program: it writes its table on the standard output, and makes no other call to the system. Its build
# fails unless `main` has that very claim. Nothing else holds a program back: on a runner of GitHub, Bazel's sandbox
# leaves the environment, the processes and the network in reach (ADR-0062). Another claim gets its digest here once it
# was read as this one was. No second file can stand for the one that is read here: Rattle refuses two for one module
# ("two files define", compiler/antt-facade/src/project.rs), and a crate with the name of one of its own
# (bazel/proofs.bzl).
# source: sha256sum rattle/verify_verdict/proofs/Guarantee.antt, once its ` Rattle.verify_verdict.` is
# ` Rattle.<program>.`, the name of no crate. Every program has the same.
CLAIMS = ("2533e9f1f0e0983c820826b876b1d909b0495b79053f2b3bcb55db7797212a9c",)
# What that claim calls printing. source: sha256sum rattle/decision_table/specs/Lib.antt
PRINTING = "2caaf4e65612b9a64a852f5d078e05462320321f5b941081841d1136f1ae776c"
# The proofs of a program begin so: a claim that they do not name is not checked.
PROOFS = """\
from RattleGenerated.Prelude use ThisTarget
mod proofs ⦃this_target : ThisTarget⦄ where

mod Guarantee
"""


class Entry(NamedTuple):
    """A path of a commit, as git lists it."""

    path: str
    mode: str
    blob: str


def is_input(path: str) -> bool:
    return path in FILES or path.startswith(f"{PROGRAMS}/") or (path.startswith(TABLES) and path.endswith(".tsv"))


def digest(content: bytes) -> str:
    return hashlib.sha256(content).hexdigest()


def git(repository: Path, *arguments: str, given: bytes = b"") -> bytes:
    command = ["git", "-C", str(repository), *arguments]
    return subprocess.run(command, input=given, stdout=subprocess.PIPE, check=True).stdout


def listed(answer: bytes) -> list[Entry]:
    """What `git ls-tree -z` answers: each entry is `<mode> <type> <digest>`, a tab and the path."""
    rows = (row.partition("\t") for row in os.fsdecode(answer).split("\0") if row)
    return [Entry(path, *said.split(" ")[::2]) for said, _, path in rows]


def committed(repository: Path) -> list[Entry]:
    """The inputs at HEAD."""
    return [it for it in listed(git(repository, "ls-tree", "-r", "-z", "--full-tree", "HEAD")) if is_input(it.path)]


def held(ask: Git, tree: str, paths: Iterable[str], *options: str) -> dict[str, str]:
    """What a commit or a tree has of these paths, the mode and the object of each. The object of a folder is a digest
    of all that is in it, so what this says of a folder is as long for a thousand files as for one."""
    answer = ask("ls-tree", "-z", "--full-tree", *options, tree, "--", *paths)
    return {path: f"{mode} {found}" for path, mode, found in listed(answer)}


def manifest_of(repository: Path) -> dict[str, dict[str, str]]:
    """What the proof of HEAD is a proof of: the files that judge, those that they judge, and which paths of its list
    of what decides the commit has: the proof refuses a list that names another."""
    ask = partial(git, repository)
    tables = {path: said for path, said in held(ask, "HEAD", TABLES, "-r").items() if is_input(path)}
    return {
        "judging": held(ask, "HEAD", FILES),
        "judged": held(ask, "HEAD", (PROGRAMS,)) | tables,
        "listed": dict.fromkeys(sorted(surface_of(ask, "HEAD")), "there"),
    }


def canonical(value: object) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


def paths_of(ask: Git, tree: str) -> list[str]:
    """The list of what decides that a commit or a tree has, empty when it has none."""
    if not held(ask, tree, (LIST,)):
        return []
    said = json.loads(ask("cat-file", "blob", f"{tree}:{LIST}"))
    if not isinstance(said, list) or not said or not all(isinstance(it, str) and PATH.fullmatch(it) for it in said):
        raise ValueError(f"{LIST} is not a list of paths")
    if said != sorted(set(said)):
        raise ValueError(f"{LIST} has to be in order, with each path once")
    return said


def surface_of(ask: Git, tree: str) -> dict[str, str]:
    """What turns a fact into a decision there, by its own list; nothing when it has no list."""
    paths = paths_of(ask, tree)
    return held(ask, tree, paths) if paths else {}


def build_file(name: str, libraries: Iterable[str]) -> str:
    """The BUILD.bazel of a crate. A program may name each library of rattle/, and a library none."""
    if name in libraries:
        kind, rest = "library", '    visibility = ["//visibility:public"],\n    deps = ["@rattle//library/std"],\n'
    else:
        named = "".join(f'        "//{library}",\n' for library in sorted(libraries))
        kind, rest = "binary", f'    deps = [\n{named}        "@rattle//library/std",\n    ],\n'
    rule = f"rattle_{kind}"
    return f'load("@rattle//bazel:rules.bzl", "{rule}")\n\n{rule}(\n    name = "{name}",\n{rest})\n'


# ---- The facts of `export`: each gives the files at fault, and none when it holds


def is_counted(entry: Entry) -> bool:
    answer = decide(
        "proof_record",
        "entry",
        has_a_place=any(kind.fullmatch(entry.path) for kind in (SOURCE, WEAKENED, OF_BAZEL, TABLE))
        or entry.path in (*FILES, LIST),
        is_file=entry.mode == "100644",
        is_program=entry.mode == "100755",
    )
    return answer == "counted"


def misplaced(repository: Path, entries: list[Entry]) -> Iterator[str]:
    for entry in entries:
        if not is_counted(entry):
            yield f"{entry.path}, of the mode {entry.mode}, is no file that a proof reads"
    for path in sorted({*FILES} - {entry.path for entry in entries}):
        yield f"{path} is missing"
    # Without renames each line is two letters, a space and a path.
    status = os.fsdecode(git(repository, "status", "--porcelain", "-z", "--untracked-files=all", "--no-renames"))
    yield from (f"{line} is not in the commit" for line in status.split("\0") if is_input(line[3:]))


def crates_with(files: Files, source: str) -> list[str]:
    """The crates of rattle/ that have this source: src/main.rt for a program, src/lib.rt for a library."""
    crates = sorted({found[0].removeprefix("rattle/") for path in files if (found := re.match(rf"{CRATE}(?=/)", path))})
    return [crate for crate in crates if any(path.startswith(f"rattle/{crate}/{source}") for path in files)]


def builds(files: Files) -> Iterator[str]:
    libraries = crates_with(files, "src/lib.rt")
    for crate in crates_with(files, ""):
        if (crate in libraries) == (f"rattle/{crate}/src/main.rt" in files):
            yield f"rattle/{crate} has to have one of src/main.rt and src/lib.rt"
        if files.get(f"rattle/{crate}/BUILD.bazel") != build_file(crate, libraries).encode():
            yield f"rattle/{crate}/BUILD.bazel is not the text of scripts/proof_inputs.py"


def toolchain(files: Files) -> Iterator[str]:
    try:
        pins = json.loads(files.get(PINS, b""))
        whole = all(isinstance(pins[pin][part], str) and pins[pin][part] for pin in PINNED for part in PINNED[pin])
        version = BAZEL.fullmatch(pins["bazel"]["url"])
    except (LookupError, TypeError, ValueError):
        whole, version = False, None
    if not whole:
        yield f"{PINS} doesn't say where Bazel and Rattle come from, with their digests"
    elif version is None:
        yield f"{PINS} takes Bazel from elsewhere than its releases"
    elif files.get("rattle/.bazelversion", b"").decode(errors="replace").strip() != version[1]:
        yield f"rattle/.bazelversion is not {version[1]}, the Bazel of {PINS}"


def modules(files: Files) -> Iterator[str]:
    if files.get("rattle/MODULE.bazel") != MODULE.encode():
        yield "rattle/MODULE.bazel is not the text of scripts/proof_inputs.py"
    if digest(files.get("rattle/MODULE.bazel.lock", b"")) != LOCK:
        yield "rattle/MODULE.bazel.lock is not the one that scripts/proof_inputs.py names"


def claims(files: Files) -> Iterator[str]:
    """What keeps a program from being proved to print its table and to do no more."""
    if digest(files.get("rattle/decision_table/specs/Lib.antt", b"")) != PRINTING:
        yield "rattle/decision_table/specs/Lib.antt is not the one that scripts/proof_inputs.py names"
    for program in crates_with(files, "src/main.rt"):
        claim, proofs = (f"rattle/{program}/proofs/{name}.antt" for name in ("Guarantee", "Lib"))
        said = files.get(claim, b"").replace(f" Rattle.{program}.".encode(), b" Rattle.<program>.")
        if digest(said) not in CLAIMS:
            yield f"{claim} is not a claim that scripts/proof_inputs.py names"
        if not files.get(proofs, b"").startswith(PROOFS.encode()):
            yield f"{proofs} doesn't begin as scripts/proof_inputs.py says, so nothing checks the claim"


def weakened(repository: Path, files: Files) -> Iterator[str]:
    """Each weakened set that does more than to change sources, as told by the program that applies it for ci_rattle.sh.
    It reads the set alone, and touches no file."""
    sets = [path for path in files if WEAKENED.fullmatch(path)]
    if not sets:
        yield "rattle/weakened/ has no set, so nothing tries the checker"
    for path in sets:
        try:
            told = git(repository, "apply", "--numstat", "-z", "-", given=files[path])
            made = git(repository, "apply", "--summary", "-", given=files[path])
        except subprocess.CalledProcessError:
            # Neither is one that changes nothing.
            yield f"{path} is no patch that git reads"
            continue
        # Each row is two counts and a path, with a tab between them.
        changed = [f"rattle/{row.split(chr(9), 2)[2]}" for row in os.fsdecode(told).split("\0") if row]
        if made or not all(name in files and SOURCE.fullmatch(name) for name in changed):
            yield f"{path} has to change sources of the commit and nothing else, not: {' '.join(changed)}"


def unlisted(repository: Path) -> Iterator[str]:
    """What the list of a commit gets wrong of the commit itself. That it leaves out no reader is a test of its own
    (scripts/tests/test_decision_surface.py), which reads every file."""
    ask = partial(git, repository)
    try:
        paths = paths_of(ask, "HEAD")
    except ValueError as error:
        yield str(error)
        return
    if not paths:
        yield f"{LIST} is missing"
        return
    there = held(ask, "HEAD", paths)
    yield from (f"{LIST} names {path}, which the commit doesn't have" for path in paths if path not in there)
    for path in (PROGRAMS, *(folder.rstrip("/") for folder in TABLES), *FILES):
        if path not in paths and str(Path(path).parent) not in paths:
            yield f"{LIST} leaves out {path}, which the proof reads"


def export(repository: Path, folder: Path) -> str:
    """Writes the files of a commit that is proved, and gives the digest of their manifest, or stops at their faults."""
    entries = committed(repository)
    files = {it.path: git(repository, "cat-file", "blob", it.blob) for it in entries if is_counted(it)}
    faults = {
        "files": [*misplaced(repository, entries)],
        "builds": [*builds(files)],
        "toolchain": [*toolchain(files)],
        "modules": [*modules(files)],
        "claims": [*claims(files)],
        "weakened": [*weakened(repository, files)],
        "surface": [*unlisted(repository)],
    }
    if decide("proof_record", "export", **{fact: not found for fact, found in faults.items()}) != "exported":
        sys.exit("\n".join(f"rattle: {fault}" for found in faults.values() for fault in found))
    for path, content in files.items():
        (folder / path).parent.mkdir(parents=True, exist_ok=True)
        (folder / path).write_bytes(content)
    return digest(canonical(manifest_of(repository)).encode())


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    print(export(Path(sys.argv[1]), Path(sys.argv[2])))

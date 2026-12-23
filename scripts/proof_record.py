#!/usr/bin/env python3
"""What scripts/ci_rattle.sh proves, the name of its record, and whether a run of main has proved it (ADR-0062).

    proof_record.py export FOLDER   writes the inputs as the commit holds them below FOLDER and prints the name of
                                    their record; stops when git holds one as anything but a file, or one differs here
    proof_record.py ask NAME        prints `done` when a run of main has proved these very files, else `needed`

The inputs are all that can change the answer of that script: the programs, the tables, the script with what it reads
and fetches, and the workflow whose job leaves the record. The name is a digest of what git says of each: its mode, its
path and the digest of its bytes. What is proved is written from those same bytes, so that no attribute, filter or file
beside the commit comes between the name and the proof.

Any run can leave an artifact of any name: a record only says which run to look at. GitHub says where that run comes
from, whether its proof succeeded, and the tree of its commit, whose inputs are named here as those of this one are.
What each of these decides is in decisions/proof_record.tsv, which a proved program printed (rattle/proof_record).

Sources: https://docs.github.com/en/rest/actions/artifacts#list-artifacts-for-a-repository
https://docs.github.com/en/rest/git/trees#get-a-tree
"""

from __future__ import annotations

import hashlib
import json
import os
import runpy
import subprocess
import sys
from collections.abc import Callable, Iterable
from functools import cache
from pathlib import Path
from typing import Any, NamedTuple

Record = dict[str, Any]
Gh = Callable[[list[str]], bytes]

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
# By their paths, which are inputs: an import would first take a folder or a compiled file of the same name.
decide = runpy.run_path(str(HERE / "ci_decisions.py"))["decide"]
pages, gh_api = map(runpy.run_path(str(HERE / "gh_rest.py")).get, ("pages", "gh_api"))

# The one job that proves for main. It runs ci_rattle.sh and nothing else, so its success is that of the proof, and the
# commit that GitHub gives for a scheduled run is the one that it checks out. The run after a merge has no place here:
# it is a `workflow_run`, whose commit is the one before the merge (ADR-0062).
WORKFLOW, EVENT, JOB = ".github/workflows/rattle-proof.yml", "schedule", "proof"
FILES = (
    WORKFLOW,
    "scripts/ci_decisions.py",
    "scripts/ci_rattle.sh",
    "scripts/gh_rest.py",
    "scripts/lib/pinned-fetch.sh",
    "scripts/proof_record.py",
    "scripts/rattle-tools.json",
)
TABLES = ("src/decisions/", "scripts/decisions/")


class Entry(NamedTuple):
    """A path of a commit, as git lists it."""

    path: str
    mode: str
    blob: str


def is_input(path: str) -> bool:
    return path in FILES or path.startswith("rattle/") or (path.startswith(TABLES) and path.endswith(".tsv"))


def git(*arguments: str) -> bytes:
    return subprocess.run(["git", "-C", str(ROOT), *arguments], stdout=subprocess.PIPE, check=True).stdout


def committed() -> list[Entry]:
    """The inputs at HEAD. Each line of git is `<mode> <type> <digest>`, a tab and the path."""
    rows = os.fsdecode(git("ls-tree", "-r", "-z", "--full-tree", "HEAD")).split("\0")
    listed = (row.partition("\t") for row in rows if row)
    return [Entry(path, *said.split(" ")[::2]) for said, _, path in listed if is_input(path)]


def name_of(entries: Iterable[Entry]) -> str:
    text = "".join(f"{mode} {blob} {path}\0" for path, mode, blob in sorted(entries))
    return f"rattle-proof-{hashlib.sha256(os.fsencode(text)).hexdigest()}"


def refuse(entries: list[Entry]) -> None:
    for path, mode, _ in entries:
        if decide("proof_record", "entry", is_file=mode == "100644", is_program=mode == "100755") != "counted":
            sys.exit(f"rattle: {path} has the mode {mode}: an input of the proof is a file")
    # Each line is two letters, a space and the path; without renames it has one path.
    status = os.fsdecode(git("status", "--porcelain", "-z", "--untracked-files=all", "--no-renames"))
    changed = [line for line in status.split("\0") if is_input(line[3:])]
    if changed:
        sys.exit("rattle: the proof is that of a commit, and these are not in it:\n" + "\n".join(changed))


def export(folder: Path) -> str:
    entries = committed()
    refuse(entries)
    for path, _, blob in entries:
        file = folder / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(git("cat-file", "blob", blob))
    return name_of(entries)


def is_kept(gh: Gh, repository: str, name: str, origin: Record) -> bool:
    """Whether the run that left a record under that name proved these files. What costs a request is a function."""
    run = f"repos/{repository}/actions/runs/{origin['id']}"
    said = cache(lambda: json.loads(gh([run])))

    def proved() -> bool:
        # The jobs of every attempt: one that was started again and succeeded has proved.
        jobs = pages(gh, f"{run}/jobs?filter=all", "jobs")
        return any(job["name"] == JOB and job["conclusion"] == "success" for job in jobs)

    def same_files() -> bool:
        tree = json.loads(gh([f"repos/{repository}/git/trees/{origin['head_sha']}?recursive=1"]))
        rows = (row for row in tree["tree"] if row["type"] != "tree" and is_input(row["path"]))
        # GitHub cuts a list that is too long for it, and says so: a part is not the same files.
        return not tree["truncated"] and name_of(Entry(row["path"], row["mode"], row["sha"]) for row in rows) == name

    answer = decide(
        "proof_record",
        "receipt",
        # A fork has a main as well.
        same_repository=origin["head_repository_id"] == origin["repository_id"],
        same_branch=origin["head_branch"] == "main",
        known_event=lambda: said()["event"] == EVENT,
        known_workflow=lambda: said()["path"] == WORKFLOW,
        proved=proved,
        same_files=same_files,
    )
    return answer == "kept"


def ask(gh: Gh, repository: str, name: str) -> str:
    try:
        rows = pages(gh, f"repos/{repository}/actions/artifacts?name={name}", "artifacts")
        kept = any(is_kept(gh, repository, name, row["workflow_run"]) for row in rows)
    except (subprocess.SubprocessError, OSError, ValueError, KeyError, TypeError) as error:
        why = f"GitHub doesn't say whether main has proved these files ({type(error).__name__})"
        print(f"rattle: {why}, so everything is proved", file=sys.stderr)
        kept = False
    return decide("proof_record", "proof", kept=kept)


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["export", target]:
            print(export(Path(target)))
        case ["ask", record]:
            print(ask(gh_api, os.environ["GITHUB_REPOSITORY"], record))
        case _:
            sys.exit(__doc__)

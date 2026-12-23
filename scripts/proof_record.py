#!/usr/bin/env python3
"""What a commit has to have proved, and the run of main that has proved these very files (ADR-0062).

    proof_record.py REPOSITORY   prints `record=NAME`, then `run=NUMBER` when there is such a run

The workflow of the proof starts the copy that main holds, and nothing of the commit under judgement runs beside it. It
answers only when the commit has the files of main that would say so: a change of what judges is judged by a proof.

Any run can leave an artifact of any name: a record only says which run to look at. GitHub says where that run comes
from, whether it made the proof itself, and the tree of its commit, whose inputs are named here as those of this one
are. What each of these decides is in decisions/proof_record.tsv, which a proved program printed (rattle/proof_record).
Whatever goes wrong, no run is named, and the proof is made.

Sources: https://docs.github.com/en/rest/actions/artifacts#list-artifacts-for-a-repository
https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run
https://docs.github.com/en/rest/git/trees#get-a-tree
"""

from __future__ import annotations

import json
import os
import runpy
import sys
from collections.abc import Callable, Iterable, Iterator
from functools import cache
from pathlib import Path
from typing import Any

Record = dict[str, Any]
Gh = Callable[[list[str]], bytes]

HERE = Path(__file__).resolve().parent
# By their paths: an import would first take a folder or a compiled file of the same name.
decide = runpy.run_path(str(HERE / "ci_decisions.py"))["decide"]
pages, gh_api = map(runpy.run_path(str(HERE / "gh_rest.py")).get, ("pages", "gh_api"))
FILES, Entry, committed, is_input, name_of = map(
    runpy.run_path(str(HERE / "proof_inputs.py")).get, ("FILES", "Entry", "committed", "is_input", "name_of")
)
# What proves, and what says that a proof need not be made.
JUDGING = (*FILES, "scripts/decisions/proof_record.tsv")

# The one run that proves for main: the commit that GitHub gives for it is the one that it checks out. The Pipeline
# calls the same workflow, and its run after a merge has no place here: it is a `workflow_run`, whose commit is the one
# before the merge (ADR-0062). The job has another name in the runs of a caller.
WORKFLOW, EVENT, JOB = ".github/workflows/rattle-proof.yml", "schedule", "proof"
# It is skipped when that job found a record, and so proved nothing itself.
KEEPS = "Keep the record"


def made_the_proof(job: Record) -> bool:
    """One attempt of a job says both: another attempt may have kept a record and then failed."""
    kept = any(step["name"] == KEEPS and step["conclusion"] == "success" for step in job.get("steps") or ())
    return job["name"] == JOB and job["conclusion"] == "success" and kept


def is_kept(gh: Gh, repository: str, name: str, origin: Record) -> bool:
    """Whether the run that left a record under that name proved these files. What costs a request is a function."""
    run = f"repos/{repository}/actions/runs/{origin['id']}"
    said = cache(lambda: json.loads(gh([run])))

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
        # The jobs of every attempt: one that was started again and succeeded has proved.
        proved=lambda: any(map(made_the_proof, pages(gh, f"{run}/jobs?filter=all", "jobs"))),
        same_files=same_files,
    )
    return answer == "kept"


def ask(gh: Gh, repository: str, name: str) -> int | None:
    """The run of main that spares this proof."""
    rows = pages(gh, f"repos/{repository}/actions/artifacts?name={name}", "artifacts")
    origins = (row["workflow_run"] for row in rows)
    kept = next((origin["id"] for origin in origins if is_kept(gh, repository, name, origin)), None)
    # A table alone spares nothing: without a run that was kept there is a proof to make, whatever it says.
    return kept if decide("proof_record", "proof", kept=kept is not None) == "done" else None


def judging(entries: Iterable[Any]) -> list[Any]:
    return [entry for entry in entries if entry.path in JUDGING]


def outputs(gh: Gh, repository: str, judged: Path) -> Iterator[str]:
    """The lines for the outputs of the step."""
    entries = committed(judged)
    if judging(entries) != judging(committed(HERE.parent)):
        raise ValueError("the commit changes what would say so")
    name = name_of(entries)
    yield f"record={name}"
    if (run := ask(gh, repository, name)) is not None:
        print(f"rattle: the run {run} of main has proved these very files", file=sys.stderr)
        yield f"run={run:d}"


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    try:
        for line in outputs(gh_api, os.environ["GITHUB_REPOSITORY"], Path(sys.argv[1])):
            print(line)
    except Exception as error:  # noqa: BLE001  (no failure of this question may stand for its answer)
        why = f"{type(error).__name__}: {error}"
        print(f"rattle: whether main has proved these files is not known, so they are proved ({why})", file=sys.stderr)

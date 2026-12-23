#!/usr/bin/env python3
"""Whether a run of main has proved the very files that a commit holds (ADR-0062).

    proof_record.py REPOSITORY   prints `done` when one has, else `needed`

ci_rattle.sh starts the copy that main holds, in a folder of its own, and only when the commit under judgement has the
same one: a change that is judged never says that it need not be.

Any run can leave an artifact of any name: a record only says which run to look at. GitHub says where that run comes
from, whether it made the proof itself, and the tree of its commit, whose inputs are named here as those of this one
are. What each of these decides is in decisions/proof_record.tsv, which a proved program printed (rattle/proof_record).
Whatever goes wrong, the answer is `needed`.

Sources: https://docs.github.com/en/rest/actions/artifacts#list-artifacts-for-a-repository
https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run
https://docs.github.com/en/rest/git/trees#get-a-tree
"""

from __future__ import annotations

import json
import os
import runpy
import sys
from collections.abc import Callable
from functools import cache
from pathlib import Path
from typing import Any

Record = dict[str, Any]
Gh = Callable[[list[str]], bytes]

HERE = Path(__file__).resolve().parent
# By their paths: an import would first take a folder or a compiled file of the same name.
decide = runpy.run_path(str(HERE / "ci_decisions.py"))["decide"]
pages, gh_api = map(runpy.run_path(str(HERE / "gh_rest.py")).get, ("pages", "gh_api"))
Entry, committed, is_input, name_of = map(
    runpy.run_path(str(HERE / "proof_inputs.py")).get, ("Entry", "committed", "is_input", "name_of")
)

# The one job that proves for main. It runs ci_rattle.sh and nothing else, so its success is that of the proof, and the
# commit that GitHub gives for a scheduled run is the one that it checks out. The run after a merge has no place here:
# it is a `workflow_run`, whose commit is the one before the merge (ADR-0062).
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


def ask(gh: Gh, repository: str, name: str) -> str:
    rows = pages(gh, f"repos/{repository}/actions/artifacts?name={name}", "artifacts")
    kept = any(is_kept(gh, repository, name, row["workflow_run"]) for row in rows)
    # A table alone spares nothing: without a run that was kept there is a proof to make, whatever it says.
    return "done" if kept and decide("proof_record", "proof", kept=kept) == "done" else "needed"


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    try:
        print(ask(gh_api, os.environ["GITHUB_REPOSITORY"], name_of(committed(Path(sys.argv[1])))))
    except Exception as error:  # noqa: BLE001  (no failure of this question may stand for its answer)
        why = f"whether main has proved these files is not known ({type(error).__name__})"
        print(f"rattle: {why}, so everything is proved", file=sys.stderr)
        print("needed")

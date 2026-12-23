#!/usr/bin/env python3
"""Whether a run on main has proved these very files already (ADR-0062, ADR-0064).

    proof_record.py RECORD      exit 0 when a run on main left the artifact RECORD, 1 when everything is to be proved

A pull request can leave an artifact of the same name, so the run that left it counts and not the name. Which run counts
and what follows are proved decisions (rattle/main_evidence): their table is read here. Without an answer of GitHub
everything is proved, and so it is without GITHUB_REPOSITORY, on a developer's machine.

Source: https://docs.github.com/en/rest/actions/artifacts#list-artifacts-for-a-repository
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from functools import cache
from pathlib import Path

# ci_rattle.sh starts this with `python3 -I`, which looks for modules in no folder of the repository. This folder comes
# last, so that none of its files stands for a module of Python.
sys.path.append(str(Path(__file__).resolve().parent))
from ci_decisions import decide  # noqa: E402
from tested_binary import Gh, Record, gh_api, pages  # noqa: E402


def counts(gh: Gh, actions: str, row: Record) -> bool:
    """Whether the run that left this artifact speaks for main."""
    run = row["workflow_run"]
    event = cache(lambda: json.loads(gh([f"{actions}/runs/{run['id']}"]))["event"])
    answer = decide(
        "main_evidence",
        "proof",
        expired=row["expired"],
        of_main=run["head_branch"] == "main",
        # A fork has a main as well.
        of_this_repository=run["head_repository_id"] == run["repository_id"],
        # A run of a pull request from main runs what the other branch holds.
        by_push=lambda: event() == "push",
        after_merge=lambda: event() == "workflow_run",
    )
    return answer == "counts"


def is_recorded(gh: Gh, repository: str | None, record: str) -> bool:
    found = None
    if repository:
        actions = f"repos/{repository}/actions"
        try:
            rows = pages(gh, f"{actions}/artifacts?name={record}", "artifacts")
            found = any(counts(gh, actions, row) for row in rows)
        except (subprocess.SubprocessError, OSError, ValueError, KeyError, TypeError) as error:
            why = f"GitHub doesn't say whether {record} is there ({type(error).__name__})"
            print(f"rattle: {why}, so everything is proved", file=sys.stderr)
    return decide("main_evidence", "work", answered=found is not None, found=found is True) == "spared"


if __name__ == "__main__":
    sys.exit(0 if is_recorded(gh_api, os.environ.get("GITHUB_REPOSITORY"), sys.argv[1]) else 1)

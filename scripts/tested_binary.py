#!/usr/bin/env python3
"""Take the binary that main's pipeline built and tested for this commit, instead of building it again (ADR-0061).

    tested_binary.py RUNNER DESTINATION

The `environment` job of the pipeline builds the release binary on a bare runner, starts it and keeps it as the artifact
`tested-binary-<runner>-<commit>`. A release leg on the same runner takes that file when all of this holds, and builds
otherwise (a platform the pipeline does not test, a tag set by hand on a commit that main never tested, an artifact past
its retention):

- the run is this repository's, on main, of one of the two workflows that keep such a file, and a pull request did not
  start it: a branch can change its own copy of a workflow, and so what it uploads;
- its `environment` job on that runner succeeded;
- the archive has the SHA-256 that GitHub recorded when the job uploaded it.

Which file is taken is a proved decision (rattle/main_evidence, ADR-0064); its table is read here.

It writes `found=true` or `found=false` to GITHUB_OUTPUT, and to the step summary the run that built the file or why there
is none. release.yml goes on to start, package and attest the file, as it does one it has built.

Sources: https://docs.github.com/en/rest/actions/artifacts#list-artifacts-for-a-repository
https://docs.github.com/en/rest/actions/artifacts#download-an-artifact
https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run
"""

from __future__ import annotations

import hashlib
import io
import json
import os
import subprocess
import sys
import zipfile
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

from ci_decisions import decide

Record = dict[str, Any]
Gh = Callable[[list[str]], bytes]

# The workflows of main that keep a tested binary: on a push, and after a merge.
PIPELINE, MERGED = ".github/workflows/pipeline.yml", ".github/workflows/pipeline-after-merge.yml"
# source: GitHub REST per_page maximum.
PER_PAGE = 100
# source: an archive of 45 MB takes seconds from a hosted runner; this finds a call that hangs.
CALL_SECONDS = 300


def gh_api(arguments: list[str]) -> bytes:
    return subprocess.run(["gh", "api", *arguments], capture_output=True, check=True, timeout=CALL_SECONDS).stdout


def pages(gh: Gh, path: str, key: str) -> Iterator[Record]:
    """Every record of a GitHub list, however many pages it has."""
    joint = "&" if "?" in path else "?"
    page = 1
    while True:
        rows = json.loads(gh([f"{path}{joint}per_page={PER_PAGE}&page={page}"]))[key]
        yield from rows
        if len(rows) < PER_PAGE:
            return
        page += 1


def ran_well(gh: Gh, repository: str, run: Record, runner: str) -> bool:
    """Whether the run tested its binary on this runner."""
    jobs = pages(gh, f"repos/{repository}/actions/runs/{run['id']}/jobs?filter=latest", "jobs")
    return any(
        decide(
            "main_evidence",
            "job",
            # A called workflow's jobs carry the calling job's name in front: `pipeline / environment (ubuntu-latest)`.
            of_the_runner=job["name"].split(" / ")[-1] == f"environment ({runner})",
            succeeded=job["conclusion"] == "success",
        )
        == "counts"
        for job in jobs
    )


def standing(gh: Gh, repository: str, row: Record, run: Record, runner: str) -> tuple[str, str]:
    """What the table says of the file of this run, and why it is not taken when it is not `tested`."""
    path, event = run.get("path", "").split("@")[0], run.get("event")
    owner = (run.get("head_repository") or {}).get("full_name")
    answer = decide(
        "main_evidence",
        "binary",
        expired=row["expired"],
        of_pipeline=path == PIPELINE,
        of_merged=path == MERGED,
        by_push=event == "push",
        by_workflow_run=event == "workflow_run",
        of_this_repository=owner == repository,
        of_main=run.get("head_branch") == "main",
        tested=lambda: ran_well(gh, repository, run, runner),
    )
    return answer, {
        "expired": "it is past its retention",
        "not_a_keeper": f"{run.get('path')} on {event} keeps no tested binary",
        "elsewhere": f"it ran on {owner} {run.get('head_branch')}, not on this main",
        "untested": f"its job environment ({runner}) did not succeed",
        "tested": "",
    }[answer]


def binary(archive: bytes, digest: str, name: str) -> bytes:
    """The one file of the archive, once the archive is the one GitHub recorded."""
    actual = "sha256:" + hashlib.sha256(archive).hexdigest()

    def names() -> list[str]:
        with zipfile.ZipFile(io.BytesIO(archive)) as packed:
            return packed.namelist()

    answer = decide(
        "main_evidence", "archive", as_recorded=actual == digest, holds_it_alone=lambda: names() == [name]
    )
    if answer == "altered":
        raise SystemExit(f"the archive is {actual}, GitHub recorded {digest}")
    if answer == "other_content":
        raise SystemExit(f"the archive holds {names()}, not {name} alone")
    with zipfile.ZipFile(io.BytesIO(archive)) as packed:
        return packed.read(name)


def tested(gh: Gh, repository: str, commit: str, runner: str, name: str) -> tuple[bytes | None, str]:
    """The binary main tested for this commit on this runner and the run that built it, or None and the reason."""
    artifact = f"tested-binary-{runner}-{commit}"
    reasons = []
    for row in pages(gh, f"repos/{repository}/actions/artifacts?name={artifact}", "artifacts"):
        run = json.loads(gh([f"repos/{repository}/actions/runs/{row['workflow_run']['id']}"]))
        answer, reason = standing(gh, repository, row, run, runner)
        if answer != "tested":
            reasons.append(f"{run['html_url']}: {reason}")
            continue
        archive = gh([f"repos/{repository}/actions/artifacts/{row['id']}/zip"])
        return binary(archive, row["digest"], name), run["html_url"]
    return None, "; ".join(reasons) or f"no artifact {artifact}"


def main(arguments: list[str], gh: Gh = gh_api) -> int:
    runner, destination = arguments[0], Path(arguments[1])
    # HEAD, not GITHUB_SHA: the commit whose files this job packages.
    commit = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    content, origin = tested(gh, os.environ["GITHUB_REPOSITORY"], commit, runner, destination.name)
    if content is None:
        line = f"{runner}: built here, because main's pipeline left no tested binary of {commit} ({origin})."
    else:
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(content)
        destination.chmod(0o755)
        line = f"{runner}: the binary that {origin} built and tested for {commit}, SHA-256 {hashlib.sha256(content).hexdigest()}."
    print(line)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"found={'false' if content is None else 'true'}\n")
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        summary.write(line + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))

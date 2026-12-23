#!/usr/bin/env python3
"""Whether the jobs of a run let its commit be merged, or tagged (ADR-0062, point 14).

    NEEDS='${{ toJSON(needs) }}' ci_admission.py

A job that says "merge" or that publishes a tag needs others: each has to have succeeded, and the commit that the proof
was of has to be the one that they tested. What GitHub says of them is read here, and `admission` of
decisions/tested_run.tsv decides. An output that a job did not set is empty, and no commit.
source: https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#needs-context
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import sys

# `python3 -I` leaves this folder out. After the standard library, no file of it can stand for a module of Python.
sys.path.append(str(Path(__file__).resolve().parent))
from ci_github import PostMergeError
from ci_steps import step

COMMIT = re.compile(r"[0-9a-f]{40}")


def not_green(needs):
    """The jobs that did not succeed, with what became of each. The two that name a commit are always asked for."""
    results = {**dict.fromkeys(("contract", "proof"), "not there"), **{name: job["result"] for name, job in needs.items()}}
    return {name: result for name, result in results.items() if result != "success"}


def named(needs, job, output):
    """The commit that a job names in one of its outputs, None when it names none."""
    said = needs.get(job, {}).get("outputs", {}).get(output, "")
    return said if COMMIT.fullmatch(said) else None


def admit(needs):
    red = not_green(needs)
    tested, proved = named(needs, "contract", "tested_sha"), named(needs, "proof", "commit")
    step(
        "tested_run",
        "admission",
        about=", ".join(f"{name} ({result})" for name, result in sorted(red.items())),
        some_job_not_green=bool(red),
        names_tested=tested is not None,
        names_proved=proved is not None,
        same_commit=tested == proved,
    )
    return tested


def main():
    try:
        tested = admit(json.loads(os.environ["NEEDS"]))
        answer, said = 0, f"admitted: every job is green on {tested}, and its decisions were proved"
    except PostMergeError as exc:
        answer, said = 1, f"refused: {exc}"
        print(f"::error::{exc}")
    print(said)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        summary.write(f"## {said[0].upper()}{said[1:]}\n")
    return answer


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""The systems the environment and install jobs of a run of the Pipeline are for (ADR-1133).

    ci_platforms.py ROOT   write `platforms`, a JSON list of runners, to GITHUB_OUTPUT

A pull request whose every changed path lies under an entry of ci.json's `docs_paths` runs those two jobs on Linux
alone. Any other event, any other change, an unreadable or cut-short file list keeps the three systems. The file list
is the pull request's, as the GitHub API gives it. ci.json is the one of the tested commit: a pull request that changes
it keeps the three systems, because ci.json is never a documentation path. The rule is the one by which the resolver
accepts the matrix afterwards, from the files of the default branch (ci_merge_policy.py).

Sources: Meta, "Predictive test selection" (engineering.fb.com, 2018): run what a change can fail, keep the exhaustive
run after it lands.
https://docs.github.com/en/rest/pulls/pulls#list-pull-requests-files (100 files per page, 3000 in all).
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import sys

from ci_github import GitHub, PostMergeError
from ci_merge_policy import changed_paths, linux_is_enough
from ci_resolver import RUNNERS

NOT_LISTED = "GitHub's list of files is cut short, or has a file without a usable name"


def listed(docs, records):
    """The changed paths, or None and the reason."""
    if not docs:
        return None, "ci.json names no docs_paths"
    try:
        paths = changed_paths(records())
    except PostMergeError as exc:
        return None, f"the file list could not be read ({exc})"
    return paths, NOT_LISTED if paths is None else ""


def select(event, docs, records):
    """The systems to run, and why. `records` asks GitHub for the files of the pull request."""
    paths, reason = listed(docs, records) if event == "pull_request" else (None, "not a pull request")
    if linux_is_enough(event == "pull_request", paths, lambda: docs):
        return RUNNERS[:1], f"all {len(paths)} changed paths lie under docs_paths"
    return RUNNERS, reason or "a changed path lies outside docs_paths"


def files_of_the_pull_request():
    path = f"/repos/{os.environ['GITHUB_REPOSITORY']}/pulls/{os.environ['PR_NUMBER']}/files"
    yield from GitHub(os.environ.get("GITHUB_TOKEN", "")).records(path)


def main(argv):
    document = json.loads((Path(argv[0]) / "ci.json").read_text(encoding="utf-8"))
    systems, reason = select(os.environ["EVENT_NAME"], document.get("docs_paths", []), files_of_the_pull_request)
    print(f"platforms: {', '.join(systems)} ({reason})")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
        out.write(f"platforms={json.dumps(systems)}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

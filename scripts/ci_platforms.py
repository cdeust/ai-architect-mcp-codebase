#!/usr/bin/env python3
"""The systems the environment and install jobs of a run of the Pipeline are for (ADR-1133).

    ci_platforms.py ROOT   write `platforms`, a JSON list of runners, to GITHUB_OUTPUT

A pull request whose every changed path lies under an entry of ci.json's `docs_paths` runs those two jobs on Linux
alone. Any other event and any other change keeps the three systems, and so does a checkout of which git cannot say
what changed. What the pull request changes is what the tested commit, its merge, changes in the first of its parents:
every path, however many (ci_git.py). ci.json is the one of the tested commit: a pull request that changes it keeps the
three systems, because ci.json is never a documentation path. The rule is the one by which the resolver accepts the
matrix afterwards, from the files of the default branch (ci_merge_policy.py).

Source: Meta, "Predictive test selection" (engineering.fb.com, 2018): run what a change can fail, keep the exhaustive
run after it lands.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys

# `python3 -I` leaves this folder out. After the standard library, no file of it can stand for a module of Python.
sys.path.append(str(Path(__file__).resolve().parent))
from ci_git import CHANGED, paths_in
from ci_merge_policy import linux_is_enough
from ci_resolver import RUNNERS

NOT_SAID = "git cannot say what the pull request changes"


def changed_in(root):
    """The paths that the commit checked out in ``root`` changes in its first parent, None when git cannot say."""
    done = subprocess.run(["git", *CHANGED, "HEAD^1", "HEAD"], cwd=root, capture_output=True)
    return None if done.returncode else paths_in(done.stdout)


def select(event, docs, changed):
    """The systems to run, and why. `changed` asks for the paths of the pull request."""
    of_a_pull_request = event == "pull_request"
    if not of_a_pull_request or not docs:
        paths, reason = None, "ci.json names no docs_paths" if of_a_pull_request else "not a pull request"
    else:
        paths = changed()
        reason = NOT_SAID if paths is None else "a changed path lies outside docs_paths"
    if linux_is_enough(of_a_pull_request, paths, lambda: docs):
        return RUNNERS[:1], f"all {len(paths)} changed paths lie under docs_paths"
    return RUNNERS, reason


def main(argv):
    document = json.loads((Path(argv[0]) / "ci.json").read_text(encoding="utf-8"))
    docs = document.get("docs_paths", [])
    systems, reason = select(os.environ["EVENT_NAME"], docs, lambda: changed_in(argv[0]))
    print(f"platforms: {', '.join(systems)} ({reason})")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
        out.write(f"platforms={json.dumps(systems)}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

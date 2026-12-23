#!/usr/bin/env python3
"""The review of a Dependabot pull request that is not low risk: whether to ask for it, and what it reads.

GitHub gives a run that Dependabot starts no secret of the repository, so claude-review.yml skips its pull requests.
The run that follows their Pipeline is started by `workflow_run`: it has the files of the default branch and its
secrets. claude-dependabot-review.yml makes the review there, before the resolver of the same run (ADR-0063).

  admit   the event of the run -> `head` and `pr_number` in GITHUB_OUTPUT when the review is all that the merge lacks
  input   PR, HEAD_SHA -> review-input/pr.diff and review-input/pins.txt; `ready=true` when they are of that head

Nothing of the pull request is checked out or run: its diff is text.
"""

from __future__ import annotations

import os
from pathlib import Path
import re
import sys
from urllib.parse import quote

from ci_github import PostMergeError, full_sha
from ci_merge_policy import _is_low_risk, _no_open_thread
from ci_resolver import _open_for_merge, _pr_identity, _pull_request, _source_run, run

DEPENDABOT = ("dependabot[bot]", "Bot")
# A line that the diff adds and that pins an action to a commit, with the version that its comment names.
PIN = re.compile(
    r"^\+\s*(?:-\s+)?uses:\s*[\"']?([\w.-]+/[\w.-]+)(?:/[\w./-]+)?@([0-9a-f]{40})[\"']?\s*#\s*(\S+)", re.M
)


def admit(event, repository, api):
    """What to review, or why nothing is; a reason that holds the merge anyway costs no review."""
    source = _source_run(event, repository, api)
    number, pr = _pull_request(source, repository, api)
    user = pr.get("user") or {}
    if (user.get("login"), user.get("type")) != DEPENDABOT:
        return {"reason": "not a pull request of Dependabot"}
    if pr.get("merged") is True:
        return {"reason": "already merged"}
    _open_for_merge(pr)
    if _is_low_risk(pr, repository, api):
        return {"reason": "a low-risk dependency update needs no review"}
    _no_open_thread(number, repository, api)
    return {"head": source["head_sha"], "pr_number": number, "reason": "the merge lacks its review"}


def pins(diff, api):
    """One line for each action that the diff pins: whether the version it names is the commit it runs."""
    for action, commit, version in sorted(set(PIN.findall(diff))):
        try:
            named = full_sha(api.request("GET", f"/repos/{action}/commits/{quote(version, safe='')}").get("sha"))
        except PostMergeError as exc:
            yield f"UNKNOWN  {action}@{commit} # {version}: {exc}"
            continue
        verdict = "SAME     " if named == commit else "DIFFERENT"
        yield f"{verdict} {action}@{commit} # {version}: {version} is commit {named}"


def write_input(repository, api, directory):
    number, head = int(os.environ["PR"]), full_sha(os.environ["HEAD_SHA"])
    path = f"/repos/{repository}/pulls/{number}"
    diff = api.diff(path)
    # Read after the diff: the diff is of this head only if the head is still this one.
    _pr_identity(api.request("GET", path), repository, head)
    directory.mkdir()
    (directory / "pr.diff").write_text(diff, encoding="utf-8")
    (directory / "pins.txt").write_text("".join(f"{line}\n" for line in pins(diff, api)), encoding="utf-8")
    return {"ready": "true"}


COMMANDS = {
    "admit": admit,
    "input": lambda _event, repository, api: write_input(repository, api, Path("review-input")),
}


if __name__ == "__main__":
    sys.exit(run(COMMANDS[sys.argv[1]]))

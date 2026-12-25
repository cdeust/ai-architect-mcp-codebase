#!/usr/bin/env python3
"""Read the result of a review of a pull request, which its publisher kept as an artifact (ADR-0065).

The reviewer has no shell and sees no comment, so it cannot know the Blockers of the review before it. The job that
publishes a review keeps its result, whole, as the artifact `claude-review-result-<attempt>` of its run
(scripts/ci_review_publish.py); the next review reads it here. The run is one the budget found: a run of the
default branch's file, bound to this pull request by its title, so no pull request writes what is read. Each attempt of
a run has its own, and none is written over: what a later review was given stays what it was given.

  {"attempts": [<number>, …],
                            the attempts of the run whose review it is the result of: the one that wrote it, and each
                            one before it that answered the same input, whose answers it holds
   "head": <commit>,        the commit that review read
   "complete": <bool>,      whether the next review can start from it: the pull request was read whole, by this review
                            or by those before it, and the Blockers below are all that is open
   "blockers": [{"file", "line", "title", "description"}, …],
   "taken": [{"run", "attempt"}, …],
                            the reviews it answers for: it was given their result, or that of a review that was
   "told": [{"run", "attempt"}, …],
                            the reviews whose result is lost, and of which it said so in a published comment, or one
                            of those it answers for did
   "files": [{"path", "was", "status", "mode", "blob", "old_mode", "old_blob", "shown"}, …]}
                            each file the pull request changed (ci_review_git.py, `Change`), and whether its lines were
                            shown to a session, of that review or of those it started from

The files are what the writer of its input recorded when it wrote it. Nothing works them out again afterwards: the
program may have changed since, and would then say what that review should have been shown, not what it was.

An artifact that is absent or past its retention, or that has another shape, is no result. That is told as such, and
is no result without a Blocker: ci_review_later.py says what the next review does then. Only the standard library.

Sources: https://docs.github.com/en/rest/actions/artifacts#list-workflow-run-artifacts
https://docs.github.com/en/rest/actions/artifacts#download-an-artifact
"""

from __future__ import annotations

import io
import json
import zipfile
from collections.abc import Callable
from typing import Any

NAME = "claude-review-result-"
FILE = "result.json"
PER_PAGE = 100  # source: https://docs.github.com/en/rest/actions/artifacts#list-workflow-run-artifacts, the maximum
REVIEW = {"run": int, "attempt": int}
BLOCKER = {"file": str, "line": int, "title": str, "description": str}
CHANGE = {name: str for name in ("path", "was", "status", "mode", "blob", "old_mode", "old_blob")} | {"shown": bool}

Gh = Callable[[list[str]], bytes]
Result = dict[str, Any]


def rows(value: Any, fields: dict[str, type]) -> bool:
    """Whether this is a list of objects that each have these fields, of these types."""
    return isinstance(value, list) and all(
        isinstance(one, dict) and all(type(one.get(key)) is kind for key, kind in fields.items()) for one in value
    )


def valid(result: Any, head: str) -> bool:
    """Whether this is the result of the review of this commit, in the shape its publisher writes."""
    if not isinstance(result, dict) or result.get("head") != head or type(result.get("complete")) is not bool:
        return False
    attempts = result.get("attempts")
    if not isinstance(attempts, list) or not all(type(attempt) is int for attempt in attempts):
        return False
    if not all(rows(result.get(name), REVIEW) for name in ("taken", "told")):
        return False
    return rows(result.get("blockers"), BLOCKER) and rows(result.get("files"), CHANGE)


def kept(gh: Gh, repo: str, run: int) -> dict[int, int]:
    """The artifact of each result this run kept that GitHub still has, by the attempt that wrote it."""
    asked = f"repos/{repo}/actions/runs/{run}/artifacts?per_page={PER_PAGE}"
    jq = f'.artifacts[] | select(.expired == false and (.name | startswith("{NAME}"))) | {{id, name}}'
    text = gh([asked, "--paginate", "--jq", jq]).decode()
    # Any run can leave an artifact, and name it with a character that splitlines() takes for the end of a line.
    listed = [json.loads(line) for line in text.split("\n") if line.strip()]
    named = [(one["name"].removeprefix(NAME), one["id"]) for one in listed]
    return {int(attempt): artifact for attempt, artifact in named if attempt.isdecimal()}


def read(gh: Gh, repo: str, artifact: int, head: str) -> Result | None:
    """The result of a review of `head` that this artifact holds, or None."""
    try:
        with zipfile.ZipFile(io.BytesIO(gh([f"repos/{repo}/actions/artifacts/{artifact}/zip"]))) as archive:
            result = json.loads(archive.read(FILE))
    except (zipfile.BadZipFile, KeyError, ValueError):
        return None
    return result if valid(result, head) else None

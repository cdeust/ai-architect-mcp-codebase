#!/usr/bin/env python3
"""Read the result of a review of a pull request, which its publisher kept as an artifact (ADR-0064).

The reviewer has no shell and sees no comment, so it cannot know the Blockers of the review before it. The job that
publishes a review keeps its result, whole, as the artifact `claude-review-result` of its run
(.github/claude-review/publish.py); the next review reads it here. The run is the one the budget counted: a run of the
default branch's file, bound to this pull request by its title, so no pull request writes what is read.

  {"head": <commit>,        the commit that review read
   "base": <commit>,        the commit its diff started from
   "complete": <bool>,      whether the next review can start from it: the pull request was read whole, by this review
                            or by those before it, and the Blockers below are all that is open
   "blockers": [{"file", "line", "title", "description"}, …],
   "lost": [<run>, …]}      the earlier reviews whose result could not be read, as long as no published review said so

An artifact that is absent or past its retention, or that has another shape, is no result. That is told as such, and
is no result without a Blocker: ci_review_later.py says what the next review does then. Only the standard library.

Sources: https://docs.github.com/en/rest/actions/artifacts#list-workflow-run-artifacts
https://docs.github.com/en/rest/actions/artifacts#download-an-artifact
"""

from __future__ import annotations

import io
import json
import re
import zipfile
from collections.abc import Callable
from typing import Any

NAME = "claude-review-result"
FILE = "result.json"
SHA = re.compile(r"[0-9a-f]{40}")
FIELDS = {"file": str, "line": int, "title": str, "description": str}

Gh = Callable[[list[str]], bytes]
Result = dict[str, Any]


def valid(result: Any, head: str) -> bool:
    """Whether this is the result of the review of this commit, in the shape its publisher writes."""
    if not isinstance(result, dict) or result.get("head") != head or type(result.get("complete")) is not bool:
        return False
    if not isinstance(result.get("base"), str) or not SHA.fullmatch(result["base"]):
        return False
    blockers, lost = result.get("blockers"), result.get("lost")
    if not isinstance(lost, list) or any(type(run) is not int for run in lost):
        return False
    return isinstance(blockers, list) and all(
        isinstance(blocker, dict) and all(type(blocker.get(key)) is kind for key, kind in FIELDS.items())
        for blocker in blockers
    )


def newest(gh: Gh, repo: str, run: str) -> int | None:
    """The last artifact of this name the run kept, or None when it has none that can be read."""
    text = gh([f"repos/{repo}/actions/runs/{run}/artifacts?name={NAME}", "--jq", ".artifacts[] | {id, name, expired}"])
    kept = [json.loads(line) for line in text.decode().splitlines() if line.strip()]
    ids = [one["id"] for one in kept if one.get("name") == NAME and one.get("expired") is False]
    return max(ids, default=None)


def read(gh: Gh, repo: str, run: str, head: str) -> Result | None:
    """The result of the review of `head` that this run made, or None."""
    artifact = newest(gh, repo, run)
    if artifact is None:
        return None
    try:
        with zipfile.ZipFile(io.BytesIO(gh([f"repos/{repo}/actions/artifacts/{artifact}/zip"]))) as archive:
            result = json.loads(archive.read(FILE))
    except (zipfile.BadZipFile, KeyError, ValueError):
        return None
    return result if valid(result, head) else None

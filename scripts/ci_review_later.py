#!/usr/bin/env python3
"""Find what a later review of a pull request starts from, and what is left for it to read (ADR-0064, ADR-1119).

A review starts from the last one that gave a result (ci_review_earlier.py): the commit it read, what it was shown of
each file, and the Blockers it left open. The reviews are those the budget counted, the newest first (REVIEWS). One
whose result cannot be read may have left Blockers nobody knows: it is `lost`, never taken for one that found nothing.
Then the search goes on to the review before it, whose Blockers are carried on, the whole pull request is read again,
and the publisher blocks and says why. The review that does so is a new start: it has read everything, so the next one
does not look past it. As long as none has said it in a published comment, its result names the runs that are lost, and
the next review takes them up: it reads their result again, since the way out is to run them again, and is told of those
still lost.

What is left to read is decided for each file (ci_review_decisions.py, `reading`) on the two versions its diff goes
between, at that review and now. The diff between the two heads would not do: `git merge -s ours`, or a revert that
comes by the base branch, changes what the pull request does and no byte of its head. The versions then, and whether
their lines were shown to a session, are what the last result records (`recorded`). They are not worked out again: git
would give the change, and this program what it would show of it today, which is not what that review was shown.

A file the pull request changed then and no longer changes is read too, as what was pushed: a Blocker may rest on it.
Where that cannot be shown, the whole pull request is read again.

Only the standard library.
"""

from __future__ import annotations

import importlib.util
import json
import re
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any, NamedTuple


def _beside(name: str) -> Any:
    """A file beside this one, loaded by its path; the one that is loaded already, when it is, so that both speak of
    the same exceptions."""
    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
        sys.modules[name] = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(sys.modules[name])
    return sys.modules[name]


decisions = _beside("ci_review_decisions")
git_module = _beside("ci_review_git")
shown_module = _beside("ci_review_shown")
earlier_module = _beside("ci_review_earlier")

Gh = Callable[[list[str]], bytes]
SHA = re.compile(r"[0-9a-f]{40}")
# Why a later review reads the whole pull request again, by the fact of `decisions.scope` that does not hold.
WHOLE_AGAIN = {
    "result_whole": "no review before kept a result of the whole pull request",
    "results_known": "the result of a review before cannot be read",
    "pushed_known": "git does not give what was pushed since the last review",
    "pushed_shown": "what was pushed since the last review cannot be shown",
    "head_moved": "this head is the one the last review read",
}


class Left(NamedTuple):
    """The files a later review reads, the diff of each, the paths of those whose whole change is given, and whether
    they can all be shown."""

    changes: list[Any]
    sections: list[bytes]
    whole: set[str]
    shown: bool


class Later(NamedTuple):
    """What the reviews before left: the Blockers still open, the runs whose result cannot be read, the commit the
    last one read, and what is left to read since; None for the whole again, with the reason."""

    blockers: list[dict[str, Any]]
    lost: list[int]
    since: str
    left: Left | None
    why: str


FIRST = Later([], [], "", None, "")


def reviews_of(env: Any) -> list[tuple[str, int]]:
    """The head and the run of each review the budget counted, the newest first."""
    try:
        made = json.loads(env.get("REVIEWS", "[]"))
        found = [(one["head"], one["run"]) for one in made]
        if isinstance(made, list) and all(SHA.fullmatch(head) and type(run) is int for head, run in found):
            return found
    except (ValueError, TypeError, KeyError):
        pass
    raise SystemExit("REVIEWS does not name the head and the run of each review")


def last_result(gh: Gh, repo: str, reviews: list[tuple[str, int]]) -> tuple[dict[str, Any] | None, list[int]]:
    """The result of the last review that has one, and the runs whose result cannot be read: those after it, and those
    it names, unless they give one now, whose Blockers are then open too."""
    lost = []
    for head, run in reviews:
        result = earlier_module.read(gh, repo, str(run), head)
        if result is not None:
            return with_named(gh, repo, dict((run, head) for head, run in reviews), result, lost)
        lost.append(run)
    return None, lost


def with_named(
    gh: Gh, repo: str, heads: dict[int, str], result: dict[str, Any], lost: list[int]
) -> tuple[dict[str, Any], list[int]]:
    """This result and these losses, with what the runs it names as lost give now. A run may name others in turn."""
    blockers, lost, named = list(result["blockers"]), list(lost), list(result["lost"])
    for run in named:  # it grows as it is read
        found = earlier_module.read(gh, repo, str(run), heads[run]) if run in heads else None
        if found is None:
            lost.append(run)
            continue
        blockers += [one for one in found["blockers"] if one not in blockers]
        named += [one for one in found["lost"] if one not in named]
    return {**result, "blockers": blockers}, lost


def recorded(whole: Any, left: Left | None) -> list[dict[str, Any]]:
    """What this review was shown of the pull request, for its result: each change, and whether its lines were shown,
    here or before; `left` is None when the whole was given."""
    hidden = whole.showing(decisions.NAMED, decisions.CUT)
    return [
        {
            **change._asdict(),
            "shown": decisions.seen(
                given_whole=left is None or change.path in left.whole, lines_shown=change.path not in hidden
            ),
        }
        for change in whole.changes
    ]


def record_of(result: dict[str, Any]) -> dict[str, tuple[Any, bool]]:
    """What the last review was shown, by path: the change of the file, and whether its lines were shown."""
    fields = git_module.Change._fields
    return {one["path"]: (git_module.Change(*(one[name] for name in fields)), one["shown"]) for one in result["files"]}


def unread(whole: Any, record: dict[str, tuple[Any, bool]], pushed: Any) -> Left:
    """What the last review has not read of the pull request. `record` is what it was shown, `pushed` what differs
    between its head and this one."""
    since = {change.path: (change, section) for change, section in zip(pushed.changes, pushed.sections)}
    hidden = pushed.showing(decisions.NAMED, decisions.CUT)
    left, given = [], set()
    for change, section in zip(whole.changes, whole.sections):
        (before, before_shown), after = record.get(change.path, (None, False)), since.get(change.path)
        says = decisions.reading(
            before_shown=before_shown,
            same_change=before == change,
            same_base=before is not None
            and (before.was, before.old_mode, before.old_blob) == (change.was, change.old_mode, change.old_blob),
            modified_since=after is not None and after[0].status == "M",
            pushed_shown=change.path not in hidden,
        )
        if says == decisions.WHOLE:
            given.add(change.path)
        if says != decisions.READ:
            left.append(after if says == decisions.PUSHED else (change, section))
    now, once = {change.path for change in whole.changes}, shown_module.paths([change for change, _ in record.values()])
    gone = [
        path
        for path, (change, _) in since.items()
        if path not in now and not once.isdisjoint((change.path, change.was))
    ]
    left += [since[path] for path in gone]
    changes, sections = [change for change, _ in left], [section for _, section in left]
    shown = shown_module.clean(changes, sections) and pushed.showing(decisions.CUT).isdisjoint(gone)
    return Left(changes, sections, given, shown)


def left_since(git: Any, env: Any, whole: Any, result: dict[str, Any]) -> Left | None:
    """What is left to read since the review of this result; None when git does not hold its commit any more."""
    try:
        git.fetch(env["GITHUB_SERVER_URL"], env["GH_REPO"], env["GH_TOKEN"], [result["head"]])
    except git_module.Failed:
        return None
    return unread(whole, record_of(result), shown_module.compared(git, result["head"], env["HEAD_SHA"]))


def later(gh: Gh, git: Any, env: Any, whole: Any) -> Later:
    """What this review takes from those before it."""
    reviews = reviews_of(env)
    if not reviews:
        return FIRST
    result, lost = last_result(gh, env["GH_REPO"], reviews)
    known = result is not None
    moved = known and result["head"] != env["HEAD_SHA"]
    left = left_since(git, env, whole, result) if moved else None
    facts = {
        "result_whole": known and result["complete"],
        "results_known": not lost,
        "pushed_known": left is not None or not moved,  # nothing was pushed, and that is known
        "pushed_shown": left is None or left.shown,
        "head_moved": moved or not known,  # no head was read, that this one could be
    }
    blockers = [{"id": rank, **blocker} for rank, blocker in enumerate(result["blockers"], 1)] if known else []
    if decisions.scope(**facts) == decisions.SINCE:
        return Later(blockers, lost, result["head"], left, "")
    missing = "; ".join(WHOLE_AGAIN[name] for name, holds in facts.items() if not holds)
    return Later(blockers, lost, "", None, f"the whole pull request is read again: {missing}")

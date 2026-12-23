#!/usr/bin/env python3
"""Find what a later review of a pull request starts from, and what is left for it to read (ADR-0065, ADR-1119).

A review is what one attempt of a run answered. It is given the result (ci_review_earlier.py) of every review the
budget found (REVIEWS) that no other one answers for: the Blockers of all of them, and what the newest of them was shown
of each file. A result names the reviews it answers for (`taken`), since no order of time says that: a run whose session
is started again answers last, and still for the input it had. So a Blocker leaves this list only by a review that was
given it.

A review whose result cannot be read may have left Blockers nobody knows: it is `lost`, never taken for one that found
nothing. The whole pull request is read again, and the publisher blocks and says why. The review that does so is a new
start: its result says which are lost (`told`), and the next one is not told again, as long as they stay lost. The way
out is to run them again, and the Blockers of one that gives its result are open like any other. A review that was not
published has told nobody.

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
import math
import re
import sys
from collections.abc import Callable
from functools import cache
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
    "result_whole": "a review before did not read the whole pull request, or kept no result",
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


class Review(NamedTuple):
    """One attempt of one run that made a review."""

    run: int
    attempt: int


class Before(NamedTuple):
    """What the reviews before left: the newest result that is open (None without one), whether all that are open are
    of the whole pull request, the Blockers they leave, the reviews whose result is lost, and what the result of this
    review is to name: the reviews it answers for, and those already said to be lost."""

    last: dict[str, Any] | None = None
    whole: bool = False
    blockers: list[dict[str, Any]] = []
    lost: list[Review] = []
    taken: list[Review] = []
    told: list[Review] = []

    def named(self) -> dict[str, list[dict[str, int]]]:
        """The reviews of each kind, for the publisher and for the result."""
        return {name: [one._asdict() for one in getattr(self, name)] for name in ("taken", "told", "lost")}


class Later(NamedTuple):
    """What this review takes from those before: what they left, the commit the last one read, and what is left to read
    since; None for the whole again, with the reason."""

    before: Before
    since: str
    left: Left | None
    why: str


FIRST = Later(Before(), "", None, "")


def reviews_of(env: Any) -> dict[Review, str]:
    """The head of each review the budget found, the newest run first."""
    try:
        made = json.loads(env.get("REVIEWS", "[]"))
        found = {Review(one["run"], one["attempt"]): one["head"] for one in made}
        numbers = all(type(number) is int for review in found for number in review)
        if isinstance(made, list) and numbers and all(SHA.fullmatch(head) for head in found.values()):
            return dict(sorted(found.items(), reverse=True))
    except (ValueError, TypeError, KeyError):
        pass
    raise SystemExit("REVIEWS does not name the head, the run and the attempt of each review")


def reviews_in(rows: list[dict[str, int]]) -> set[Review]:
    return {Review(one["run"], one["attempt"]) for one in rows}


def results_of(gh: Gh, repo: str, reviews: dict[Review, str]) -> dict[Review, dict[str, Any]]:
    """The result of each review that can be read, but for one that another result answers for, which nobody asks for.
    An attempt that only published again kept the same answers: its result is the one of the review before it, and the
    last that can be read counts."""
    found, taken, later_one = {}, set(), None
    kept = cache(lambda run: earlier_module.kept(gh, repo, run))
    for review, head in reviews.items():
        same_run = later_one is not None and later_one.run == review.run
        until, later_one = (later_one.attempt if same_run else math.inf), review
        if review in taken:
            continue
        for attempt in sorted((n for n in kept(review.run) if review.attempt <= n < until), reverse=True):
            result = earlier_module.read(gh, repo, kept(review.run)[attempt], head)
            if result is not None:
                found[review] = result
                taken |= reviews_in(result["taken"])
                break
    return found


def gathered(gh: Gh, repo: str, reviews: dict[Review, str]) -> Before:
    """What these reviews left, from the results they kept."""
    results = results_of(gh, repo, reviews)
    taken = {one for result in results.values() for one in reviews_in(result["taken"])}
    told = {one for result in results.values() for one in reviews_in(result["told"])}
    says = {
        review: decisions.standing(taken_up=review in taken, readable=review in results, loss_told=review in told)
        for review in reviews
    }
    left = [(review, results[review]) for review in reviews if says[review] == decisions.OPEN]
    # Two reviews of one run that are both open had the same input: the later one is a session run again. What it says of
    # that input counts.
    last_answers = {review.run: result["complete"] for review, result in reversed(left)}
    blockers = {json.dumps(one, sort_keys=True): one for _, result in left for one in result["blockers"]}
    return Before(
        last=left[0][1] if left else None,
        whole=bool(left) and all(last_answers.values()),
        blockers=[{"id": rank, **blocker} for rank, blocker in enumerate(blockers.values(), 1)],
        lost=[review for review in reviews if says[review] == decisions.LOST],
        taken=sorted(taken | set(results)),
        told=sorted(told),
    )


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
    before = gathered(gh, env["GH_REPO"], reviews)
    result = before.last
    known = result is not None
    moved = known and result["head"] != env["HEAD_SHA"]
    left = left_since(git, env, whole, result) if moved else None
    facts = {
        "result_whole": before.whole,
        "results_known": not before.lost,
        "pushed_known": left is not None or not moved,  # nothing was pushed, and that is known
        "pushed_shown": left is None or left.shown,
        "head_moved": moved or not known,  # no head was read, that this one could be
    }
    if decisions.scope(**facts) == decisions.SINCE:
        return Later(before, result["head"], left, "")
    missing = "; ".join(WHOLE_AGAIN[name] for name, holds in facts.items() if not holds)
    return Later(before, "", None, f"the whole pull request is read again: {missing}")

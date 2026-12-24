"""The pins of the actions that the workflows run, and which change of one is an update of the action (ADR-0063).

A workflow runs an action at a commit, and names beside it the version that the commit is said to be of:
`uses: owner/name@COMMIT # v1.2.3`. GitHub runs the commit and reads nothing of the version. So a pin says nothing by
itself of what it runs, and GitHub is asked: the commit of the tag of that version, and never of a branch or of a commit
that has its name. A script that merges asks with its own client, for what judges pull requests (`updates_alone`); the
reviewer, which has no network, is given what GitHub said for every pin that a pull request writes
(ci_review_input.py).

What the answers amount to is in the proved table `action_update`: `pin`, for one pin, `difference`, for one place that
a merge changes, and `differences`, for all of them together, however many they are.

Only the standard library.
source: https://docs.github.com/en/rest/commits/commits#get-a-commit. Asked of this repository on 23 December 2026:
`refs/tags/v0.8.2`, a tag of a commit, and `refs/tags/v0.16.0`, a tag with a message, each give their commit;
`refs/tags/main` and `refs/tags/` before the SHA of a commit are refused, HTTP 422, where `main` alone and that SHA
alone give a commit; `tags/v0.16.0` is refused too.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable
import json
import re
from typing import Any, NamedTuple

from ci_decisions import decide
from ci_github import PostMergeError, Refused, full_sha

SAME = "same"
DIFFERENT = "different"
UPDATE = "update"
UPDATES_ALONE = "updates_alone"
# Where GitHub runs actions.
# source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax
WORKFLOWS = ".github/workflows/"
# A line of a workflow that pins an action, whole: nothing of it is left out of the comparison. The version is the name
# of a tag, of numbers alone after its `v`. A name of dots alone would be a step in the path of the request.
# source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idstepsuses
PINNED = re.compile(
    r"(?P<lead> *(?:- )?uses: )"
    r"(?P<repository>[A-Za-z0-9-]+/(?!\.{1,2}[/@])[A-Za-z0-9_.-]+)(?P<path>(?:/[A-Za-z0-9_.-]+)*)"
    r"@(?P<commit>[0-9a-f]{40}) # (?P<version>v?[0-9]+(?:\.[0-9]+)*)"
)
# What a line gives to run, in any other form, but for a workflow or an action of this repository itself.
RUN = re.compile(r"\s*(?:-\s+)?[\"']?uses[\"']?\s*:\s*[\"']?(?!\./)(?P<what>[^\s\"'#]+)")
# How GitHub says that a repository has no such tag, or that there is none of that name.
# source: https://docs.github.com/en/rest/commits/commits#get-a-commit, "HTTP response status codes"
NOT_THERE = (404, 422)
# The commit that GitHub names for a request, or None and why there is none.
Ask = Callable[[str], tuple[str | None, str]]


class Pin(NamedTuple):
    lead: str
    repository: str
    path: str
    commit: str
    version: str

    @property
    def action(self) -> str:
        return self.repository + self.path


def pin_of(line: str) -> Pin | None:
    """The pin that a line is, None when it is anything else."""
    found = PINNED.fullmatch(line)
    return Pin(**found.groupdict()) if found else None


def unread(line: str) -> str | None:
    """What a line runs when it is no pin whose version can be asked, None when it is one or runs nothing."""
    found = None if pin_of(line) else RUN.match(line)
    return found["what"] if found else None


def _numbers(version: str) -> list[tuple[int, str]]:
    """The numbers of a version, in an order that is theirs whatever their length; 1, 1.0 and 1.0.0 are the same."""
    parts = [part.lstrip("0") for part in version.removeprefix("v").split(".")]
    while parts and not parts[-1]:
        parts.pop()
    return [(len(part), part) for part in parts]


def is_later(version: str, before: str) -> bool:
    """source: https://semver.org/#spec-item-11, on the numbers of a release; a version of another form is no pin."""
    return _numbers(version) > _numbers(before)


class Commits:
    """The commit that GitHub names for each version, asked once for all the pins that name it."""

    def __init__(self, ask: Ask) -> None:
        self.ask = ask
        self.told: dict[str, tuple[str | None, str]] = {}

    def _answer(self, pin: Pin) -> tuple[str | None, str]:
        path = f"repos/{pin.repository}/commits/refs/tags/{pin.version}"
        if path not in self.told:
            self.told[path] = self.ask(path)
        return self.told[path]

    def says(self, pin: Pin) -> str:
        """`same` when the commit of the pin is the one of its version, `different`, or `unknown`."""
        commit, _ = self._answer(pin)
        return decide("action_update", "pin", answered=commit is not None, same_commit=commit == pin.commit)

    def words(self, pin: Pin) -> str:
        """What a reader is told of the pin; every byte of it is of a pin, of GitHub's answer or written here."""
        commit, why = self._answer(pin)
        said = self.says(pin)
        if said == SAME:
            return f"{pin.commit} is the commit of {pin.version}"
        if said == DIFFERENT:
            return f"{pin.version} is the commit {commit}, and the pin runs {pin.commit}"
        return f"GitHub names no commit for {pin.version} ({why})"


def difference(before: Pin | None, after: Pin | None, commits: Commits) -> str:
    """What a merge does where these two stand at the same place: `update`, or `rewrite` for anything else."""
    both = before is not None and after is not None
    return decide(
        "action_update",
        "difference",
        pins=both and before.lead == after.lead,
        same_action=lambda: before.action == after.action,
        later=lambda: is_later(after.version, before.version),
        of_the_version=lambda: commits.says(after) == SAME,
    )


def _why_no_update(before: Pin | None, after: Pin | None, commits: Commits) -> str:
    """What the owner is told of a pin that is no update; nothing where no pin takes the place of another."""
    if before is None or after is None:
        return ""
    if before.action != after.action:
        return f"{after.action} takes the place of {before.action}"
    if not is_later(after.version, before.version):
        return f"{after.action} {after.version} is no later version than {before.version}"
    return f"{after.action}: {commits.words(after)}"


class Place(NamedTuple):
    """A place where the two sides of a merge differ: the file, and the pins of the two lines that stand there, None
    for a line that is no pin and for a difference that is not of a line."""

    name: str
    before: Pin | None = None
    after: Pin | None = None


class Change(NamedTuple):
    """What differs between two commits, or trees: the names that `judges_changed` gives, and the repository of git
    (ci_git.py) that has the two."""

    git: Any
    before: str
    after: str
    names: Iterable[str]


def _places(change: Change, name: str) -> list[Place]:
    """Where the two versions of a file differ, a line beside the line of the same number. GitHub runs the actions of a
    workflow, so only there is a line the pin of one: any other name is one place, where nothing is pinned."""
    git, sides = change.git, (change.before, change.after)
    if not (name.startswith(WORKFLOWS) and all(git.is_plain(side, name) for side in sides)):
        return [Place(name)]
    before, after = (git.content(side, name).split(b"\n") for side in sides)
    if len(before) != len(after):
        return [Place(name)]
    # A byte that is not ASCII is in no pin, and neither is what stands for it here.
    pairs = [pair for pair in zip(before, after) if pair[0] != pair[1]]
    return [Place(name, *(pin_of(line.decode("ascii", errors="replace")) for line in pair)) for pair in pairs]


def _asked_of(api: Any) -> Ask:
    """How a script that merges asks GitHub for a commit. Of a version that GitHub does not know the owner decides; when
    GitHub does not answer, or refuses to say, nothing is known, and the run ends in red."""

    def ask(path: str) -> tuple[str | None, str]:
        try:
            answer = api.request("GET", f"/{path}")
        except Refused as exc:
            if exc.status not in NOT_THERE:
                raise
            return None, str(exc)
        try:
            return full_sha(answer.get("sha") if isinstance(answer, dict) else None), ""
        except PostMergeError as exc:
            return None, str(exc)

    return ask


class Updates(NamedTuple):
    """What the differences are together."""

    # Each of them is the update of an action, or there is none.
    alone: bool
    # The files where one is something else, then why each pin among those is no update.
    about: str
    # Each action that a line gives another version of, with that version and its commit.
    told: list[str]


def updates_alone(change: Change, api: Any) -> Updates:
    """Whether all that a change does to what it names is the update of actions. Git is asked what no file but a
    workflow holds."""
    commits = Commits(_asked_of(api))
    places = [place for name in change.names for place in _places(change, name)]
    others = [one for one in places if difference(one.before, one.after, commits) != UPDATE]
    # A name is a text of the pull request: written as JSON, no byte of it ends the line.
    names = dict.fromkeys(json.dumps(one.name) for one in sorted(others, key=lambda one: one.name))
    whys = dict.fromkeys(why for one in others if (why := _why_no_update(one.before, one.after, commits)))
    return Updates(
        alone=decide("action_update", "differences", some_rewrite=bool(others)) == UPDATES_ALONE,
        about="; ".join([", ".join(names), *whys]),
        told=sorted({f"{one.after.action} {one.after.version}, {one.after.commit}" for one in places if one.after}),
    )

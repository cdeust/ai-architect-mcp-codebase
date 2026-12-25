"""What lets a pull request merge without a review: a low-risk dependency update; what it touches; whether each finding
of a person is settled; and whether the state of the pull request, or a person's word on it, holds the merge.

The other way is the review of its head (ci_review_gate.py). The resolver (ci_resolver.py) asks these questions with its
own client, from the files of the default branch.
"""

from __future__ import annotations

import base64
from functools import cache
import json
import re

from ci_decisions import decide
from ci_github import PostMergeError, Unanswered, data_of, require
from ci_review_runs import DEPENDABOT
from ci_steps import step

# What a table answers of a row that is evidence.
COUNTS = "counts"


def _identity(pr, repository, head):
    """The facts of the pull request that a tested commit is to be the head of."""
    base = pr.get("base", {})
    return {
        "from_here": pr.get("head", {}).get("repo", {}).get("full_name") == repository,
        "to_here": base.get("repo", {}).get("full_name") == repository,
        "to_main": base.get("ref") == "main",
        "same_head": pr.get("head", {}).get("sha") == head,
    }


def _readiness(pr):
    """Whether the state of the pull request, or a person's word on it, holds the merge."""
    labels = {label.get("name", "").lower() for label in pr.get("labels", [])}
    return {
        "is_open": pr.get("state") == "open",
        "ready": pr.get("draft") is False,
        "title_holds": "do not merge" in pr.get("title", "").lower(),
        "label_holds": not labels.isdisjoint(("hold", "do-not-merge")),
    }


def _open_for_merge(pr):
    step("merge_gate", "readiness", **_readiness(pr))


# source: https://docs.github.com/en/graphql/reference/objects#pullrequestreviewthread;
# 100 is the largest page GraphQL gives.
REVIEW_THREADS = """
query($owner: String!, $name: String!, $number: Int!, $after: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      reviewThreads(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes { isResolved path line comments(first: 1) { nodes { authorAssociation } } }
      }
    }
  }
}
"""


def _open_threads(number, repository, api):
    """Where a person with a role on the repository opened a thread that is not resolved."""
    owner, name = repository.split("/")
    after = None
    while True:
        variables = {"owner": owner, "name": name, "number": number, "after": after}
        answer = api.request("POST", "/graphql", {"query": REVIEW_THREADS, "variables": variables})
        try:
            threads = data_of(answer, "review threads")["repository"]["pullRequest"]["reviewThreads"]
            page, nodes = threads["pageInfo"], threads["nodes"]
            if any(None in thread["comments"]["nodes"] for thread in nodes):
                raise LookupError("GraphQL left one out of a list, without an error")
        except (LookupError, TypeError) as exc:
            raise Unanswered("GitHub returned no review threads") from exc
        for thread in nodes:
            first = next(iter(thread["comments"]["nodes"]), {})
            role = first.get("authorAssociation")
            # source: https://docs.github.com/en/graphql/reference/enums#commentauthorassociation
            weight = decide(
                "merge_gate",
                "thread",
                resolved=thread["isResolved"],
                by_owner=role == "OWNER",
                by_member=role == "MEMBER",
                by_collaborator=role == "COLLABORATOR",
            )
            if weight == COUNTS:
                yield f"{thread['path']}:{thread['line'] or 'outdated'}"
        if not page["hasNextPage"]:
            return
        after = page["endCursor"]


def _no_open_thread(number, repository, api):
    """A finding that a person left on the pull request is settled before it merges.

    The Claude review and the checks can all pass while it is open: pull request 513 of
    ai-architect-mcp-spec merged that way, and its four findings became issues. Whoever
    settles a finding resolves its thread.
    """
    found = list(_open_threads(number, repository, api))
    about = f"{len(found)} open review thread(s): " + ", ".join(found)
    step("merge_gate", "settlement", about=about, some_open_thread=bool(found))


# The ci.json key that names the files a low-risk dependency update may touch
# (ADR-1126): the manifests and locks of the ecosystems the repository
# declares in .github/dependabot.yml. The names differ per repository, so
# they live in ci.json and not in this file (ADR-1131).
# source: LOW_RISK_KEY of the contract step's validator in .github/workflows/pipeline.yml.
LOW_RISK_KEY = "low_risk_files"
LOW = "low"


def _low_risk_files(repository, api):
    """The file names ci.json lists under `low_risk_files`, or a failure.

    Read from the default branch, which no pull request can change before it
    is merged. A missing file, a missing key or a malformed list fails the
    resolver: no built-in list stands in for it.
    source: https://docs.github.com/en/rest/repos/contents#get-repository-content
    (no `ref`: the default branch; a file's content is base64).
    """
    document = api.request("GET", f"/repos/{repository}/contents/ci.json")
    require(
        isinstance(document, dict) and document.get("encoding") == "base64",
        "ci.json: not a file on the default branch",
    )
    try:
        data = json.loads(base64.b64decode(document.get("content") or ""))
    except ValueError as exc:
        raise PostMergeError("ci.json: not valid JSON") from exc
    require(
        isinstance(data, dict) and LOW_RISK_KEY in data,
        f"ci.json: {LOW_RISK_KEY}: missing",
    )
    names = data[LOW_RISK_KEY]
    require(
        isinstance(names, list)
        and all(isinstance(name, str) and name and "/" not in name for name in names),
        f"ci.json: {LOW_RISK_KEY}: must be a list of file names",
    )
    return frozenset(names)


def _declared_updates(commit):
    """Update types of one Dependabot commit, or None when it is not one.

    A git author is only a declared e-mail, and `verified` vouches for the
    committer's key. Dependabot's commits are committed and signed by GitHub
    itself (`web-flow`), where the author is the acting account and cannot be
    chosen. Every dependency the commit names must declare its update type.
    source: https://docs.github.com/en/authentication/managing-commit-signature-verification/about-commit-signature-verification
    """
    detail = commit.get("commit") or {}
    signed = (detail.get("verification") or {}).get("verified") is True
    author = (commit.get("author") or {}).get("login")
    committer = (commit.get("committer") or {}).get("login")
    message = detail.get("message") or ""
    updates = re.findall(r"^\s*update-type: (\S+)\s*$", message, re.M)
    names = re.findall(r"^\s*- dependency-name: ", message, re.M)
    weight = decide(
        "dependency_update",
        "commit",
        by_dependabot=author == "dependabot[bot]",
        committed_by_github=committer == "web-flow",
        verified=signed,
        some_update=bool(updates),
        one_type_each=len(updates) == len(names),
    )
    return updates if weight == COUNTS else None


def _update_is_low(update):
    """source: the `update-type` values Dependabot writes in its commit message,
    https://github.com/dependabot/fetch-metadata#outputs"""
    minor, patch = (update == f"version-update:semver-{part}" for part in ("minor", "patch"))
    return decide("dependency_update", "update", minor=minor, patch=patch) == LOW


def _file_is_low(name, allowed):
    """A workflow or action directory never holds a dependency manifest. The others go by
    file name: a workspace carries one manifest per package."""
    named = name.rsplit("/", 1)[-1] in allowed
    return decide("dependency_update", "file", of_github=name.startswith(".github/"), named=named) == LOW


def is_dependabot(pr):
    user = pr.get("user") or {}
    return (user.get("login"), user.get("type")) == DEPENDABOT


def _is_low_risk(pr, repository, api, changed):
    """True for a Dependabot minor or patch update of the dependency files. `changed` gives the path of each file that
    the merge changes in main (ci_merge_result.py).

    The tier comes from the change, not from a label or a title (ADR-1126): the
    head is Dependabot's single commit (committed and signed by GitHub), every
    update it declares is minor or patch, and every file it touches is named
    in ci.json's `low_risk_files` and lies outside `.github/`. Such a PR merges
    on green required checks without a review.
    """
    path = f"/repos/{repository}/pulls/{pr['number']}"
    # Each is asked of GitHub once, and only if the ones before it leave the answer open.
    commits = cache(lambda: list(api.records(path + "/commits")))
    updates = cache(lambda: _declared_updates(commits()[0]))
    files = cache(changed)
    allowed = cache(lambda: _low_risk_files(repository, api))
    risk = decide(
        "dependency_update",
        "change",
        by_dependabot=is_dependabot(pr),
        # Dependabot opens and rebases a PR as one commit; a second one is
        # someone else's work on its branch. GitHub gives those of the branch as
        # it has it then: what it says of another commit is not said of the head.
        one_commit=lambda: [commit.get("sha") for commit in commits()] == [pr["head"]["sha"]],
        commit_counts=lambda: updates() is not None,
        some_update_not_low=lambda: not all(map(_update_is_low, updates())),
        some_file=lambda: bool(files()),
        some_file_not_low=lambda: not all(_file_is_low(name, allowed()) for name in files()),
    )
    return risk == LOW


# The ci.json key that names the documentation paths (ADR-1133).
# source: DOCS_KEY of the contract step's validator in .github/workflows/pipeline.yml.
DOCS_KEY = "docs_paths"
# source: https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file
RESERVED_CHARACTERS = frozenset('<>:"|?*\\') | frozenset(map(chr, range(32)))
DEVICES = {"CON", "PRN", "AUX", "NUL"} | {f"{port}{digit}" for port in ("COM", "LPT") for digit in "123456789"}


def _is_portable(part):
    answer = decide(
        "documentation_only",
        "part",
        ends_badly=part != part.rstrip(" ."),
        has_a_reserved_character=not RESERVED_CHARACTERS.isdisjoint(part),
        is_a_device=part.split(".")[0].upper() in DEVICES,
    )
    return answer == "portable"


def _is_documentation(path, docs):
    """``docs`` names it (an entry ending in "/" is a directory, any other names one file), and Windows can hold its
    name: one it cannot would fail only there, after the merge."""
    answer = decide(
        "documentation_only",
        "path",
        in_the_documentation=any(path.startswith(entry) if entry.endswith("/") else path == entry for entry in docs),
        some_part_not_portable=lambda: not all(map(_is_portable, path.split("/"))),
    )
    return answer == "documentation"


def linux_is_enough(of_a_pull_request, paths, docs):
    """Whether environment and install need no other system than Linux. ``paths`` has every one that the pull request
    changes, or is None when git could not say; ``docs`` gives the documentation paths."""
    answer = decide(
        "documentation_only",
        "systems",
        of_a_pull_request=of_a_pull_request,
        listed=paths is not None,
        some_path=lambda: bool(paths),
        some_code=lambda: not all(_is_documentation(path, docs()) for path in paths),
    )
    return answer == "linux_alone"


def _docs_paths(repository, api):
    """The paths ci.json lists under `docs_paths` on the default branch, which no
    pull request can change before it is merged. A missing key is an empty
    list: no pull request is documentation only."""
    document = api.request("GET", f"/repos/{repository}/contents/ci.json")
    require(
        isinstance(document, dict) and document.get("encoding") == "base64",
        "ci.json: not a file on the default branch",
    )
    try:
        data = json.loads(base64.b64decode(document.get("content") or ""))
    except ValueError as exc:
        raise PostMergeError("ci.json: not valid JSON") from exc
    paths = data.get(DOCS_KEY, []) if isinstance(data, dict) else None
    require(
        isinstance(paths, list)
        and all(
            isinstance(path, str)
            and path
            and path != "ci.json"
            and not path.startswith(("/", "."))
            and ".." not in path.split("/")
            for path in paths
        ),
        f"ci.json: {DOCS_KEY}: must be a list of paths inside the repository",
    )
    return paths


def _documentation_only(paths, repository, api):
    """True when every path of the change that the run tested lies under ci.json's `docs_paths` (ADR-1133)."""
    return linux_is_enough(True, paths, cache(lambda: _docs_paths(repository, api)))

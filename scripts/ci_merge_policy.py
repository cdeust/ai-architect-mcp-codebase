"""What lets a pull request merge: the review of its head, or a low-risk dependency update; and what it touches.

The resolver (ci_resolver.py) asks these questions with its own client, from the files of the default branch.
"""

from __future__ import annotations

import base64
import json
import re
from typing import NamedTuple

from ci_github import PostMergeError, require


def _ran_the_review(run, prefix, api):
    """True when this run's `Claude review` job executed the `PR Review` step."""
    jobs = api.records(f"{prefix}/actions/runs/{run['id']}/jobs", "jobs")
    return any(
        job.get("name") == "Claude review"
        and any(
            step.get("name") == "PR Review" and step.get("conclusion") == "success"
            for step in job.get("steps") or []
        )
        for job in jobs
    )


def _review_approves(number, head, repository, api):
    """The Claude review of this exact head decides the merge (ADR-1121).

    A verdict counts only when its comment links the run id of a claude-review.yml
    run of this head whose `PR Review` step succeeded. A review of an older head
    links another run, and a run that skipped the review (past the cap) has no
    such step, so neither can approve a newer head. The latest verdict wins.
    """
    prefix = f"/repos/{repository}"
    runs = [
        run
        for run in api.records(
            f"{prefix}/actions/workflows/claude-review.yml/runs?head_sha={head}",
            "workflow_runs",
        )
        if run.get("head_sha") == head and run.get("conclusion") == "success"
    ]
    reviewed = [run for run in runs if _ran_the_review(run, prefix, api)]
    require(reviewed, "merge held: no Claude review ran on this head")
    links = [f"/actions/runs/{run['id']}" for run in reviewed]
    verdicts = []
    for comment in api.records(f"{prefix}/issues/{number}/comments"):
        user = comment.get("user") or {}
        body = comment.get("body") or ""
        if user.get("login") != "claude[bot]" or user.get("type") != "Bot":
            continue
        if not any(re.search(re.escape(link) + r"(?!\d)", body) for link in links):
            continue
        found = re.findall(r"^Verdict: (approve|block)\s*$", body, re.M)
        if found:
            verdicts.append((comment["updated_at"], found[-1]))
    require(verdicts, "merge held: Claude has not posted a verdict on this head")
    require(max(verdicts)[1] == "approve", "merge held: Claude review verdict is block")


class Reviewed(NamedTuple):
    """The review made in the resolver's own run (claude-dependabot-review.yml, ADR-0063).

    `head` is empty when that run asked for none; `verdict` when it gave none.
    """

    head: str = ""
    verdict: str = ""


def _own_review_approves(reviewed, head):
    """The verdict comes from a job of this run, for the head this run tested: no comment is read."""
    require(reviewed.head == head, "the review of this run is of another head")
    require(reviewed.verdict, "merge held: the Claude review of this run gave no verdict")
    require(reviewed.verdict == "approve", "merge held: Claude review verdict is block")


# source: https://docs.github.com/en/graphql/reference/enums#commentauthorassociation
REVIEWERS = frozenset({"OWNER", "MEMBER", "COLLABORATOR"})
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
            threads = answer["data"]["repository"]["pullRequest"]["reviewThreads"]
            page, nodes = threads["pageInfo"], threads["nodes"]
        except (KeyError, TypeError) as exc:
            # GraphQL answers an error with HTTP 200, `errors` and no data.
            raise PostMergeError("GitHub returned no review threads") from exc
        for thread in nodes:
            first = next(iter(thread["comments"]["nodes"]), {})
            if not thread["isResolved"] and first.get("authorAssociation") in REVIEWERS:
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
    require(not found, f"merge held: {len(found)} open review thread(s): " + ", ".join(found))


# The ci.json key that names the files a low-risk dependency update may touch
# (ADR-1126): the manifests and locks of the ecosystems the repository
# declares in .github/dependabot.yml. The names differ per repository, so
# they live in ci.json and not in this file (ADR-1131).
# source: the contract step's validator below, LOW_RISK_KEY.
LOW_RISK_KEY = "low_risk_files"
# source: the `update-type` values Dependabot writes in its commit message,
# https://github.com/dependabot/fetch-metadata#outputs
LOW_RISK_UPDATES = frozenset(
    {"version-update:semver-minor", "version-update:semver-patch"}
)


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
    if author != "dependabot[bot]" or committer != "web-flow" or not signed:
        return None
    message = detail.get("message") or ""
    updates = re.findall(r"^\s*update-type: (\S+)\s*$", message, re.M)
    names = re.findall(r"^\s*- dependency-name: ", message, re.M)
    return updates if updates and len(updates) == len(names) else None


def _is_low_risk(pr, repository, api):
    """True for a Dependabot minor or patch update of the dependency files.

    The tier comes from the change, not from a label or a title (ADR-1126): the
    PR is Dependabot's single commit (committed and signed by GitHub), every
    update it declares is minor or patch, and every file it touches is named
    in ci.json's `low_risk_files` and lies outside `.github/`. Such a PR merges
    on green required checks without a review.
    """
    user = pr.get("user") or {}
    if user.get("login") != "dependabot[bot]" or user.get("type") != "Bot":
        return False
    allowed = _low_risk_files(repository, api)
    path = f"/repos/{repository}/pulls/{pr['number']}"
    commits = list(api.records(path + "/commits"))
    # Dependabot opens and rebases a PR as one commit; a second one is
    # someone else's work on its branch.
    if len(commits) != 1:
        return False
    updates = _declared_updates(commits[0])
    if updates is None or not set(updates) <= LOW_RISK_UPDATES:
        return False
    files = set()
    for row in api.records(path + "/files"):
        # A rename counts under both of its names.
        files |= {row.get("filename"), row.get("previous_filename")} - {None}
    # A workflow or action directory never holds a dependency manifest.
    if any(name.startswith(".github/") for name in files):
        return False
    # By file name: a workspace carries one manifest per package.
    names = {name.rsplit("/", 1)[-1] for name in files}
    return bool(files) and names <= allowed


# The ci.json key that names the documentation paths (ADR-1133).
# source: the contract step's validator below, DOCS_KEY.
DOCS_KEY = "docs_paths"
# source: https://docs.github.com/en/rest/pulls/pulls#list-pull-requests-files
FILES_LISTED_AT_MOST = 3000

def documentation_only(paths, docs):
    """True when ``paths`` is not empty and each lies under an entry of ``docs``
    (an entry ending in "/" is a directory, any other names one file) and has a
    name Windows can hold: one it cannot would fail only there, after the merge.
    source: https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file"""
    devices = {"CON", "PRN", "AUX", "NUL"}
    devices |= {f"{port}{digit}" for port in ("COM", "LPT") for digit in "123456789"}

    def portable(part):
        return (
            part == part.rstrip(" .")
            and not any(char in '<>:"|?*\\' or ord(char) < 32 for char in part)
            and part.split(".")[0].upper() not in devices
        )

    return bool(paths) and all(
        all(portable(part) for part in path.split("/"))
        and any(path.startswith(entry) if entry.endswith("/") else path == entry for entry in docs)
        for path in paths
    )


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


def _documentation_only(pr, repository, api):
    """True when every path the pull request touches lies under ci.json's
    `docs_paths` (ADR-1133). A rename counts under both of its names."""
    paths = []
    for row in api.records(f"/repos/{repository}/pulls/{pr['number']}/files"):
        names = [row.get("filename"), row.get("previous_filename")]
        if not names[0] or not all(isinstance(name, (str, type(None))) for name in names):
            return False
        paths += [name for name in names if name]
    return len(paths) < FILES_LISTED_AT_MOST and documentation_only(
        paths, _docs_paths(repository, api)
    )

"""What lets a pull request merge: the review of its head, or a low-risk dependency update; what it touches; and
whether the decisions that it would give main were judged.

The resolver (ci_resolver.py) asks these questions with its own client, from the files of the default branch.
"""

from __future__ import annotations

import base64
from functools import cache
import json
import re
import tempfile
from typing import NamedTuple

from ci_decisions import decide
from ci_git import Git, GitFailed
from ci_github import PostMergeError, full_sha, require
from ci_steps import go_on, step
from proof_inputs import LIST, WORKFLOW as PROOF, surface_of

# What a table answers of a row that is evidence.
COUNTS = "counts"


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


def _based_since(number, prefix, api):
    """When something last happened to the base of the pull request, empty when nothing did. GitHub has several events
    for it, `base_ref_changed` among them, and the name of each has the word.
    source: https://docs.github.com/en/rest/using-the-rest-api/issue-event-types"""
    events = api.records(f"{prefix}/issues/{number}/events")
    return max((event["created_at"] for event in events if "base" in event["event"]), default="")


def _review_approves(number, head, repository, api):
    """The Claude review of this exact head decides the merge (ADR-1121).

    A verdict counts only when its comment links the run id of a claude-review.yml
    run of this head whose `PR Review` step succeeded. A review of an older head
    links another run, and a run that skipped the review (past the cap) has no
    such step, so neither can approve a newer head. A review reads what the head
    changes in the base, so one that started before the base was changed read
    another difference and counts no more. The latest verdict wins.
    """
    prefix = f"/repos/{repository}"
    based_since = cache(lambda: _based_since(number, prefix, api))

    def counts(run):
        weight = decide(
            "merge_gate",
            "review_run",
            same_head=run.get("head_sha") == head,
            succeeded=run.get("conclusion") == "success",
            same_base=lambda: run["created_at"] > based_since(),
            reviewed=lambda: _ran_the_review(run, prefix, api),
        )
        return weight == COUNTS

    path = f"{prefix}/actions/workflows/claude-review.yml/runs?head_sha={head}"
    links = [f"/actions/runs/{run['id']}" for run in api.records(path, "workflow_runs") if counts(run)]
    verdicts = []

    def some_verdict():
        for comment in api.records(f"{prefix}/issues/{number}/comments"):
            verdicts.extend(_verdict_of(comment, links))
        return bool(verdicts)

    step(
        "merge_gate",
        "posted_review",
        some_review=bool(links),
        some_verdict=some_verdict,
        latest_approves=lambda: max(verdicts)[1] == "approve",
    )


def _verdict_of(comment, links):
    """The verdict of a comment of the review with its date, when the comment counts."""
    user = comment.get("user") or {}
    body = comment.get("body") or ""
    found = re.findall(r"^Verdict: (approve|block)\s*$", body, re.M)
    weight = decide(
        "merge_gate",
        "comment",
        by_claude=user.get("login") == "claude[bot]",
        by_a_bot=user.get("type") == "Bot",
        of_a_review=any(re.search(re.escape(link) + r"(?!\d)", body) for link in links),
        has_a_verdict=bool(found),
    )
    return [(comment["updated_at"], found[-1])] if weight == COUNTS else []


class Reviewed(NamedTuple):
    """The review made in the resolver's own run (claude-dependabot-review.yml, ADR-0063).

    `head` is empty when that run asked for none; `verdict` when it gave none.
    """

    head: str = ""
    verdict: str = ""


def _own_review_approves(reviewed, head):
    """The verdict comes from a job of this run, for the head this run tested: no comment is read."""
    step(
        "merge_gate",
        "own_review",
        same_head=reviewed.head == head,
        given=bool(reviewed.verdict),
        approves=reviewed.verdict == "approve",
    )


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


def _judged(run, repository, git):
    """The commit that this run judged, brought here, and its base: it is the merge of the tested head into the branch
    that the pull request went into then.

    GitHub keeps with a run the commit that it took each called workflow from. The Pipeline calls the proof from its
    own commit, and its job `merge` refuses the proof of another one. Any step can leave an artifact, and none can
    write this. The event of the run names the base of today, not the one of then.
    source: https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run, `referenced_workflows`
    """
    called = f"{repository}/{PROOF}@"
    found = {row["sha"] for row in run.get("referenced_workflows") or () if row["path"].startswith(called)}
    require(len(found) == 1, "GitHub names no commit for the proof of this run")
    commit = full_sha(found.pop())
    git.run("fetch", "--quiet", "--no-tags", "--filter=blob:none", "origin", commit)
    parents = git.run("rev-parse", f"{commit}^@").stdout.decode().split()
    require(parents[1:] == [run["head_sha"]], f"{commit}, which this run judged, is not the merge of its head")
    return commit, parents[0]


# What is known of the merge when nothing was read.
NOTHING = dict.fromkeys(("read", "merges", "of_main", "is_mains", "is_judged"), False)


def _given_main(run, repository, git):
    """What the merge gives main, by what turns a fact into a decision there (rattle/surface.json): the facts of the
    decision, each read when it is asked, and what a merge that waits is about."""
    tree = git.merged(run["head_sha"])
    if tree is None:
        return {**NOTHING, "read": True}, {}

    @cache
    def surface(of):
        return surface_of(lambda *command: git.run(*command).stdout, of)

    judged = cache(lambda: _judged(run, repository, git))
    require(surface(tree), f"the merge has no {LIST}")

    def apart():
        given = surface(tree).items() ^ surface(judged()[0]).items()
        return ", ".join(sorted({path for path, _ in given}))

    facts = {
        "read": True,
        "merges": True,
        # The unit, end-to-end and install jobs have no digest to compare. They ran with this base.
        "of_main": lambda: git.in_main(judged()[1]),
        "is_mains": lambda: surface(tree) == surface(git.TIP),
        "is_judged": lambda: surface(tree) == surface(judged()[0]),
    }
    return facts, {"hold_stale": apart, "hold_other_base": lambda: judged()[1]}


def proved_together(run, repository, api):
    """The step that asks whether the run tested the head with a commit of main, and whether what the merge gives main
    was judged (ADR-0062). Every merge asks it, one that needs no review as well. Each time it is asked it makes the
    merge anew, by git, with main as it is then: GitHub pins the head of a merge, and not the main that it goes into."""

    def ask():
        with tempfile.TemporaryDirectory() as folder:
            try:
                facts, abouts = _given_main(run, repository, Git(folder, repository, api.token))
                answer = decide("merge_gate", "together", **facts)
                about = abouts[answer]() if answer in abouts else ""
            except (GitFailed, OSError):
                # Nothing is known of the pull request, and no push to it would change that.
                raise
            except (PostMergeError, ValueError, TypeError, AttributeError, KeyError) as exc:
                answer, about = None, str(exc) if isinstance(exc, PostMergeError) else repr(exc)
        if answer is None:
            answer = decide("merge_gate", "together", **NOTHING)
        go_on("merge_gate", "together", answer, about)

    return ask


# The ci.json key that names the files a low-risk dependency update may touch
# (ADR-1126): the manifests and locks of the ecosystems the repository
# declares in .github/dependabot.yml. The names differ per repository, so
# they live in ci.json and not in this file (ADR-1131).
# source: LOW_RISK_KEY of the contract step's validator in .github/workflows/pipeline.yml.
LOW_RISK_KEY = "low_risk_files"
DEPENDABOT = ("dependabot[bot]", "Bot")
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


def _is_low_risk(pr, repository, api):
    """True for a Dependabot minor or patch update of the dependency files.

    The tier comes from the change, not from a label or a title (ADR-1126): the
    PR is Dependabot's single commit (committed and signed by GitHub), every
    update it declares is minor or patch, and every file it touches is named
    in ci.json's `low_risk_files` and lies outside `.github/`. Such a PR merges
    on green required checks without a review.
    """
    path = f"/repos/{repository}/pulls/{pr['number']}"
    # Each is asked of GitHub once, and only if the ones before it leave the answer open.
    commits = cache(lambda: list(api.records(path + "/commits")))
    updates = cache(lambda: _declared_updates(commits()[0]))
    files = cache(lambda: _touched(api.records(path + "/files")))
    allowed = cache(lambda: _low_risk_files(repository, api))
    risk = decide(
        "dependency_update",
        "change",
        by_dependabot=is_dependabot(pr),
        # Dependabot opens and rebases a PR as one commit; a second one is
        # someone else's work on its branch.
        one_commit=lambda: len(commits()) == 1,
        commit_counts=lambda: updates() is not None,
        some_update_not_low=lambda: not all(map(_update_is_low, updates())),
        some_file=lambda: bool(files()),
        some_file_not_low=lambda: not all(_file_is_low(name, allowed()) for name in files()),
    )
    return risk == LOW


def _touched(rows):
    """The files of a pull request. A rename counts under both of its names."""
    return {name for row in rows for name in (row.get("filename"), row.get("previous_filename")) if name is not None}


# The ci.json key that names the documentation paths (ADR-1133).
# source: DOCS_KEY of the contract step's validator in .github/workflows/pipeline.yml.
DOCS_KEY = "docs_paths"
# source: https://docs.github.com/en/rest/pulls/pulls#list-pull-requests-files
FILES_LISTED_AT_MOST = 3000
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


def changed_paths(rows):
    """Every path a pull request touches, a rename under both of its names. None when GitHub gave a file without a
    usable name, or may have cut the list short."""
    paths = []
    for row in rows:
        names = [row.get("filename"), row.get("previous_filename")]
        if not names[0] or not all(isinstance(name, (str, type(None))) for name in names):
            return None
        paths += [name for name in names if name]
    return paths if len(paths) < FILES_LISTED_AT_MOST else None


def linux_is_enough(of_a_pull_request, paths, docs):
    """Whether environment and install need no other system than Linux. ``docs`` gives the documentation paths."""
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


def _documentation_only(pr, repository, api):
    """True when every path the pull request touches lies under ci.json's `docs_paths` (ADR-1133)."""
    paths = changed_paths(api.records(f"/repos/{repository}/pulls/{pr['number']}/files"))
    return linux_is_enough(True, paths, cache(lambda: _docs_paths(repository, api)))

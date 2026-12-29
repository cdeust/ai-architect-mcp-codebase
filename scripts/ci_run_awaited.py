"""Whether somebody waits for a run that failed, so that ci_job_retry.py may start it again (ADR-0061).

A run of a pull request is waited for while that one is open on its head, a fork's too. A review runs on main and names
the branch and the head it reads: it is waited for while the pull request of that branch is open on that head. A request
to Claude names its issue, or its pull request, and is waited for while that one is open. Any other run is waited for
when it is of this repository's own commits: main, a release tag.

A pull request is known by its number, where GitHub writes it in the run. A branch can have one that was closed and one
that is open now, on the same head, and what becomes of one says nothing of the run of the other. Where GitHub gives no
number, the pull request is looked for by the branch and the head: another branch can be put on the same commit.

Where a workflow lets a newer run cancel the older one, the older one is waited for no more. Started again, it would
cancel the newer one, which stands for both. A branch can have a pull request into each base, and the runs of one never
cancel those of another: where GitHub gives the numbers, they tell the two apart. Where it does not, the newer one is
taken for none that stands for this one. While it goes on this one could cancel it, so it waits: `held`. Once it has
ended, nothing is left to cancel.

Sources: https://docs.github.com/en/rest/pulls/pulls#list-pull-requests
https://docs.github.com/en/rest/pulls/pulls#get-a-pull-request
https://docs.github.com/en/rest/issues/issues#get-an-issue
https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow
https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#concurrency
"""

from __future__ import annotations

import re
from collections.abc import Callable
from functools import cache
from pathlib import Path
from typing import NamedTuple
from urllib.parse import quote

import ci_review_runs as reviews
from ci_decisions import decide
from ci_merge_result import ran_on
from ci_review_runs import Gh, Record, rows

WORKFLOWS = Path(__file__).resolve().parents[1] / ".github/workflows"
PULL_REQUEST = "pull_request"
MAIN = reviews.MAIN
# The workflow of the requests to Claude, and the title that it gives to a run: the number is that of an issue or of a
# pull request, which GitHub counts together.
REQUESTS = "claude.yml"
ASKED = re.compile(r"Claude Code for #(\d+)")
# How a workflow says that a newer run cancels the older one of the same branch or pull request, for every event or for
# a pull request alone. test_ci_job_retry.py holds the workflows to these.
CANCELS = re.compile(r"^  cancel-in-progress: (.+)$", re.MULTILINE)
CANCELLED = {"true": True, "${{ github.event_name == 'pull_request' }}": False}


def file_of(run: Record) -> str:
    """The file of the workflow of a run, by which the run is known.

    No name says it. Where a workflow has a `run-name`, GitHub gives that title as the `name` of the run and as the
    `workflow_name` of each of its jobs, and whoever names a branch can write in it: "PR Review claude/lost-jobs-..."
    for claude-review.yml (run 51668544113 of this repository). The path is that of the file, and of nothing else:
    none of the 5005 runs that were read on 24 December 2026 in the repositories of cdeust had a branch after it."""
    return str(run.get("path")).removeprefix(".github/workflows/")


def of_this(repo: str, run: Record) -> bool:
    """True for a run of files that someone who may write in this repository wrote, and not of a fork's."""
    return run.get("head_repository") == repo


def of_main(repo: str, run: Record) -> bool:
    """True for a run of the files of the default branch. The branch of a run is a name: a pull request from the `main`
    of a fork has it too, and runs the files of its author."""
    return of_this(repo, run) and run.get("head_branch") == MAIN and run.get("event") != PULL_REQUEST


def open_pull(gh: Gh, repo: str, owner: str, branch: str, head: str) -> bool:
    """True when a pull request that is open from this branch of this owner has this head."""
    if not reviews.SHA.fullmatch(head):
        raise reviews.RunsError("a run without its commit")
    asked = [f"repos/{repo}/{reviews.open_pulls(owner, branch)}", "--paginate", "--jq", ".[] | {head: .head.sha}"]
    return {"head": head} in rows(gh(asked))


def is_open_at(gh: Gh, repo: str, number: int, head: str) -> bool:
    """True when this pull request is open on this head."""
    asked = [f"repos/{repo}/pulls/{number}", "--jq", "{state, head: .head.sha}"]
    return rows(gh(asked)) == [{"state": "open", "head": head}]


def open_issue(gh: Gh, repo: str, number: str) -> bool:
    return rows(gh([f"repos/{repo}/issues/{number}", "--jq", "{state}"])) == [{"state": "open"}]


def subject_of(gh: Gh, repo: str, run: Record) -> Callable[[], bool] | None:
    """How to ask whether the pull request or the issue that the run is for is open; None for a run that is for none."""
    file, title = file_of(run), str(run.get("display_title"))
    if run.get("event") == PULL_REQUEST:
        told = ran_on(run, repo)
        if told is not None:
            return lambda: is_open_at(gh, repo, told[0], str(run.get("head_sha")))
        # GitHub names no repository for a fork that is gone, and its pull request cannot be tested again.
        owner = str(run.get("head_repository")).partition("/")[0]
        return lambda: open_pull(gh, repo, owner, str(run.get("head_branch")), str(run.get("head_sha")))
    if file == REQUESTS:
        asked = ASKED.fullmatch(title)
        return lambda: asked is not None and open_issue(gh, repo, asked[1])
    # Only a pull request of this repository is reviewed.
    bound = reviews.bound_to(file, title) if file in reviews.REVIEWS else None
    return (lambda: open_pull(gh, repo, repo.partition("/")[0], *bound)) if bound else None


def newer_runs(gh: Gh, repo: str, run: Record) -> dict[str, list[int]]:
    """The other runs that the workflow lets cancel this one, or this one them, by what each is to it: one that stands
    for it, one that may and goes on, or one apart."""
    path, on_pull = WORKFLOWS / file_of(run), run.get("event") == PULL_REQUEST
    says = CANCELS.search(path.read_text(encoding="utf-8")) if path.is_file() else None
    if says is None or says[1] == "false" or not (on_pull or CANCELLED[says[1]]):
        return {}
    since = f"branch={quote(str(run.get('head_branch')), safe='')}&created=%3E%3D{run.get('created_at')}"
    query = f"repos/{repo}/actions/workflows/{path.name}/runs?{since}&per_page={reviews.PER_PAGE}"
    fields = "id, event, status, head_repository: .head_repository.full_name, referenced_workflows"
    ours, places = ran_on(run, repo), {}
    for other in rows(gh([query, "--paginate", "--jq", f".workflow_runs[] | {{{fields}}}"])):
        theirs = ran_on(other, repo)
        numbered = None not in (ours, theirs)
        place = decide(
            "job_retry",
            "newer",
            began_later=other["id"] > run["id"],
            same_repository=other["head_repository"] == run.get("head_repository"),
            same_event=(other["event"] == PULL_REQUEST) == on_pull,
            # The group of a run that is for no pull request is its branch, which was asked for.
            is_told=numbered or not on_pull,
            of_another=numbered and ours[0] != theirs[0],
            # source: https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run, `status`
            has_ended=other["status"] == "completed",
        )
        places.setdefault(place, []).append(other["id"])
    return places


class Interest(NamedTuple):
    """Whether somebody waits for a run: `awaited`, `held` or `unwanted`, and the runs whose end it waits for first."""

    word: str
    waits_for: list[int]


def interest_in(gh: Gh, repo: str, run: Record) -> Interest:
    is_open = subject_of(gh, repo, run)
    others = cache(lambda: newer_runs(gh, repo, run))
    word = decide(
        "job_retry",
        "run",
        has_subject=is_open is not None,
        of_this_repository=of_this(repo, run),
        replaced=lambda: "stands_in" in others(),
        subject_open=is_open or False,
        may_be_replaced=lambda: "may_stand_in" in others(),
    )
    return Interest(word, others()["may_stand_in"] if word == "held" else [])

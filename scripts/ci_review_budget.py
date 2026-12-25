#!/usr/bin/env python3
"""Find the pull request a review was asked for, count the reviews it already received and apply the budget.

Runs from the checkout of the default branch's commit, in the first job of claude-review.yml and of
claude-security-review.yml, before the model. Those workflows run on `workflow_run`, from the files of the default
branch (ADR-0065): the request that started them is a file of the pull request, so nothing of it is believed but the
branch and the head commit GitHub gives in the event. From these this script reads, by the API, the one open pull
request of that branch of this repository whose head it is and whose author the repository trusts, or its app
(ci_review_runs.py, `pull_of`), then the runs of the review that GitHub binds to its branch. It reads metadata only: no
comment, and the content of no file.

A review counts when the session of every part of the pull request handed its answer over, in any attempt: runs that
skipped the model do not count, nor do reviews of the workflow that preceded this one (ADR-1129). The run itself is not
counted: "Re-run all jobs" of a review, which only an account with write access can do, asks for that review again.
What an earlier attempt of it found is handed over with the reviews of the other runs. An attempt in which a part has no
answer spends no round either, and what its other parts found is handed over too.

A low-risk update of Dependabot gets no review: the resolver merges it on its tests alone, and the rule it reads says so
here too (ci_merge_policy.py), on the files of the same merge, which git makes here as it does there. Dependabot's
other pull requests are reviewed as every one is (ADR-0063).

At the budget of ADR-1119 (three reviews) no fourth review runs: the accepted part merges, the rest leaves the pull
request for a refinement one with a new budget. The label `claude-rereview` allows one more review, however long it
stays attached, and lets it be of a head already reviewed. Without it a head is reviewed once. The budget bounds the
rounds between a review and the author who answers it. Dependabot answers none, and writes new heads by itself, so
nothing bounds the reviews of its pull requests.

Writes to $GITHUB_OUTPUT: `pr`; `skip`, `false` only when the model is to be called; `round`; `cap`, empty when nothing
bounds the reviews; `filed` and `answers`, the names of the artifacts this run is to leave (`leaves`); and `reviews`,
the head, the run and the attempt of each one that gave an answer, in no order that says which knew of which: a run
started again keeps the input it had (scripts/ci_review_later.py). Any API or protocol error exits non-zero: no silent
fallback to "review".

Sources: https://docs.github.com/en/rest/actions/artifacts#list-artifacts-for-a-repository
https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run
"""

from __future__ import annotations

import json
import os
import sys
import tempfile
from collections.abc import Callable
from typing import Any, NamedTuple

import ci_review_decisions as decisions
import ci_review_runs as runs_module
from ci_git import Git
from ci_merge_policy import _is_low_risk

Record = dict[str, Any]
REVIEWS = runs_module.REVIEWS


class Asked(NamedTuple):
    """One attempt of a run of a review, and the branch and the head it was started for."""

    repo: str
    file: str
    branch: str
    head: str
    run_id: int
    attempt: int


def reason(file: str, why: str) -> str:
    """Why no model is called, for the reader of the run."""
    cap, label = REVIEWS[file]["cap"], REVIEWS[file]["label"]
    if why == decisions.NO_PULL:
        return "the branch has no open pull request into main, by an author this repository trusts, with this head"
    if why == decisions.UNREAD:
        return "a minor or patch update of the dependencies merges on its tests alone (ADR-0058, ADR-0063)"
    if why == decisions.REVIEWED:
        return f"this head commit was already reviewed; the label {label} asks for one more review (ADR-1119)"
    if label is None:
        return "this pull request already had its review, which runs once"
    return (
        f"{cap} of {cap} reviews used. A fourth review is not run: merge the accepted part, remove the rest from this "
        f"PR and send it to a new refinement PR (new budget). The label {label} allows one more review (ADR-1119)."
    )


class Client:
    """What the rules of the resolver ask of GitHub, asked with `gh`."""

    def __init__(self, gh: Callable[[list[str]], str]) -> None:
        self.gh = gh

    def request(self, method: str, path: str) -> Any:
        return json.loads(self.gh([path.removeprefix("/"), "--method", method, "--jq", "."]))

    def records(self, path: str) -> list[Record]:
        asked = f"{path.removeprefix('/')}?per_page={runs_module.PER_PAGE}"
        return runs_module.rows(self.gh([asked, "--paginate", "--jq", ".[]"]))


def gives_main(repo: str, head: str) -> list[str]:
    """The path of each file that the merge of this head changes in main, made and read as the resolver does it. None
    when the two conflict: nothing merges that."""
    with tempfile.TemporaryDirectory() as folder:
        git = Git(folder, repo, os.environ["GH_TOKEN"])
        main = git.fetch(head)
        tree = git.merged(main, head)
        return [] if tree is None else git.changed(main, tree)


def merges_unread(gh: Callable[[list[str]], str], this: Asked, pull: Record) -> bool:
    """Whether the resolver merges this pull request on its tests alone, by the rule it reads itself. Nothing is asked
    of GitHub for a person's."""
    user = {"login": pull["author"], "type": pull["kind"]}
    pr = {"number": pull["number"], "user": user, "head": {"sha": this.head}}
    return _is_low_risk(pr, this.repo, Client(gh), lambda: gives_main(this.repo, this.head))


def cap_of(file: str, pull: Record | None) -> int | None:
    """How many reviews this pull request may have; None when nothing bounds them."""
    of_dependabot = pull is not None and runs_module.is_dependabot(pull)
    return REVIEWS[file]["dependabot_cap" if of_dependabot else "cap"]


def decide(this: Asked, pull: Record | None, reviews: list[Record], unread: Callable[[], bool]) -> Record:
    """What the workflow is told of this request, from the pull request and the runs that made a review of it."""
    cap, label = cap_of(this.file, pull), REVIEWS[this.file]["label"]
    others = [run for run in reviews if run["id"] != this.run_id]
    made = [run for run in others if any(says == decisions.REVIEW for says in run["made"].values())]
    asked = pull is not None and label is not None and label in pull["labels"]
    why = decisions.admission(
        pull_found=pull is not None,
        asked_again=asked,
        merges_unread=unread,
        budget_left=cap is None or len(made) < cap + asked,
        head_reviewed=any(run["head"] == this.head for run in made),
    )
    return {
        "pr": pull["number"] if pull is not None else "",
        "skip": "false" if why == decisions.REVIEW else "true",
        "round": len(made) + 1,
        "cap": "" if cap is None else cap,
        "reviews": json.dumps(
            [{"head": run["head"], "run": run["id"], "attempt": attempt} for run in reviews for attempt in run["made"]]
        ),
        "why": why,
    }


def made_by(attempts: dict[int, list[Record]]) -> dict[int, str]:
    """What each attempt of a run is to the reviews after it (`decisions.attempt`), but those that gave no answer. The
    session of an attempt before is listed again with the time it had, so it answers once."""
    made, last = {}, ""
    for attempt, sessions in attempts.items():
        answered = [one["started_at"] for one in sessions if one["heard"] and one["started_at"] > last]
        says = decisions.attempt(
            answered_now=bool(answered), every_part=all(one["answered"] for one in sessions)
        )
        if says != decisions.NOTHING:
            made[attempt], last = says, max(answered)
    return made


def budget(gh, this: Asked) -> Record:
    """The decision for one attempt of one run, whose own jobs say nothing yet. An attempt in which a part has no answer
    is handed over as the reviews are, for what the other parts found, and spends none of the budget."""
    repo, file = this.repo, this.file
    pull = runs_module.pull_of(gh, repo, this.branch, this.head)
    if pull is None:
        return decide(this, None, [], lambda: False)
    runs = [run for run in runs_module.review_runs(gh, repo, file, pull["number"]) if run["branch"] == pull["branch"]]
    before = []
    for run in runs:
        made = made_by(runs_module.sessions(gh, repo, file, run))
        earlier = {n: says for n, says in made.items() if run["id"] != this.run_id or n < this.attempt}
        before.append({**run, "made": earlier})
    return decide(this, pull, [run for run in before if run["made"]], lambda: merges_unread(gh, this, pull))


def leaves(gh, this: Asked, result: Record, request: tuple[int, int]) -> dict[str, str]:
    """The names of the artifacts by which the next reader finds this run: `filed`, for the pull request it is to
    review, and `answers`, for the request that started it; each is empty when no artifact is to be left."""

    def named(name: str, looked_for: bool) -> str:
        left = looked_for and this.run_id in runs_module.left_by(gh, this.repo, name)
        return name if decisions.leaves(looked_for=looked_for, left_before=left) else ""

    return {
        "filed": named(runs_module.filed(this.file, result["pr"]), result["skip"] == "false"),
        "answers": named(runs_module.answers(this.file, *request), True),
    }


def main() -> int:
    env = os.environ
    file = env["REVIEW_FILE"]
    if file not in REVIEWS:
        raise SystemExit("REVIEW_FILE names no review")
    head = env["HEAD_BRANCH"], env["HEAD_SHA"]
    this = Asked(env["GH_REPO"], file, *head, int(env["RUN_ID"]), int(env["RUN_ATTEMPT"]))
    request = int(env["REQUEST_ID"]), int(env["REQUEST_ATTEMPT"])
    result = budget(runs_module.gh_api, this)
    result |= leaves(runs_module.gh_api, this, result, request)
    why = result.pop("why")
    with open(runs_module.output_file(env), "a", encoding="utf-8") as out:
        for key, value in result.items():
            out.write(f"{key}={value}\n")
    if result["skip"] == "true":
        print(f"::notice title=Claude review not run::{reason(file, why)}")
    else:
        place = f"{result['round']} of {result['cap']}" if result["cap"] else str(result["round"])
        bound = "" if result["cap"] else ", without a bound"
        print(f"Claude review {place} of pull request {result['pr']}{bound}: go")
    return 0


if __name__ == "__main__":
    sys.exit(main())

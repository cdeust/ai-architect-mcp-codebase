#!/usr/bin/env python3
"""Find the pull request a review was asked for, count the reviews it already received and apply the budget.

Runs from the checkout of the default branch's commit, in the first job of claude-review.yml and of
claude-security-review.yml, before the model. Those workflows run on `workflow_run`, from the files of the default
branch (ADR-0065): the request that started them is a file of the pull request, so nothing of it is believed but the
head commit GitHub gives in the event. From that commit this script reads, by the API, the one open pull request of
this repository whose head it is and whose author the repository trusts (ci_review_runs.py, `pull_of`), then the runs
of the review that GitHub binds to its branch. It reads metadata only: no content, no comment.

A review counts when its model step succeeded for every part of the pull request, in any attempt: runs that skipped
the model do not count, nor do reviews of the workflow that preceded this one (ADR-1129). The run itself is not
counted: "Re-run all jobs" of a review, which only an account with write access can do, asks for that review again.

At the budget of ADR-1119 (three reviews) no fourth review runs: the accepted part merges, the rest leaves the pull
request for a refinement one with a new budget. The label `claude-rereview` allows one more review, however long it
stays attached, and lets it be of a head already reviewed. Without it a head is reviewed once.

Writes to $GITHUB_OUTPUT: `pr`; `skip`, `false` only when the model is to be called; `round`, `cap`; and `reviews`, the
head and the run of each review that counts, the newest first. Any API or protocol error exits non-zero: no silent
fallback to "review".

Sources: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow
https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run
"""

from __future__ import annotations

import importlib.util
import json
import os
import sys
from pathlib import Path
from typing import Any


def _beside(name: str) -> Any:
    """Python runs this file with -I, which keeps its directory off the import path: a file beside it is loaded by
    its path."""
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


runs_module = _beside("ci_review_runs")
decisions = _beside("ci_review_decisions")

Record = dict[str, Any]
REVIEWS = runs_module.REVIEWS


def reason(file: str, why: str) -> str:
    """Why no model is called, for the reader of the run."""
    cap, label = REVIEWS[file]["cap"], REVIEWS[file]["label"]
    if why == decisions.NO_PULL:
        return "no open pull request of this repository by an author it trusts has this head"
    if why == decisions.REVIEWED:
        return f"this head commit was already reviewed; the label {label} asks for one more review (ADR-1119)"
    if label is None:
        return "this pull request already had its review, which runs once"
    return (
        f"{cap} of {cap} reviews used. A fourth review is not run: merge the accepted part, remove the rest from this "
        f"PR and send it to a new refinement PR (new budget). The label {label} allows one more review (ADR-1119)."
    )


def decide(file: str, pull: Record | None, reviews: list[Record], head: str) -> Record:
    """What the workflow is told of this request, from the pull request and the reviews that were made of it."""
    cap, label = REVIEWS[file]["cap"], REVIEWS[file]["label"]
    # A run started again reviews again: what orders the reviews is when each was made, not when its run was created.
    made = sorted(reviews, key=lambda run: (run["reviewed_at"], run["id"]))
    asked = pull is not None and label is not None and label in pull["labels"]
    why = decisions.admission(
        pull_found=pull is not None,
        budget_left=len(made) < cap + asked,
        asked_again=asked,
        head_reviewed=any(run["head"] == head for run in made),
    )
    return {
        "pr": pull["number"] if pull is not None else "",
        "skip": "false" if why == decisions.REVIEW else "true",
        "round": len(made) + 1,
        "cap": cap,
        "reviews": json.dumps([{"head": run["head"], "run": run["id"]} for run in reversed(made)]),
        "why": why,
    }


def budget(gh, repo: str, file: str, head: str, run_id: int) -> Record:
    pull = runs_module.pull_of(gh, repo, head)
    if pull is None:
        return decide(file, None, [], head)
    runs = [
        run
        for run in runs_module.review_runs(gh, repo, file, pull["created_at"])
        if run["id"] != run_id and run["branch"] == pull["branch"]
    ]
    dated = [{**run, "reviewed_at": runs_module.ran_the_model(gh, repo, file, run)} for run in runs]
    return decide(file, pull, [run for run in dated if run["reviewed_at"]], head)


def main() -> int:
    env = os.environ
    file = env["REVIEW_FILE"]
    if file not in REVIEWS:
        raise SystemExit("REVIEW_FILE names no review")
    result = budget(runs_module.gh_api, env["GH_REPO"], file, env["HEAD_SHA"], int(env["RUN_ID"]))
    why = result.pop("why")
    with open(runs_module.output_file(env), "a", encoding="utf-8") as out:
        for key, value in result.items():
            out.write(f"{key}={value}\n")
    if result["skip"] == "true":
        print(f"::notice title=Claude review not run::{reason(file, why)}")
    else:
        print(f"Claude review {result['round']} of {result['cap']} of pull request {result['pr']}: go")
    return 0


if __name__ == "__main__":
    sys.exit(main())

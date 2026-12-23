#!/usr/bin/env python3
"""Publish the answer of the review of a Dependabot pull request, and say its verdict to the resolver (ADR-0063).

Runs in the job `verdict` of .github/workflows/claude-dependabot-review.yml, after the review, with no model and no
secret but the job's token, from the files of the default branch. The reviewer posts nothing: it returns JSON, which
is untrusted, since a prompt injected by the diff can shape it. This script checks it against review.schema.json,
writes each field as one code span on one line (GitHub renders no link, image, HTML or mention in it), refuses the
shape of a credential, posts one comment, and only then writes `verdict` to GITHUB_OUTPUT. The resolver reads that
output, never the comment. A blocker makes the verdict `block`, whatever the field `verdict` says.

Reads REVIEW, PR, HEAD_SHA, RUN_URL, GITHUB_REPOSITORY. Exit 0 with a verdict; without one, 2 for a refused answer,
which the comment says, and 3 when gh fails. Only the standard library: the job installs nothing.
"""

from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent


def _module(name, path):
    """A file of the default branch, by its path: `python3 -I` looks for modules in no folder of the repository."""
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# One checker of a schema, one code span and one way to post for the two publishers.
shared = _module("security_publish", HERE.parent / "claude-security-review" / "publish.py")
decisions = _module("ci_decisions", HERE.parents[1] / "scripts" / "ci_decisions.py")
Refused = shared.Refused
TITLE = "### Claude review of a Dependabot pull request\n\n"
REFUSED = TITLE + (
    "The review returned an output that failed validation; nothing of it is published and it gives no verdict. "
    "The job summary says why.\n"
)


def parse(raw):
    try:
        data = json.loads(raw, parse_constant=shared._no_constant)
    except (ValueError, RecursionError) as error:
        raise Refused(f"$: not JSON ({type(error).__name__})") from None
    shared.check(data, json.loads((HERE / "review.schema.json").read_text(encoding="utf-8")))
    return data


def verdict_of(review):
    return decisions.decide(
        "dependency_update",
        "verdict",
        some_blocker=bool(review["blockers"]),
        approves=review["verdict"] == "approve",
    )


def entries(review):
    """The blockers, then the notes, one text each."""
    span = shared.span
    for number, blocker in enumerate(review["blockers"], start=1):
        place = span(f"{blocker['file']}:{blocker['line']}")
        yield f"\n**Blocker {number}.** {place} {span(blocker['title'])}\n\n{span(blocker['description'])}\n"
    for note in review["notes"]:
        yield f"\nNote, no action before merge: {span(note)}\n"


def render(review, head, run_url, room=None):
    """The whole review; with `room`, what fits in it, and how many entries the summary of the run holds besides."""
    link = f"[Run]({run_url})\n" if shared.RUN_URL.fullmatch(run_url) else ""
    first = f"{TITLE}Commit `{head}`. Verdict: {verdict_of(review)}.\n{link}\n"
    summary = shared.span(review["summary"]) + "\n"
    parts, left = [first], [summary, *entries(review)]
    while left and (room is None or sum(map(len, parts)) + len(left[0]) <= room):
        parts.append(left.pop(0))
    if left:
        parts.append(f"\n{len(left)} more entries are in the summary of the run.\n")
    body = "".join(parts)
    if shared.CREDENTIAL.search(body):
        raise Refused("the answer holds the shape of a credential")
    return body


def main():
    if not os.environ.get("PR", "").isdigit():
        shared.summary("The review was not posted: PR is not a number.")
        return 2
    try:
        review = parse(os.environ.get("REVIEW", ""))
        whole = render(review, os.environ["HEAD_SHA"], os.environ.get("RUN_URL", ""))
        comment = render(review, os.environ["HEAD_SHA"], os.environ.get("RUN_URL", ""), shared.MAX_BODY)
    except Refused as error:
        shared.summary(f"The output of the review was refused: `{error}`.")
        return shared.post(REFUSED) or 2
    shared.summary(whole)
    code = shared.post(comment)
    if code == 0:
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write(f"verdict={verdict_of(review)}\n")
    return code


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Publish the answer of the Claude review on its pull request, and say its verdict to the workflow (ADR-0064).

Runs in the job `Claude review verdict` of .github/workflows/claude-review.yml, after the review, with no model and no
secret but the job's token, from the files of the default branch's commit. The reviewer posts nothing itself: each
session returns JSON (`--json-schema`), which is untrusted, since a prompt injected by the diff can shape it. This
script

  - checks it against review.schema.json (beside this file), with the checker of the security review's publisher;
  - writes every field of it as one code span on one line, where GitHub renders no link, image, HTML or mention;
  - refuses an answer that holds the shape of a credential;
  - posts it, in as many comments as GitHub needs for it, and only then writes the verdict to $GITHUB_OUTPUT and the
    result of the review, for the next one, to RESULT (scripts/ci_review_earlier.py).

The review of a pull request is the sum of those of its parts (scripts/ci_review_parts.py): every Blocker and every
Note. The Blockers an earlier review left open are part of it: each is open until the session that was given it says
why it is settled, so an earlier Blocker no session answers for stays open, with its first words. What the sum says
is a decision of named facts (scripts/ci_review_decisions.py, `verdict`), and a verdict is `block` too whenever the
sessions were not given the whole pull request. The writer of the input says it: INPUT_COMPLETE is `true` and
INPUT_CUT empty for a whole input, and nothing else lets an `approve` through.

The verdict the merge resolver reads is not this comment: it is the step of the workflow that GitHub marks in success
for the value written here (`Verdict approve`, `Verdict block`).

  publish.py post      reads PARTS, the parts of the pull request, and ANSWERS, the directory with the answer about each
                       (.github/claude/answer.py) and `earlier.json`, the Blockers left open by the review before; then
                       PR, HEAD_SHA, INPUT_COMPLETE, INPUT_CUT, INPUT_REFUSED, RUN_URL, RESULT, GITHUB_REPOSITORY. An
                       answer refused, or a part without one, posts a fixed notice and gives no verdict; exit 0, 2 when
                       PR is not a number (nothing posted), or 3 when gh fails (no verdict)

Adapted from cdeust/architect-os .github/claude-review/publish.py. Only the standard library.
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
import sys
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent


def _load(name: str, path: Path) -> Any:
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# One checker of a schema, one code span and one way to post for the two publishers.
shared = _load("security_publish", HERE.parent / "claude-security-review" / "publish.py")
decisions = _load("ci_review_decisions", HERE.parent.parent / "scripts" / "ci_review_decisions.py")

SCHEMA = json.loads((HERE / "review.schema.json").read_text(encoding="utf-8"))
Refused = shared.Refused
span = shared.span
TITLE = "### Claude review\n\n"
REFUSED = TITLE + (
    "The review returned an output that failed validation; nothing of it is published and it gives no verdict. "
    "The job summary says why.\n"
)
# No model ran, and nothing of the pull request is quoted.
REFUSED_INPUT = (
    "review input refused: the pull request carries terminal control bytes; strip them; no review was made.\n"
)
SHA = re.compile(r"[0-9a-f]{40}")
# What the writer of the input says of a cut: its own fixed words and numbers, never a path or a byte of the pull
# request. A value outside this alphabet is not the writer's, and is not published.
CUT = re.compile(r"[a-z0-9 .;]+")
UNSAID = "the writer of the input did not say that it is complete"


def parse(raw: str) -> dict[str, Any]:
    try:
        data = json.loads(raw, parse_constant=shared._no_constant)
    except (ValueError, RecursionError) as error:
        raise Refused(f"$: not JSON ({type(error).__name__})") from None
    shared.check(data, SCHEMA)
    return data


def merged(reviews: list[dict[str, Any]], earlier: list[dict[str, Any]]) -> dict[str, Any]:
    """The review of the whole pull request, from those of its parts and the Blockers left open before it."""
    # Only the session that was given a Blocker can settle it: what another says of its number says nothing.
    why = {(part, one["id"]): one["why"] for part, review in enumerate(reviews, 1) for one in review["settled"]}
    said = [why.get((blocker.get("part"), blocker["id"])) for blocker in earlier]
    return {
        "approve": all(review["verdict"] == decisions.APPROVE for review in reviews),
        "summaries": [review["summary"] for review in reviews],
        "settled": [{**blocker, "why": text} for blocker, text in zip(earlier, said) if text is not None],
        "open": [blocker for blocker, text in zip(earlier, said) if text is None],
        "blockers": [blocker for review in reviews for blocker in review["blockers"]],
        "notes": [note for review in reviews for note in review["notes"]],
    }


def earlier_of(env) -> list[dict[str, Any]]:
    """The Blockers the last review left open, as the writer of the input handed them over; it always does."""
    try:
        return json.loads(shared.handed(Path(env.get("ANSWERS", "")) / "earlier.json"))
    except ValueError:
        raise Refused("the writer of the input did not hand the earlier blockers over") from None


def review_of(env) -> dict[str, Any]:
    """The review the sessions handed over, whole: a part without an answer, or with one that is refused, refuses it."""
    earlier = earlier_of(env)
    if env.get("INPUT_REFUSED") == "true":
        return merged([], earlier)
    reviews = []
    for where, raw in shared.answers(env):
        try:
            reviews.append(parse(raw))
        except Refused as error:
            raise Refused(f"{where}: {error}" if where else str(error)) from None
    return merged(reviews, earlier)


def incomplete(env) -> str | None:
    """What was cut of the input of the review, in the writer's words; None for an input said to be whole."""
    complete, cut = env.get("INPUT_COMPLETE", ""), env.get("INPUT_CUT", "")
    if complete == "true" and cut == "":
        return None
    if complete == "false" and CUT.fullmatch(cut):
        return cut
    return UNSAID


def verdict_of(review: dict[str, Any] | None, env) -> str:
    """The verdict of the review, or of a review whose answers were refused (None)."""
    return decisions.verdict(
        input_complete=incomplete(env) is None,
        all_answered=review is not None,
        all_approve=review is not None and review["approve"],
        blocker_open=review is not None and bool(review["open"] or review["blockers"]),
    )


def listed(title: str, blockers: list[dict[str, Any]], first: int = 1) -> str:
    """Blockers under their title, numbered from `first`; nothing when there is none."""
    if not blockers:
        return ""
    texts = [f"\n**{title}**\n"]
    for rank, blocker in enumerate(blockers, first):
        place = span(f"{blocker['file']}:{blocker['line']}")
        texts.append(f"\n{rank}. {place} {span(blocker['title'])}\n\n   {span(blocker['description'])}\n")
    return "".join(texts)


def render(review: dict[str, Any], env) -> tuple[str, str]:
    """The text of the review, and its last lines, which no comment may cut: the link of the run and the verdict."""
    head, run_url = env.get("HEAD_SHA", ""), env.get("RUN_URL", "")
    if not SHA.fullmatch(head) or not shared.RUN_URL.fullmatch(run_url):
        raise Refused("the head or the run of the review is not what the workflow writes")
    parts = [f"{TITLE}Review of commit `{head}`.\n\n"]
    summaries = [span(summary) for summary in review["summaries"]]
    if len(summaries) == 1:
        parts.append(f"{summaries[0]}\n")
    else:
        parts.extend(f"- Part {part} of {len(summaries)}: {said}\n" for part, said in enumerate(summaries, start=1))
    if env.get("INPUT_REFUSED") == "true":
        parts.append(REFUSED_INPUT)
    parts.append(listed("Blockers", review["blockers"]))
    parts.append(listed("Blockers of an earlier review, still open", review["open"], len(review["blockers"]) + 1))
    if not review["blockers"] and not review["open"]:
        parts.append("\nNo blocker.\n")
    if review["settled"]:
        lines = [f"- {span(one['title'])}: {span(one['why'])}\n" for one in review["settled"]]
        parts.append("\n**Blockers of an earlier review, settled**\n\n" + "".join(lines))
    if review["notes"]:
        lines = [f"- {span(note)}\n" for note in review["notes"]]
        parts.append("\n**Notes, no action before merge**\n\n" + "".join(lines))
    cut = incomplete(env)
    if cut is not None:
        parts.append(f"\nreview input incomplete: {cut}\n\nThe reviewer did not read the whole pull request.\n")
    text = "".join(parts)
    # The whole text, so that no cut between two comments hides a credential.
    if shared.CREDENTIAL.search(text):
        raise Refused("the answer holds the shape of a credential")
    return text, f"\n[View job run]({run_url})\nVerdict: {verdict_of(review, env)}\n"


def result_of(review: dict[str, Any], env) -> dict[str, Any]:
    """What the next review is given of this one: the commit it read, the Blockers still open, and whether it can start
    from there. It cannot when the pull request was not read whole, nor when a session blocked it and named nothing."""
    fields = SCHEMA["properties"]["blockers"]["items"]["required"]
    still = review["blockers"] + review["open"]
    return {
        "head": env["HEAD_SHA"],
        "complete": incomplete(env) is None and (review["approve"] or bool(still)),
        "blockers": [{key: one[key] for key in fields} for one in still],
    }


def tell(env, **outputs: str) -> None:
    """Writes outputs of the step: `verdict`, and `result`, where the result for the next review is."""
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
        out.writelines(f"{name}={value}\n" for name, value in outputs.items())


def publish(env) -> int:
    try:
        review = review_of(env)
        text, last = render(review, env)
    except Refused as error:
        shared.summary(f"The output of the review was refused: `{error}`.")
        code, verdict = shared.post(REFUSED), verdict_of(None, env)
        if code == 0 and verdict != decisions.NONE:
            tell(env, verdict=verdict)
        return code
    cut = incomplete(env)
    if cut is not None:
        shared.summary(f"review input incomplete: {cut}")
    code = shared.post(*shared.comments(text, last))
    if code == 0:
        Path(env["RESULT"]).write_text(json.dumps(result_of(review, env)) + "\n", encoding="utf-8")
        tell(env, result=env["RESULT"], verdict=verdict_of(review, env))
    return code


def main(argv: list[str]) -> int:
    if argv != ["post"]:
        sys.stderr.write("usage: publish.py post\n")
        return 2
    if not os.environ.get("PR", "").isdigit():
        shared.summary("The review was not posted: PR is not a number.")
        return 2
    return publish(os.environ)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

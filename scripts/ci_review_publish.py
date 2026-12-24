#!/usr/bin/env python3
"""Publish the answer of the Claude review on its pull request, and say its verdict to the workflow (ADR-0065).

Runs in the last job of .github/workflows/claude-review.yml, `Claude review verdict of the diff from …`, with no model
and no secret but the job's token, from the files of the default branch's commit. The reviewer posts nothing itself:
each session returns JSON (`--json-schema`), which is untrusted, since a prompt injected by the diff can shape it. This
script

  - checks it against .github/claude-review/review.schema.json, with the checker of scripts/ci_review_security.py;
  - writes every field of it as one code span on one line, where GitHub renders no link, image, HTML or mention;
  - refuses an answer that holds the shape of a credential;
  - writes the result of the review, for the next one, to RESULT (scripts/ci_review_earlier.py), whatever became of the
    answers: when they are refused, or when GitHub refuses the comment, the Blockers that are open stay known, and so
    do the earlier reviews whose result is lost, which nobody was told of;
  - posts it, in as many comments as GitHub needs for it, and only then writes the verdict to $GITHUB_OUTPUT.

The review of a pull request is the sum of those of its parts (scripts/ci_review_parts.py): every Blocker and every
Note. The Blockers an earlier review left open are part of it: each is open until the session that was given it says
why it is settled, so an earlier Blocker no session answers for stays open, with its first words. So does one that an
attempt before found in the same part: a session started again has the input it had, and is not told of it. What the
sum says is a decision of named facts (scripts/ci_review_decisions.py, `verdict`), and a verdict is `block` too
whenever the sessions were not given the whole pull request, or the Blockers of an earlier review are not known. The
writer of the input says both: INPUT_COMPLETE is `true` and INPUT_CUT empty for a whole input, `lost` is empty in
`reviews.json` when no review lost its result, and nothing else lets an `approve` through.

The verdict the merge resolver reads is not this comment: it is the step of the workflow that GitHub marks in success
for the value written here (`Verdict approve`, `Verdict block`).

  ci_review_publish.py post
                       reads PARTS, the parts of the pull request, and ANSWERS, the directory with the answer about each
                       (scripts/ci_review_answer.py), with two files of the writer of the input: `earlier.json`, the
                       Blockers left open by the reviews before, `reviews.json`, which of those this one answers for and
                       which are lost, and `files.json`, what the sessions were shown of each file; then PR, HEAD_SHA,
                       INPUT_COMPLETE, INPUT_CUT, INPUT_REFUSED, RUN_URL, RESULT, GITHUB_REPOSITORY, ATTEMPT, the
                       attempt of the run, and INPUT and SESSIONS, how GitHub says that the job which writes the input
                       and the sessions ended the last time they were started. An answer refused, a part without one or
                       a session that failed posts a notice with the Blockers that the answers name, and gives no
                       verdict; exit 0, 2 when PR is not a number (nothing posted), or 3 when gh fails (no verdict)

Adapted from cdeust/architect-os .github/claude-review/publish.py. Only the standard library.
"""

from __future__ import annotations

import json
import os
import re
import sys
from pathlib import Path
from typing import Any

import ci_review_decisions as decisions
import ci_review_security as shared

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = json.loads((ROOT / ".github/claude-review/review.schema.json").read_text(encoding="utf-8"))
# One checker of a schema, one code span and one way to post for the two publishers.
Refused = shared.Refused
span = shared.span
TITLE = "### Claude review\n\n"
# Why a review approves nothing, by what is missing. The words are the program's own: nothing of an answer is here.
NO_ANSWER = (
    "There is no answer that can be published{}: this review approves nothing, and the next one reads everything "
    "again. The job summary says why.\n"
)
FAILED = "A session failed the last time it was started: this review approves nothing.\n"
NO_INPUT = (
    "What the sessions were to read could not be written this time, so no session read anything: the log of the job that "
    "writes it says why. When the pull request has a newer commit, that one has a review of its own.\n"
)
# No model ran, and nothing of the pull request is quoted.
REFUSED_INPUT = (
    "review input refused: the pull request carries terminal control bytes; strip them; no review was made.\n"
)
SHA = re.compile(r"[0-9a-f]{40}")
incomplete = shared.incomplete


class Unanswered(Refused):
    """The last answer about these parts is missing or refused, each for its reason."""

    def __init__(self, reasons: dict[str, str]) -> None:
        super().__init__("; ".join(f"{where}: {why}" if where else why for where, why in reasons.items()))
        self.parts = ", ".join(reasons)  # empty for the whole one, which has no place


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
    still = {blocker.get("part") for blocker, text in zip(earlier, said) if text is None}
    explained = [
        decisions.explained(
            approves=review["verdict"] == decisions.APPROVE,
            names_blocker=bool(review["blockers"]),
            earlier_open=part in still,
        )
        for part, review in enumerate(reviews, 1)
    ]
    return {
        "approve": all(review["verdict"] == decisions.APPROVE for review in reviews),
        "explained": all(explained),
        "summaries": [review["summary"] for review in reviews],
        "settled": [{**blocker, "why": text} for blocker, text in zip(earlier, said) if text is not None],
        "open": [blocker for blocker, text in zip(earlier, said) if text is None],
        "blockers": [blocker for review in reviews for blocker in review["blockers"]],
        "before": [blocker for review in reviews for blocker in review["before"]],
        "notes": [note for review in reviews for note in review["notes"]],
    }


def written(env, name: str, what: str) -> Any:
    """A list, or lists by name, the writer of the input handed over; it always does."""
    try:
        return json.loads(shared.handed(Path(env.get("ANSWERS", "")) / name))
    except ValueError:
        raise Refused(f"the writer of the input did not hand {what} over") from None


def earlier_of(env) -> list[dict[str, Any]]:
    """The Blockers the reviews before left open."""
    return written(env, "earlier.json", "the earlier blockers")


def found_in(answers: list[str], known: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """The Blockers that these answers name, but those that are known. An answer that is refused has none: the attempt
    that gave it has said so, and has approved nothing."""
    found: list[dict[str, Any]] = []
    for raw in answers:
        try:
            named = parse(raw)["blockers"]
        except Refused:
            continue
        found.extend(blocker for blocker in named if blocker not in (*known, *found))
    return found


def found_beside(env) -> list[dict[str, Any]]:
    """The Blockers that the valid answers of a refused review name, whatever their part and their attempt. One that
    holds the shape of a credential is left out: the result is an artifact, and those of a public repository are."""
    try:
        answers = [raw for _, attempts in shared.answers(env) for raw in attempts]
    except Refused:
        return []
    return [
        blocker
        for blocker in found_in(answers, [])
        if not any(shared.CREDENTIAL.search(shared.visible(str(text))) for text in blocker.values())
    ]


def review_of(env) -> dict[str, Any]:
    """The review the sessions handed over, whole: a part whose last answer is missing or refused refuses it."""
    earlier = earlier_of(env)
    if env.get("INPUT_REFUSED") == "true":
        return merged([], earlier)
    reviews, missing = [], {}
    for where, attempts in shared.answers(env):
        try:
            review = parse(attempts[-1])
            reviews.append({**review, "before": found_in(attempts[:-1], review["blockers"])})
        except Refused as error:
            missing[where] = str(error)
    if missing:
        raise Unanswered(missing)
    return merged(reviews, earlier)


def failed(env) -> bool:
    """Whether a session failed the last time it was started. It handed nothing over, so what it answered before is
    still the last answer about its part: that was read, and is no word of the session that failed."""
    return env.get("INPUT_REFUSED") != "true" and env.get("SESSIONS") != "success"


def reviews_before(env) -> dict[str, list[dict[str, int]]]:
    """The earlier reviews by what this one is to them (scripts/ci_review_later.py, `Before`): `taken`, those it answers
    for; `lost`, those whose result cannot be read; `told`, those of which a review before said so."""
    said = written(env, "reviews.json", "the earlier reviews")
    if not isinstance(said, dict) or not all(isinstance(said.get(name), list) for name in ("taken", "told", "lost")):
        raise Refused("the writer of the input did not say which earlier reviews are known")
    return said


def lost(env) -> list[dict[str, int]] | None:
    """The earlier reviews whose result cannot be read; None when the writer of the input did not say."""
    try:
        return reviews_before(env)["lost"]
    except Refused:
        return None


def verdict_of(review: dict[str, Any] | None, env) -> str:
    """The verdict of the review, or of a review whose answers were refused (None). Every part has its answer when the
    session of each gave a valid one the last time it was started."""
    return decisions.verdict(
        input_complete=incomplete(env) is None,
        results_known=lost(env) == [],
        all_answered=review is not None and not failed(env),
        all_approve=review is not None and review["approve"],
        blocker_open=review is not None and bool(review["open"] or review["blockers"] or review["before"]),
    )


def unknown(env) -> str:
    """Which earlier reviews lost their result, why that blocks, and what to do; nothing when there is none."""
    reviews = lost(env)
    if reviews == []:
        return ""
    if reviews is None:
        return "\nThe writer of the input did not say which earlier reviews are known, so this review blocks.\n"
    runs = dict.fromkeys(review["run"] for review in reviews)
    links = ", ".join(f"[run {run}]({env['RUN_URL'].rpartition('/')[0]}/{run})" for run in runs)
    return (
        f"\nThe result of an earlier review cannot be read ({links}): the Blockers it left open are not known, so "
        "this review read the whole pull request again, and blocks.\n\nTo go on, run the last job of that run "
        "(`Claude review verdict of the diff from …`) again, which gives its result when GitHub still has its answers, "
        "then all the jobs of this run. Or ask for one more review with the label `claude-rereview`: it starts from "
        "this one.\n"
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
    count = 1
    for title, name in (
        ("Blockers", "blockers"),
        ("Blockers that an attempt before this one found, still open", "before"),
        ("Blockers of an earlier review, still open", "open"),
    ):
        parts.append(listed(title, review[name], count))
        count += len(review[name])
    if count == 1:
        parts.append("\nNo blocker.\n")
    if review["settled"]:
        lines = [f"- {span(one['title'])}: {span(one['why'])}\n" for one in review["settled"]]
        parts.append("\n**Blockers of an earlier review, settled**\n\n" + "".join(lines))
    if review["notes"]:
        lines = [f"- {span(note)}\n" for note in review["notes"]]
        parts.append("\n**Notes, no action before merge**\n\n" + "".join(lines))
    parts.append(unknown(env))
    parts.append(shared.not_whole(incomplete(env)))
    text = "".join(parts)
    # The whole text, so that no cut between two comments hides a credential.
    if shared.CREDENTIAL.search(text):
        raise Refused("the answer holds the shape of a credential")
    return text, f"\n[View job run]({run_url})\nVerdict: {verdict_of(review, env)}\n"


def attempts_of(env) -> list[int]:
    """The attempts of this run whose review this result is that of: its own, and each one that answered the same input,
    whose answers are here. An attempt that had another input is not here, and keeps the result it has."""
    try:
        files = shared.files_of(env).values()
    except Refused:
        files = []
    return sorted({int(env["ATTEMPT"])}.union(*files))


def result_of(review: dict[str, Any] | None, env, posted: bool) -> dict[str, Any]:
    """What the next review is given of this one: the attempts it is the result of, the commit it read, what the
    sessions were shown of each file, the Blockers still open, whether it can start from there, the earlier reviews it
    answers for, and those said to be lost, which this one says once its text is `posted`.

    Of a review whose answers were refused (None), every Blocker it was given is still open, and so is each one that a
    part which did answer has found. The result is not `complete`: the next review reads all the parts again."""
    fields = SCHEMA["properties"]["blockers"]["items"]["required"]
    before = reviews_before(env)
    said = posted and review is not None and not failed(env)
    carried = decisions.loss_carried(results_known=not before["lost"], loss_said=said)
    still = review["blockers"] + review["before"] + review["open"] if review else found_beside(env) + earlier_of(env)
    return {
        "attempts": attempts_of(env),
        "head": env["HEAD_SHA"],
        "complete": decisions.resumable(
            input_complete=incomplete(env) is None,
            all_answered=review is not None,
            all_explained=review is not None and review["explained"],
        ),
        "blockers": [{key: one[key] for key in fields} for one in still],
        "taken": before["taken"],
        "told": before["told"] + ([] if carried else before["lost"]),
        "files": written(env, "files.json", "what the sessions were shown"),
    }


def notice(why: str, env) -> tuple[str, str]:
    """What is said of a review that does not have the answer of every session: why, the Blockers that the answers
    name, which the next review is given too, and where to start the sessions again."""
    named = listed("Blockers that the answers name", found_beside(env), 1)
    return TITLE + why + named, linked("Started again, [this run]({}) gives the whole review.", env)


def linked(text: str, env) -> str:
    """The last line of a comment, with the link of the run; nothing when that is not what the workflow writes."""
    run_url = env.get("RUN_URL", "")
    return f"\n{text.format(run_url)}\n" if shared.RUN_URL.fullmatch(run_url) else ""


def tell(env, **outputs: str) -> None:
    """Writes outputs of the step: `verdict`, and `result`, where the result for the next review is."""
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
        out.writelines(f"{name}={value}\n" for name, value in outputs.items())


def answered(env) -> tuple[dict[str, Any] | None, str, str]:
    """The review, its text and its last lines. The notice in place of the text when a session failed, and no review
    either when an answer is missing or refused."""
    try:
        review = review_of(env)
        text, last = render(review, env)
    except Refused as error:
        shared.summary(f"The output of the review was refused: `{error}`.")
        parts = error.parts if isinstance(error, Unanswered) else ""
        return (None, *notice(NO_ANSWER.format(f" about {parts}" if parts else ""), env))
    if failed(env):
        shared.summary(FAILED.rstrip())
        text, last = notice(FAILED, env)
    return review, text, last


def keep(review: dict[str, Any] | None, env, posted: bool) -> bool:
    """Writes the result for the next review; whether there is one. There is none when the writer of the input did not
    hand its lists over, or did not say which results are known: the next review finds none, and says so."""
    try:
        result = result_of(review, env, posted)
    except Refused:
        return False
    Path(env["RESULT"]).write_text(json.dumps(result) + "\n", encoding="utf-8")
    return True


def publish(env) -> int:
    if env.get("INPUT") != "success":
        shared.summary(NO_INPUT.rstrip())
        return shared.post(TITLE + NO_INPUT + linked("[View job run]({})", env))
    review, text, last = answered(env)
    if keep(review, env, posted=False):  # before anything that can fail
        tell(env, result=env["RESULT"])
    cut, verdict = incomplete(env), verdict_of(review, env)
    if review is not None and cut is not None:
        shared.summary(f"review input incomplete: {cut}")
    code = shared.post(*shared.comments(text, last))
    if code == 0:
        keep(review, env, posted=True)
    if code == 0 and verdict != decisions.NONE:
        tell(env, verdict=verdict)
    return code


def main(*arguments: str) -> int:
    if arguments != ("post",):
        sys.stderr.write("usage: ci_review_publish.py post\n")
        return 2
    if not os.environ.get("PR", "").isdigit():
        shared.summary("The review was not posted: PR is not a number.")
        return 2
    return publish(os.environ)


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))

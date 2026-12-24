#!/usr/bin/env python3
"""Publish the findings of the Claude security review on its pull request.

Taken from cdeust/architect-os .github/claude-security-review/publish.py; only the document the header names and the
notice of a review without any answer differ. The publisher of the other review (scripts/ci_review_publish.py) loads
this file for what the two share: the check of a schema, the code span, the comments and how they are posted.

Runs in the job `publish` of .github/workflows/claude-security-review.yml, after the review, with no model and no
secret but the job's token. The reviewer posts nothing itself: it returns JSON (`--json-schema`), which is untrusted,
since a prompt injected by the diff can shape it. This script checks it against findings.schema.json (in
.github/claude-security-review), neutralises what a reader could act on (an @mention, which an app such as Codex obeys
whoever writes it; a line `Verdict:`, which a merge resolver reads; a link, an image, HTML: each field is one code span
on one line after a prefix), refuses an answer that holds the shape of a credential, and writes one comment, or as many
as GitHub needs for the whole answer (ADR-0065).

  ci_review_security.py render
                       reads the JSON on stdin, prints the text of the comments; exit 0, or 2 when the JSON is refused
  ci_review_security.py post
                       reads PARTS, the parts of the pull request, and ANSWERS, the directory with the answer about each
                       (scripts/ci_review_answer.py), then PR, INPUT and SESSIONS, how GitHub says that the job
                       which writes the input and the sessions ended, INPUT_COMPLETE, INPUT_CUT, INPUT_REFUSED, GITHUB_REPOSITORY, RUN_URL; posts the comments with
                       gh. A part whose JSON is refused, or that has none, is named, and the findings of the others
                       are posted; when every one is refused, or none was given, a fixed notice is. The reason goes to
                       GITHUB_STEP_SUMMARY; exit 0, 2 when PR is not a number (nothing posted), or 3 when gh fails

Only the standard library: the job installs nothing.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import unicodedata
from pathlib import Path
from typing import Any, Iterable, Iterator

from ci_github import SILENCE, silent

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = ROOT / ".github/claude-security-review/findings.schema.json"
# source: what the REST API of GitHub answers to a longer comment: "body is too long (maximum is 65536 characters)".
COMMENT_MAX = 65_536
TITLE = "### Claude security review\n\n"
HEADER = (
    f"{TITLE}Advisory: these findings block no merge "
    '(docs/agent-guidance.md, "CI contract for agents and routines").\n'
)
REFUSED = (
    f"{TITLE}The review returned an output that failed validation; "
    "nothing of it is published. The job summary says why.\n"
)
# Every session failed, or was skipped, or the input could not be written: the job `publish` still runs, with nothing
# to validate.
NO_ANSWER = (
    f"{TITLE}No answer of the review reached this job, "
    "so this pull request has no security review.\n"
)
FAILED = (
    "\nA session failed the last time it was started, so this review is not whole: the log of its job says why.\n"
)
# The comment of a pull request the writer of the input refused (terminal control characters): no model ran and
# nothing of the pull request is quoted.
REFUSED_INPUT = (
    f"{TITLE}review input refused: the pull request carries terminal control bytes; "
    "strip them; no review was made.\n"
)
NOTHING = "\nNo security finding passed the filter.\n"
NOTHING_IN_IT = "\nNo security finding passed the filter in the answers that there are.\n"
# source: operational bound on one `gh` call, far above its usual second.
GH_TIMEOUT_SECONDS = 60


class Refused(ValueError):
    """The output of the reviewer does not satisfy the schema.

    Its message is written to the job summary, which GitHub renders: it names a place of the schema (keys the schema
    declares, indexes) and never a byte of the answer, which is untrusted.
    """


def check(value: Any, schema: dict[str, Any], where: str = "$") -> None:
    """Check `value` against the subset of JSON Schema findings.schema.json uses; refuse any other keyword."""
    known = {
        "type", "enum", "required", "properties", "additionalProperties", "items",
        "maxItems", "minLength", "maxLength", "minimum", "maximum",
    }
    unknown = set(schema) - known
    if unknown:
        raise Refused(f"{where}: schema keyword not supported: {sorted(unknown)}")
    if "enum" in schema and value not in schema["enum"]:
        raise Refused(f"{where}: not one of {schema['enum']}")
    kind = schema.get("type")
    if kind == "object":
        if not isinstance(value, dict):
            raise Refused(f"{where}: not an object")
        for key in schema.get("required", []):
            if key not in value:
                raise Refused(f"{where}: missing {key}")
        properties = schema.get("properties", {})
        if schema.get("additionalProperties") is False:
            extra = set(value) - set(properties)
            if extra:
                raise Refused(f"{where}: {len(extra)} unexpected keys")
        for key, inner in value.items():
            if key in properties:
                check(inner, properties[key], f"{where}.{key}")
    elif kind == "array":
        if not isinstance(value, list):
            raise Refused(f"{where}: not an array")
        if len(value) > schema.get("maxItems", len(value)):
            raise Refused(f"{where}: more than {schema['maxItems']} items")
        for index, inner in enumerate(value):
            check(inner, schema.get("items", {}), f"{where}[{index}]")
    elif kind == "string":
        if not isinstance(value, str):
            raise Refused(f"{where}: not a string")
        if not schema.get("minLength", 0) <= len(value) <= schema.get("maxLength", len(value)):
            raise Refused(f"{where}: length out of bounds")
    elif kind in ("integer", "number"):
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise Refused(f"{where}: not a number")
        if kind == "integer" and not isinstance(value, int):
            raise Refused(f"{where}: not an integer")
        if value < schema.get("minimum", value) or value > schema.get("maximum", value):
            raise Refused(f"{where}: out of bounds")
    elif kind is not None:
        raise Refused(f"{where}: schema type not supported: {kind}")


# What renders as nothing: the general categories below, then the default-ignorable code points outside them and the
# blank Braille pattern. Python's unicodedata has no Default_Ignorable_Code_Point property: those ranges are written
# out as Unicode 17 lists them. A Python with an older Unicode reads more code points as unassigned (Cn), so it removes
# more, never less.
# source: https://www.unicode.org/Public/17.0.0/ucd/DerivedCoreProperties.txt, Default_Ignorable_Code_Point.
UNSEEN_CATEGORIES = frozenset({"Cc", "Cf", "Cs", "Co", "Cn", "Zl", "Zp"})
UNSEEN_RANGES = (
    (0x034F, 0x034F),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180D),
    (0x180F, 0x180F),
    (0x2800, 0x2800),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFFA0, 0xFFA0),
    (0xE0100, 0xE01EF),
)
# The line endings of Markdown, as GitHub reads them: CR LF, then a CR alone.
LINE_ENDING = re.compile(r"\r\n?")


def unseen(char: str) -> bool:
    """Whether a character is of the class: it renders as nothing a reader can tell apart."""
    code = ord(char)
    return unicodedata.category(char) in UNSEEN_CATEGORIES or any(low <= code <= high for low, high in UNSEEN_RANGES)


def visible(text: str) -> str:
    """The text as it reads: each line ending of Markdown one line feed, every other character of the class removed (a
    character that renders as nothing does not cut a key or a word), compatibility forms folded (NFKC)."""
    text = LINE_ENDING.sub("\n", text)
    return unicodedata.normalize("NFKC", "".join(c for c in text if c == "\n" or not unseen(c)))


def span(text: str) -> str:
    """Text a reader cannot act on, as one code span on one line.

    In a code span GitHub renders no Markdown link or image, no autolink, no HTML and no entity: they show as text. A
    backtick of the text, which would close the span, becomes an apostrophe. `@` becomes `\uff20`, so no mention
    notifies and no app that reads the raw text sees one. The span is also what keeps a `Verdict:` line out: a field
    is one span on one line, so a line of the comment that holds it begins with a backtick or with the prefix of the
    field, never with `Verdict:`.
    """
    flat = " ".join(line.strip() for line in visible(text).splitlines() if line.strip())
    return "`" + flat.replace("`", "'").replace("@", "\uff20") + "`"


# What the comment must never carry, whatever the reviewer was made to return: a credential of Anthropic or of GitHub.
# source: the prefixes of the keys and OAuth tokens of the Claude Console (sk-ant-) and of GitHub tokens
# (https://github.blog/engineering/platform-security/behind-githubs-new-authentication-token-formats/).
CREDENTIAL = re.compile(r"sk-ant-[A-Za-z0-9_-]{8,}|gh[opsur]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}")
RUN_URL = re.compile(r"https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/actions/runs/[0-9]+")


def _no_constant(name: str) -> Any:
    """`NaN`, `Infinity` and `-Infinity`, which `json` accepts and JSON does not."""
    raise ValueError(name)


def parse(raw: str) -> list[dict[str, Any]]:
    try:
        data = json.loads(raw, parse_constant=_no_constant)
    except (ValueError, RecursionError) as error:
        raise Refused(f"$: not JSON ({type(error).__name__})") from None
    check(data, json.loads(SCHEMA.read_text(encoding="utf-8")))
    return data["findings"]


class NoAnswer(Exception):
    """No session handed an answer over, or there was nothing for them to read."""


def findings_of(env: Any) -> tuple[list[dict[str, Any]], list[str]]:
    """The findings about the parts of the pull request, in order, and the places of the parts without an answer. What
    an attempt before found stays: the session of this one was not told of it."""
    found, unread = [], []
    given = answers(env)
    if not any(raw.strip() for _, attempts in given for raw in attempts):
        raise NoAnswer()
    for where, attempts in given:
        refused = None
        for raw in attempts:
            try:
                found.extend(finding for finding in parse(raw) if finding not in found)
                refused = None
            except Refused as error:
                refused = error
        if refused is not None:
            summary(f"The output of the review was refused{where and f' for {where}'}: `{refused}`.")
            unread.append(where)
    if len(unread) == len(given):
        raise Refused("no part of the pull request has an answer")
    return found, unread


def render(findings: list[dict[str, Any]], run_url: str = "", missing: str = "") -> str:
    parts = [HEADER]
    if RUN_URL.fullmatch(run_url):
        parts.append(f"[Run]({run_url})\n")
    parts.append(missing)
    if not findings:
        parts.append(NOTHING_IN_IT if missing else NOTHING)
    for index, finding in enumerate(findings, start=1):
        parts.append(
            f"\n**{index}. {finding['severity']}** {span(finding['category'])} "
            f"{span(finding['file'] + ':' + str(finding['line']))} (confidence {finding['confidence']:.2f})\n\n"
            f"- Description: {span(finding['description'])}\n"
            f"- Exploit scenario: {span(finding['exploit_scenario'])}\n"
            f"- Recommendation: {span(finding['recommendation'])}\n"
        )
    body = "".join(parts)
    # Every byte of the answer reaches the body through span(), which already removed what renders as nothing.
    if CREDENTIAL.search(body):
        raise Refused("the answer holds the shape of a credential")
    return body


def failed(env: Any) -> bool:
    """Whether a session failed the last time it was started. It handed nothing over, so what it answered before is
    still the last answer about its part: that was read, and is no word of the session that failed."""
    return env.get("INPUT_REFUSED") != "true" and env.get("SESSIONS") != "success"


def missing_of(unread: Iterable[str], env: Any) -> str:
    """What this review lacks, for its reader: the parts without an answer, a session that failed and what was cut of
    the input. Empty when it is whole."""
    named = [f"\nNo answer could be published for {where} of the pull request: its files are not reviewed.\n" for where in unread]
    return "".join([*named, FAILED * failed(env), not_whole(incomplete(env))])


def pieces(line: str, room: int) -> Iterator[str]:
    """A line, in pieces of at most `room` characters, three or more. A code span is closed where it is cut and opened
    again after, and no cut leaves two backticks side by side, which Markdown reads as another span."""
    while len(line) > room:
        for at in range(room, 0, -1):
            inside = "`" if line.count("`", 0, at) % 2 else ""
            if not inside or (at < room and "`" not in line[at - 1 : at + 1]):
                break
        yield line[:at] + inside
        line = inside + line[at:]
    yield line


def comments(text: str, last: str = "", each: str = "") -> list[str]:
    """The text in as many comments as GitHub needs, cut between two lines. `last` ends the last one, unbroken, and
    `each` ends every one. Each begins with the title of the text, and says its place when there are several."""
    title, gap, body = text.partition("\n\n")
    title += gap
    room = COMMENT_MAX - len(title) - len(each) - len(place(len(text), len(text)))
    held = [""]
    for line in [*(piece for line in re.findall(r".*\n|.+$", body) for piece in pieces(line, room)), last]:
        if len(held[-1]) + len(line) > room:
            held.append("")
        held[-1] += line
    places = [place(rank, len(held)) if len(held) > 1 else "" for rank in range(1, len(held) + 1)]
    return [title + where + part + each for where, part in zip(places, held)]


def place(rank: int, count: int) -> str:
    return f"Part {rank} of {count}.\n\n"


def handed(file: Path) -> str:
    """What a job handed over in a file; empty when there is none, which no schema takes."""
    return file.read_text(encoding="utf-8") if file.is_file() else ""


def files_of(env: Any) -> dict[int, dict[int, Path]]:
    """The file of each answer to this input, by part, then by attempt (scripts/ci_review_answer.py). PARTS is what the
    writer of the input said (scripts/ci_review_input.py), so a part without an answer is here, with none."""
    try:
        parts = json.loads(env.get("PARTS", ""))
    except ValueError:
        parts = None
    if not isinstance(parts, list) or parts != list(range(1, len(parts) + 1)) or not parts:
        raise Refused("the writer of the input did not say its parts")
    held: dict[int, dict[int, Path]] = {part: {} for part in parts}
    for file in Path(env.get("ANSWERS", "")).glob("*-*.json"):
        part, _, attempt = file.stem.partition("-")
        if part.isdecimal() and attempt.isdecimal() and int(part) in held:
            held[int(part)][int(attempt)] = file
    return held


def answers(env: Any) -> list[tuple[str, list[str]]]:
    """What the sessions answered about each part of the pull request, in order, with the place of the part, empty when
    it is the whole one. A part without an answer has an empty one. A session can be started again on the input it had:
    its answers come by attempt, and the last one is that of the last attempt (scripts/ci_review_answer.py)."""
    held = files_of(env)
    return [
        (
            f"part {part} of {len(held)}" if len(held) > 1 else "",
            [handed(attempts[number]) for number in sorted(attempts)] or [""],
        )
        for part, attempts in held.items()
    ]


# What the writer of the input says of a cut: its own fixed words and numbers, never a path or a byte of the pull
# request. A value outside this alphabet is not the writer's, and is not published.
CUT = re.compile(r"[a-z0-9 .;]+")
UNSAID = "the writer of the input did not say that it is complete"


def incomplete(env: Any) -> str | None:
    """What was cut of the input of the review, in the writer's words; None for an input said to be whole."""
    complete, cut = env.get("INPUT_COMPLETE", ""), env.get("INPUT_CUT", "")
    if complete == "true" and cut == "":
        return None
    if complete == "false" and CUT.fullmatch(cut):
        return cut
    return UNSAID


def not_whole(cut: str | None) -> str:
    """The lines of a comment that say it, for the reader of the review."""
    if cut is None:
        return ""
    return f"\nreview input incomplete: {cut}\n\nThe reviewer did not read the whole pull request.\n"


def summary(line: str) -> None:
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")


def post(*bodies: str) -> int:
    """Posts each comment, in order. The first one GitHub does not take ends it. An attempt after the first goes on
    where the one before stopped."""
    try:
        for body in bodies[taken(bodies) :]:
            post_one(body)
    except NotTaken as refused:
        summary(f"The findings could not be posted ({refused}).")
        return 3
    return 0


class NotTaken(Exception):
    """GitHub refused a call, or did not answer it."""


def taken(bodies: tuple[str, ...]) -> int:
    """How many of these comments, from the first one, are the last of this review on the pull request.

    A job that got no answer starts again (scripts/ci_job_retry.py), and what it posted before stays, the comment whose
    answer was lost too. One that is there and is not the last word of the review is posted again: another attempt said
    something else after it. A text names its run, so that of another one is never the same."""
    if os.environ.get("GITHUB_RUN_ATTEMPT", "1") == "1":
        return 0
    wanted, title = [body.strip() for body in bodies], bodies[0].partition("\n")[0]
    there = [one for one in posted() if one.partition("\n")[0] == title]
    return max(count for count in range(len(wanted) + 1) if there[len(there) - count :] == wanted[:count])


def posted() -> list[str]:
    """The comments of this workflow's author on the pull request, the oldest first.
    source: https://docs.github.com/en/rest/issues/comments#list-issue-comments, "ordered by ascending ID" """
    listing = f"repos/{os.environ['GITHUB_REPOSITORY']}/issues/{os.environ['PR']}/comments?per_page=100"
    mine = '.[] | select(.user.login == "github-actions[bot]") | .body | tojson'
    # A text can hold U+2028. jq writes it as it is, and splitlines() would end a line there.
    said = gh("api", listing, "--paginate", "--jq", mine).split("\n")
    return [json.loads(line).strip() for line in said if line]


def post_one(body: str) -> None:
    with tempfile.TemporaryDirectory() as scratch:
        file = Path(scratch) / "body.md"
        file.write_text(body, encoding="utf-8")
        gh("pr", "comment", os.environ["PR"], "--repo", os.environ["GITHUB_REPOSITORY"], "--body-file", str(file))


def gh(*arguments: str) -> str:
    """What `gh` writes. When it fails for want of an answer the job says so, and starts again."""
    with tempfile.TemporaryDirectory() as config:
        # A closed environment: the token, the path, and a config directory of its own.
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "GH_TOKEN": os.environ["GH_TOKEN"],
            "GH_CONFIG_DIR": config,
            "GH_PROMPT_DISABLED": "1",
        }
        try:
            done = subprocess.run(
                ["gh", *arguments],
                env=env,
                capture_output=True,
                encoding="utf-8",
                errors="replace",
                timeout=GH_TIMEOUT_SECONDS,
                check=False,
            )
        except subprocess.TimeoutExpired:
            print(SILENCE)
            raise NotTaken("gh was silent") from None
    if done.returncode != 0:
        if silent(done.stderr):
            print(SILENCE)
        raise NotTaken("gh exited with %d" % done.returncode)
    return done.stdout


def main(*arguments: str) -> int:
    if arguments == ("render",):
        try:
            sys.stdout.write(render(parse(sys.stdin.read())))
        except Refused as error:
            sys.stderr.write(f"refused: {error}\n")
            return 2
        return 0
    if arguments == ("post",):
        if not os.environ.get("PR", "").isdigit():
            summary("The findings were not posted: PR is not a number.")
            return 2
        run_url = os.environ.get("RUN_URL", "")
        link = f"\n[Run]({run_url})\n" if RUN_URL.fullmatch(run_url) else ""
        # Only the writer's own word, `true`, says that no model ran.
        if os.environ.get("INPUT_REFUSED") == "true":
            summary("review input refused: the pull request carries terminal control bytes")
            return post(REFUSED_INPUT + link)
        try:
            if os.environ.get("INPUT") != "success":
                raise NoAnswer()
            found, unread = findings_of(os.environ)
            text = render(found, run_url, missing_of(unread, os.environ))
        except NoAnswer:
            summary("No answer of the review reached this job.")
            return post(NO_ANSWER + link)
        except Refused as error:
            summary(f"The review was not published: `{error}`.")
            return post(REFUSED + link)
        return post(*comments(text))
    sys.stderr.write("usage: ci_review_security.py render | post\n")
    return 2


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))

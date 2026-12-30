"""The block of docs/architect-os.md that places this repository in architect-os's loop.

docs/diagrams/three-repositories.svg shows one request cross architect-os,
ai-architect-mcp-spec and this repository. architect-os generates it (npm run
diagram:architecture there) and holds its drawing to its data; this repository
and ai-architect-mcp-spec each hold a copy, byte for byte, and draw none. The look
of the pictures drawn here, docs/diagrams/paper-look.json, is shared the same way.
docs/diagrams/shared-data.sha256 records the SHA-256 of both in the format
`shasum -a 256 -c` reads; a copy that differs from its record is refused. Once a
week the job shared-pictures of marketplace-pins.yml compares both with those of
the other repositories; a person copies a new version here, with its digest.

The block shows that picture, under the description it holds, then what main gives
the loop, from docs/diagrams/codebase-slice.json: each capability with the code
that does it and a test that proves it; one whose file or name is gone is refused.
"""

from __future__ import annotations

import hashlib
import re
from html import unescape

from diagram_evidence import evidence_reasons
from diagram_markdown import Block, figure, link, markdown_text
from diagram_sources import Refused, Repo, is_text, load_json

FOLDER = "docs/diagrams"
SHARED_NAME = "three-repositories.svg"
SHARED_PATH = f"{FOLDER}/{SHARED_NAME}"
SHARED_NAMES = (SHARED_NAME, "paper-look.json")
DIGEST_PATH = f"{FOLDER}/shared-data.sha256"
SLICE_PATH = f"{FOLDER}/codebase-slice.json"
DOCUMENT = "docs/architect-os.md"
STATUS_WORD = re.compile(r"\b(ready|gap|next)\b", re.IGNORECASE)
SAFE_ID = re.compile(r"[a-z0-9]+(-[a-z0-9]+)*")  # used with fullmatch: `$` would admit a trailing newline
DESCRIPTION = re.compile(r'<desc id="d">([^<]+)</desc>')
SLICE_KEYS = {"slice": {"version", "about", "capabilities"}, "capability": {"id", "title", "code", "test"}}


def sha256(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def check_shared(repo: Repo) -> list[str]:
    """Every reason a shared copy is not the one its record names."""
    record = repo.read(DIGEST_PATH)
    if record is None:
        return [f"SHARED_DIGEST_MISSING {DIGEST_PATH}"]
    named = re.fullmatch("".join(rf"([0-9a-f]{{64}}) {{2}}{re.escape(name)}\n" for name in SHARED_NAMES), record)
    if named is None:
        return [f"SHARED_DIGEST_MALFORMED {DIGEST_PATH}"]
    held = [
        (name, digest, repo.read(f"{FOLDER}/{name}")) for name, digest in zip(SHARED_NAMES, named.groups(), strict=True)
    ]
    reasons = [f"SHARED_FILE_MISSING {name}" for name, _, text in held if text is None]
    reasons += [
        f"SHARED_FILE_CHANGED {name}" for name, digest, text in held if text is not None and sha256(text) != digest
    ]
    if not reasons and len(DESCRIPTION.findall(repo.read(SHARED_PATH))) != 1:
        return [f"SHARED_FILE_WITHOUT_DESCRIPTION {SHARED_NAME}"]
    return reasons


def _capability_reasons(cap, repo: Repo, where: str, seen: set[str]) -> list[str]:
    if not isinstance(cap, dict) or set(cap) != SLICE_KEYS["capability"]:
        return [f"SLICE_BAD_SHAPE {where}"]
    known = isinstance(cap["id"], str) and SAFE_ID.fullmatch(cap["id"]) and cap["id"] not in seen
    seen.add(str(cap["id"]))
    reasons = [] if known else [f"SLICE_BAD_ID {where}"]
    if not is_text(cap["title"]) or STATUS_WORD.search(cap["title"]):
        reasons.append(f"SLICE_BAD_TEXT {where}.title")
    return reasons + [
        reason for kind in ("code", "test") for reason in evidence_reasons(repo, cap[kind], kind, f"{where}.{kind}")
    ]


def validate_slice(slice_, repo: Repo) -> list[str]:
    """Every reason the slice is refused: a capability is drawn only when its code and its test hold their names."""
    if not isinstance(slice_, dict) or set(slice_) != SLICE_KEYS["slice"]:
        return ["SLICE_BAD_SHAPE slice"]
    reasons = [] if slice_["version"] == 1 else ["SLICE_BAD_VERSION version"]
    if not isinstance(slice_["capabilities"], list) or not slice_["capabilities"]:
        return reasons + ["SLICE_NOT_LIST capabilities"]
    seen: set[str] = set()
    for index, cap in enumerate(slice_["capabilities"]):
        reasons += _capability_reasons(cap, repo, f"capabilities[{index}]", seen)
    return reasons


def block_lines(picture: str, slice_: dict) -> list[str]:
    description = unescape(DESCRIPTION.findall(picture)[0])
    return [
        figure(SHARED_PATH, description, DOCUMENT),
        "",
        "What this repository's main gives the loop, each with the code that does it and a test that proves it:",
        "",
        "| Capability | Status | Evidence |",
        "| --- | --- | --- |",
        *(
            f"| {markdown_text(cap['title'])} | `ready` | "
            f"{link(cap['code']['path'], 'code', DOCUMENT)} · {link(cap['test']['path'], 'test', DOCUMENT)} |"
            for cap in slice_["capabilities"]
        ),
    ]


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """No picture, since this one is a copy, and the block that shows it."""
    reasons = check_shared(repo)
    if reasons:
        raise Refused(reasons)
    slice_ = load_json(repo, SLICE_PATH)
    reasons = validate_slice(slice_, repo)
    if reasons:
        raise Refused(reasons)
    return {}, [Block(DOCUMENT, "codebase-loop", (SHARED_PATH, SLICE_PATH), block_lines(repo.read(SHARED_PATH), slice_))]

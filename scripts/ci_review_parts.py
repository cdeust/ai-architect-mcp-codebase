#!/usr/bin/env python3
"""Divide the diff a review reads into parts, one for each session (ADR-0065).

`ci_review_input.py` writes the input of a review once, for the whole pull request. A session of Claude reads a bounded
number of tokens, and a pull request has no size: so the diff is divided, and nothing of it is left out. A part holds
whole files, side by side in the order of the diff, so that those of one directory stay together. A file whose diff is
larger than a part goes on in the next ones, cut between two lines, each piece with the head of the file and the
numbers of its own lines, as a hunk of git has them.

The files of a part are in `review-input/parts/`, by its number, and there is always one part at least:

  <n>.diff   the diff the session answers for, after one line that says what it holds
  <n>.txt    the files it has, one per line
  <n>.json   the Blockers of the earlier reviews it answers for: those of its files

  ci_review_parts.py take <part>   gives a session its part, in the `review-input/` of the working directory:
                                   part.diff, part.txt and earlier.json. The other parts are removed.

Taken from cdeust/architect-os scripts/ci_review_parts.py. What differs: a part always has its own files, beside the
diff of the whole pull request, since a later review is divided over what the last one has not read (ADR-1119).

Only the standard library.
"""

from __future__ import annotations

import json
import re
import shutil
import sys
from pathlib import Path
from typing import Any

# How much of the diff one session answers for: it divides the work, and refuses nothing.
# source: the part of the reviews and of the scan of cdeust/architect-os (docs/design/journal/421.md and 429.md):
# 130,000 to 170,000 tokens at 3 to 4 bytes each. Another number would divide the same diff as completely.
PART_BYTES = 512 * 1024
# "A matrix will generate a maximum of 256 jobs per workflow run." Past them, a part holds more.
# source: https://docs.github.com/en/actions/reference/limits
MATRIX = 256
HUNK = re.compile(rb"@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*\n)")
LINE = re.compile(rb"[^\n]*\n|[^\n]+$")
# What `take` gives a session, by the suffix of the file of its part.
GIVEN = {".diff": "part.diff", ".txt": "part.txt", ".json": "earlier.json"}

# A file of the diff, or a piece of one: its path, and its text.
Piece = tuple[str, bytes]


def said(part: int, count: int, since: str) -> bytes:
    """The first line of the diff of a part: what a session holds, and where the rest is."""
    what = (
        f"what the last review, of commit {since}, has not read of the pull request (of each file, what was pushed "
        "after that commit, or its whole change)"
        if since
        else "the diff of the pull request"
    )
    return (
        f"# PART {part} OF {count} of {what}, for the files of review-input/part.txt. Your answer is for them; the "
        "first or the last one may go on in the part beside, which another session answers for. review-input/pr.diff "
        "holds the diff of the whole pull request, to follow what a change here does elsewhere.\n"
    ).encode()


def _numbers(start: int, count: int) -> bytes:
    """One side of the head of a hunk. A side without a line is numbered by the line before it, as git does."""
    return b"%d,%d" % (start if count else start - 1, count)


def pieces(section: bytes, room: int) -> list[bytes]:
    """The diff of one file, in pieces of `room` bytes of lines at most, or of one line."""
    if len(section) <= room:
        return [section]
    opening, found = b"", []
    lines: list[bytes] = []
    size = old = new = 0
    rest = b"\n"

    def close() -> None:
        nonlocal old, new, size, lines
        if not lines:
            return
        before = sum(line[:1] in b" -" for line in lines)
        after = sum(line[:1] in b" +" for line in lines)
        head = b"@@ -%s +%s @@%s" % (_numbers(old, before), _numbers(new, after), rest)
        found.append(opening + head + b"".join(lines))
        old, new, size, lines = old + before, new + after, 0, []

    for line in LINE.findall(section):
        hunk = HUNK.match(line)
        if hunk:
            close()
            old, new, rest = int(hunk[1]) or 1, int(hunk[2]) or 1, hunk[3]
        elif old == 0:
            opening += line
        else:
            # "\ No newline at end of file" says something of the line above it, and stays with it.
            if size + len(line) > room and not line.startswith(b"\\"):
                close()
            lines.append(line)
            size += len(line)
    close()
    return found or [section]


def parts_of(files: list[Piece]) -> list[list[Piece]]:
    """What each session answers for: every line of the diff, once.

    A part holds PART_BYTES at most, or one piece. When that makes more parts than a matrix has jobs, a part holds
    twice as much, and again: a part that may hold everything is one part, so this ends.
    """
    room = PART_BYTES
    while True:
        parts: list[list[Piece]] = [[]]
        held = 0
        for path, section in files:
            for piece in pieces(section, room):
                if held and held + len(piece) > room:
                    parts.append([])
                    held = 0
                parts[-1].append((path, piece))
                held += len(piece)
        if len(parts) <= MATRIX:
            return parts
        room *= 2


def share(earlier: list[dict[str, Any]], parts: list[list[Piece]]) -> None:
    """Says of each earlier Blocker which part answers for it: the first that has its file, or the first of all when
    no part has it."""
    first = {path: rank for rank, held in reversed(list(enumerate(parts, 1))) for path, _ in held}
    for blocker in earlier:
        blocker["part"] = first.get(blocker["file"], 1)


def write(files: list[Piece], names: dict[str, str], last: Any, out: Path) -> int:
    """Writes the diff of each part, the names of its files and the earlier Blockers it answers for, which the last
    review left (ci_review_later.py, `Last`); how many parts."""
    parts, earlier = parts_of(files), last.before.blockers
    share(earlier, parts)
    (out / "parts").mkdir()
    for number, held in enumerate(parts, start=1):
        diff = said(number, len(parts), last.since) + b"".join(piece for _, piece in held)
        listed = "".join(names[path] + "\n" for path in dict.fromkeys(path for path, _ in held))
        (out / "parts" / f"{number}.diff").write_bytes(diff)
        (out / "parts" / f"{number}.txt").write_text(listed, encoding="utf-8")
        given = [blocker for blocker in earlier if blocker["part"] == number]
        (out / "parts" / f"{number}.json").write_text(json.dumps(given, indent=1) + "\n", encoding="utf-8")
    return len(parts)


def take(out: Path, part: str) -> None:
    """Gives the session its part, under the names its prompt reads."""
    parts = out / "parts"
    if not part.isdigit() or not all((parts / f"{part}{suffix}").is_file() for suffix in GIVEN):
        raise SystemExit("the input of the review has no such part")
    for suffix, name in GIVEN.items():
        (parts / f"{part}{suffix}").rename(out / name)
    shutil.rmtree(parts)


def main(*arguments: str) -> None:
    if len(arguments) != 2 or arguments[0] != "take":
        raise SystemExit("usage: ci_review_parts.py take <part>")
    take(Path("review-input"), arguments[1])


if __name__ == "__main__":
    main(*sys.argv[1:])

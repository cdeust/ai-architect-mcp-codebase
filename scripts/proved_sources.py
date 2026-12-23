#!/usr/bin/env python3
"""Keeps the server's copies of proved functions the text that was proved (ADR-0062).

A loop has no table: its input can have any length. So the server compiles the
proved text itself. A copy is that text less the lines that only the prover
reads. They are left out and nothing is written in their place, so that a copy
can only be a part of what was proved.

Usage: proved_sources.py --check | --write
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Each proved file, and the server's copy of it.
COPIES = {
    "rattle/row_rules/src/lib.rt": "src/decisions/rows.rs",
    "rattle/complexity/src/measures.rt": "src/decisions/complexity/measures.rs",
}
# The marks and the clauses that only the prover reads, each on a line of its own.
FOR_THE_PROVER = re.compile(r"#!\[targets\(.*\)\]|#\[total\]|    (requires|ensures) \{.*\}")


def server_copy(proved: str) -> str:
    """The text that rustc and rustfmt take, from a proved file."""
    kept = [line for line in proved.splitlines() if not FOR_THE_PROVER.fullmatch(line)]
    text = "\n".join(kept) + "\n"
    # rustfmt puts the brace after a signature on its line once the clauses are gone.
    text = re.sub(r"^((?:pub )?fn .*)\n\{$", r"\1 {", text, flags=re.MULTILINE)
    return re.sub(r"\n{3,}", "\n\n", text)


def main(arguments: list[str]) -> int:
    if arguments not in (["--check"], ["--write"]):
        print(__doc__, file=sys.stderr)
        return 2
    stale = []
    for proved, copy in COPIES.items():
        text = server_copy((ROOT / proved).read_text(encoding="utf-8"))
        target = ROOT / copy
        if arguments == ["--write"]:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8")
        elif not target.is_file() or target.read_text(encoding="utf-8") != text:
            stale.append(f"{copy} is not the text of {proved}")
    for line in stale:
        print(line, file=sys.stderr)
    if stale:
        print("write the copies again: python3 scripts/proved_sources.py --write", file=sys.stderr)
    return 1 if stale else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

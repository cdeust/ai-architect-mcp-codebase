#!/usr/bin/env python3
"""Draw the pictures of this repository and the blocks of the documents that show them, from the code and their data.

    python3 scripts/codebase_diagrams.py           # check: exit 1 when a picture or a document differs from its sources
    python3 scripts/codebase_diagrams.py --write   # rewrite them

Exit 2 when a source is refused (each reason printed), or when the arguments are
not one of the two forms above.

Each view has its words in docs/diagrams/ and reads the rest where the code holds it:

    diagram_banner     one question and its answer, at the top of README.md, and the languages
    diagram_loop       this repository in architect-os's loop, from a picture that is shared
    diagram_answer     from a repository on a disk to an answer: the languages, the tools
    diagram_playbook   the practices of the playbook that this server helps with, and what is missing
    diagram_inside     the modules of src/ and who uses whom, with the tree of the repository
    diagram_change     from a pull request to a release: the jobs of .github/workflows

A module, a tool, a language, a skill or a job that joins, leaves or is renamed is
refused by its name until the words follow it. A number is read, never written.
Each sentence names the code that does what it says and the test that holds it, or
is listed as one that a person reads. It is refused when one of the two is gone,
when that test is switched off, or when the condition of a job is no longer the one
it was written for. So is a picture that would not read well: on a phone for the pages of
docs/, in the column of the page for the banner. That a
sentence is well said is not checked: a person reads it. Standard library only.
"""

from __future__ import annotations

import sys
from functools import lru_cache
from pathlib import Path

# This directory, so that the views import when Python was started without it.
sys.path.insert(0, str(Path(__file__).resolve().parent))

import diagram_answer  # noqa: E402  (imports follow the path)
import diagram_banner  # noqa: E402
import diagram_change  # noqa: E402
import diagram_inside  # noqa: E402
import diagram_loop  # noqa: E402
import diagram_playbook  # noqa: E402
from diagram_figure import ON_A_PHONE, Unreadable, figure_defects  # noqa: E402
from diagram_frame import READING  # noqa: E402
from diagram_look import Overflow  # noqa: E402
from diagram_markdown import COMMAND, Block, with_block  # noqa: E402
from diagram_sources import Refused, Repo  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
VIEWS = (diagram_banner, diagram_loop, diagram_answer, diagram_playbook, diagram_inside, diagram_change)


@lru_cache(maxsize=None)
def _defects(path: str, svg: str) -> list[str]:
    reading = READING if path == diagram_banner.PICTURE else ON_A_PHONE
    try:
        return [f"PICTURE_DEFECT {path}: {defect}" for defect in figure_defects(svg, reading)]
    except Unreadable as unread:
        return [f"PICTURE_UNREAD {path}: {unread}"]


def _draw_all(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """Every picture and every block; raises Refused with the reasons of all the views, not of the first alone."""
    pictures: dict[str, str] = {}
    blocks: list[Block] = []
    reasons: list[str] = []
    for view in VIEWS:
        try:
            drawn, shown = view.draw(repo)
        except Refused as refused:
            reasons += refused.reasons
        except Overflow as overflow:
            reasons.append(str(overflow))
        else:
            pictures |= drawn
            blocks += shown
    reasons += [defect for path, svg in pictures.items() for defect in _defects(path, svg)]
    if reasons:
        raise Refused(list(dict.fromkeys(reasons)))
    return pictures, blocks


def generate(repo: Repo) -> dict[str, str]:
    """The pictures and the documents the sources give, by path; raises Refused with every reason."""
    pictures, blocks = _draw_all(repo)
    known = {*pictures, diagram_loop.SHARED_PATH}
    left = [f"PICTURE_WITHOUT_VIEW {path}" for path in repo.listing(diagram_loop.FOLDER, "*.svg") if path not in known]
    if left:
        raise Refused(left)
    documents: dict[str, str | None] = {}
    for block in blocks:
        documents[block.document] = with_block(documents.get(block.document, repo.read(block.document)), block)
    return pictures | documents


def stale_views(repo: Repo, views: dict[str, str]) -> list[str]:
    return [path for path, content in views.items() if repo.read(path) != content]


def main(argv: list[str], repo: Repo, write, log) -> int:
    """Check (exit 0 or 1) or `--write`; exit 2 when a source is refused. `write` and `log` are the only effects."""
    writing = argv == ["--write"]
    if argv and not writing:
        log("USAGE: python3 scripts/codebase_diagrams.py [--write]")
        return 2
    try:
        views = generate(repo)
    except Refused as refused:
        for reason in refused.reasons:
            log(reason)
        return 2
    if writing:
        for path, content in views.items():
            write(path, content)
        return 0
    stale = stale_views(repo, views)
    for path in stale:
        log(f"VIEW_STALE {path}: run `{COMMAND}`")
    return 1 if stale else 0


if __name__ == "__main__":

    def _write(path: str, content: str) -> None:
        (ROOT / path).write_text(content, encoding="utf-8", newline="\n")

    sys.exit(main(sys.argv[1:], Repo(ROOT), _write, lambda line: print(line, file=sys.stderr)))

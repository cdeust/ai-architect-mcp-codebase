"""docs/diagrams/codebase-answer.svg: from a repository on a disk to an answer, step by step, with one real answer.

The words are in docs/diagrams/codebase-answer.json. The languages, the tools of
the two profiles and every number are read from the code or from the test that
gives the example. The words of each tool of the short profile are data, and a
tool that joins or leaves that profile is refused until they follow.
"""

from __future__ import annotations

import re

from diagram_markdown import Block, figure
from diagram_rust import ROOT_FILE, Unread, read_crate, shipped
from diagram_server import read_languages, read_tools
from diagram_sources import Refused, Repo
from diagram_story import Lists, description, evidence, read_story, render

DATA = "docs/diagrams/codebase-answer.json"
PICTURE = "docs/diagrams/codebase-answer.svg"
README = "README.md"


def _never(repo: Repo, crate, names: list[str]) -> None:
    """Refuse the picture when the shipped code of the server names one of `names`, which it says it never does."""
    word = re.compile(rf"\b(?:{'|'.join(map(re.escape, names))})\b")
    paths = [ROOT_FILE, *(path for files in crate.files.values() for path in files)]
    found = [(path, word.search(shipped(repo.read(path))[1])) for path in paths]
    reasons = [f"NAME_NOT_EXPECTED {path}:{match.group(0)}" for path, match in found if match]
    if reasons:
        raise Refused(reasons)


def _lists(repo: Repo, data: dict) -> Lists:
    try:
        crate = read_crate(repo)
    except Unread as unread:
        raise Refused([str(unread)]) from None
    _never(repo, crate, data["never"])
    tools, languages = read_tools(repo, crate), read_languages(repo)
    words = data["tools"]
    astray = sorted(set(words) ^ set(tools.core))
    if astray:
        raise Refused([f"TOOL_WITHOUT_WORDS {name}: the words of the short profile are in {DATA}" for name in astray])
    return Lists(
        {
            "core_tools": [(name, words[name]) for name in tools.core],
            "languages": [
                ("In depth", ", ".join(languages.deep)),
                ("Main declarations only", ", ".join(languages.shallow)),
            ],
        },
        {
            "core": str(len(tools.core)),
            "full": str(len(tools.full)),
            "languages": str(len(languages.deep + languages.shallow)),
        },
    )


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the block of the document that shows it."""
    story = read_story(repo, DATA, ("never", "tools"), lambda data: _lists(repo, data))
    lines = [figure(PICTURE, description(story), README), "", *evidence(story, README)]
    return {PICTURE: render(story)}, [Block(README, "codebase-answer", (DATA, "src/"), lines)]

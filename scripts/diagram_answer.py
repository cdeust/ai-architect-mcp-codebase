"""docs/diagrams/codebase-answer.svg: from a repository on a disk to an answer, step by step.

The words are in docs/diagrams/codebase-answer.json. The languages, the tools of
the two profiles and every number are read from the code. The words of each tool of the short profile are data, and a
tool that joins or leaves that profile is refused until they follow. So is a
server that names a network connection, or that starts a program not told here.
"""

from __future__ import annotations

import re

from diagram_markdown import Block, figure
from diagram_rust import ROOT_FILE, Unread, read_crate, shipped
from diagram_server import read_languages, read_tools
from diagram_sources import Refused, Repo
from diagram_story import Lists, description, evidence, read_story, render, told

DATA = "docs/diagrams/codebase-answer.json"
PICTURE = "docs/diagrams/codebase-answer.svg"
DOCUMENT = "docs/how-it-works.md"
# The programs of the crate, which are not among its modules.
PROGRAMS = ("src/main.rs", "src/bin/automatised-pipeline.rs")


# What a program is started with, as the code writes it: a name in quotes, or a value.
STARTED = re.compile(r"\bCommand::new\(\s*([^()]*?)\s*\)")


def _reach_reasons(repo: Repo, crate, never: list[str], starts: dict[str, str]) -> list[str]:
    """Why the shipped code of the server can reach further than the picture says.

    It names one of `never`, which open a connection, or starts a program that is not in `starts`: the name of the
    program, or the file and the value that hold it.
    """
    word = re.compile(rf"\b(?:{'|'.join(map(re.escape, never))})\b")
    paths = [ROOT_FILE, *PROGRAMS, *(path for files in crate.files.values() for path in files)]
    reasons: list[str] = []
    started: set[str] = set()
    for path in paths:
        code, bare = shipped(repo.read(path) or "")
        reasons += [f"NAME_NOT_EXPECTED {path}:{found}" for found in dict.fromkeys(word.findall(bare))]
        for value in STARTED.findall(code):
            name = value.strip('"') if value.startswith('"') else f"{path}:{value}"
            started.add(name)
            reasons += [] if name in starts else [f"PROGRAM_NOT_EXPECTED {path}:{value}"]
    return reasons + [f"PROGRAM_GONE {name}" for name in starts if name not in started]


def _lists(repo: Repo, data: dict) -> Lists:
    try:
        crate = read_crate(repo)
    except Unread as unread:
        raise Refused([str(unread)]) from None
    reasons = _reach_reasons(repo, crate, data["never"], data["starts"])
    if reasons:
        raise Refused(reasons)
    tools, languages = read_tools(repo, crate), read_languages(repo)
    words = data["tools"]
    astray = sorted(set(words) ^ set(tools.core))
    if astray:
        raise Refused([f"TOOL_WITHOUT_WORDS {name}: the words of the short profile are in {DATA}" for name in astray])
    return Lists(
        {
            "core_tools": [(name, words[name]) for name in tools.core],
            "languages": [
                ("In depth", "{deep}"),
                ("Main declarations only", "{shallow}"),
            ],
        },
        {
            "deep": ", ".join(languages.told(languages.deep)),
            "shallow": ", ".join(languages.told(languages.shallow)),
            "core": str(len(tools.core)),
            "full": str(len(tools.full)),
            "languages": str(len(languages.deep + languages.shallow)),
        },
    )


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the block of the document that shows it."""
    story = read_story(repo, DATA, ("never", "starts", "tools"), lambda data: _lists(repo, data))
    lines = [figure(PICTURE, description(story), DOCUMENT), "", *told(story), "", *evidence(story, DOCUMENT)]
    return {PICTURE: render(story)}, [Block(DOCUMENT, "codebase-answer", (DATA, "src/"), lines)]

"""docs/diagrams/codebase-playbook.svg: the practices of the playbook that this server helps with.

The words are in docs/diagrams/codebase-playbook.json. Each practice of the
playbook's figure stands there once, with its cards or with the reason why it is
elsewhere, so none is left out in silence. The skills are those of skills/, and
the card that says what is missing is refused once nothing is missing.
"""

from __future__ import annotations

import re

from diagram_markdown import Block, figure, markdown_text
from diagram_server import read_languages
from diagram_sources import Refused, Repo, is_text, shape_reasons
from diagram_story import Lists, description, evidence, read_story, render, told

DATA = "docs/diagrams/codebase-playbook.json"
PICTURE = "docs/diagrams/codebase-playbook.svg"
DOCUMENT = "docs/architect-os.md"
OWN = ("playbook", "skills", "unsafe_check")
PLAYBOOK = ("title", "figure", "pdf", "sha256", "practices")
STATUSES = ("ready", "gap")


def _practice_reasons(practices: list[dict]) -> list[str]:
    """Why a practice says neither which cards show it nor why it is elsewhere, or says both."""
    reasons: list[str] = []
    for index, practice in enumerate(practices):
        where = f"playbook.practices[{index}]"
        wrong = shape_reasons(practice, ("title", "column", "page"), ("cards", "outside"), where)
        if not wrong and ("cards" in practice) == is_text(practice.get("outside")):
            wrong = [f"PRACTICE_NOT_PLACED {practice['title']}: give its cards, or why it is elsewhere"]
        reasons += wrong
    return reasons


def _card_reasons(data: dict) -> list[str]:
    """Why the cards are not those of the practices, each once and in order, with a status of the legend."""
    named = [name for practice in data["playbook"]["practices"] for name in practice.get("cards", [])]
    drawn = [given["id"] for given in data["cards"]]
    legend = tuple(status for status, _ in data.get("legend", []))
    return [
        *(
            []
            if named == drawn
            else [f"CARDS_NOT_OF_PRACTICES {DATA}: the practices name {named}, the cards are {drawn}"]
        ),
        *([] if legend == STATUSES else [f"LEGEND_NOT_OF_STATUSES {DATA}: {legend}"]),
        *(f"STATUS_UNKNOWN {given['id']}" for given in data["cards"] if given.get("status") not in STATUSES),
    ]


def _unsafe_check(repo: Repo, data: dict) -> str:
    """The languages where unsafe code is looked for; the card of the gap is refused once they are all of them."""
    asked = data["unsafe_check"]
    found = re.search(rf"\b{asked['constant']}: &\[&str\] = &\[([^\]]*)\];", repo.read(asked["path"]) or "")
    checked = set(re.findall(r'"(\w+)"', found[1])) if found else set()
    names = read_languages(repo).named
    if not checked or not checked <= set(names):
        raise Refused([f"LANGUAGES_UNREAD {asked['path']}:{asked['constant']}"])
    status = next((given.get("status") for given in data["cards"] if given["id"] == asked["gap"]), None)
    if (status == "gap") != (checked != set(names)):
        raise Refused(
            [f"STATUS_NOT_TRUE {asked['gap']}: {len(checked)} of {len(names)} languages are checked, not {status}"]
        )
    return ", ".join(name for key, name in names.items() if key in checked)


def _skills(repo: Repo, data: dict) -> list[tuple[str, str]]:
    held = [path.split("/")[1] for path in repo.listing("skills", "*/SKILL.md")]
    astray = sorted(set(held) ^ set(data["skills"]))
    if astray:
        raise Refused([f"SKILL_WITHOUT_WORDS {name}: the words of the skills are in {DATA}" for name in astray])
    return [(name, says) for name, says in data["skills"].items()]


def _lists(repo: Repo, data: dict) -> Lists:
    playbook = data["playbook"]
    reasons = (
        shape_reasons(playbook, PLAYBOOK, (), "playbook")
        or _practice_reasons(playbook["practices"])
        or _card_reasons(data)
    )
    if reasons:
        raise Refused(reasons)
    pages = {
        f"page_{name}": f"playbook, p. {practice['page']}"
        for practice in playbook["practices"]
        for name in practice.get("cards", [])
    }
    outside = [(practice["title"], practice["outside"]) for practice in playbook["practices"] if "outside" in practice]
    return Lists(
        {"skills": _skills(repo, data), "outside": outside}, {**pages, "unsafe_checked": _unsafe_check(repo, data)}
    )


def _source(playbook: dict) -> str:
    """Where the practices come from, for a reader who wants to compare."""
    title = markdown_text(playbook["title"])
    where = f"[{title}]({playbook['pdf']}), {playbook['figure']}"
    return f"The practices are those of {where} (PDF, SHA-256 `{playbook['sha256']}`)."


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the block of the document that shows it."""
    story = read_story(repo, DATA, OWN, lambda data: _lists(repo, data))
    lines = [
        figure(PICTURE, description(story), DOCUMENT),
        "",
        *told(story),
        "",
        _source(story.data["playbook"]),
        "",
        *evidence(story, DOCUMENT),
    ]
    return {PICTURE: render(story)}, [Block(DOCUMENT, "codebase-playbook", (DATA, "src/"), lines)]

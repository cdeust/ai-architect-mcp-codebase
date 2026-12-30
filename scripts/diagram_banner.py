"""assets/banner.svg: the one picture of README.md, a question and its answer on less than one screen of a phone.

The words are in docs/diagrams/codebase-banner.json. How many callers the answer
names, and of which kind, is read from the test that asks the question: a banner
that says otherwise is stale. Each sentence names the code and the test that hold
it, or is one that a person reads (diagram_evidence). The languages that the
README lists under it are read from the parser.
"""

from __future__ import annotations

from html import escape

from diagram_cards import PAPER, Piece, View, panel, picture, prose, space, stack, step, tally
from diagram_evidence import claim_reasons, sentence_reasons
from diagram_markdown import Block
from diagram_server import read_languages
from diagram_sources import Refused, Repo, Words, load_json, shape_reasons
from diagram_story import sentence

DATA = "docs/diagrams/codebase-banner.json"
PICTURE = "assets/banner.svg"
DOCUMENT = "README.md"
KEYS = ("version", "about", "kicker", "title", "lead", "facts", "steps", "holds")
STEP_KEYS = ("title", "says", "colour")
# How wide a page shows it: a phone gives it less, and a wide screen keeps what is under it in sight.
SHOWN = 460
# From one step to the next: less than between the cards of a long picture, so that the whole of this one is in sight.
BETWEEN = 10


def read_banner(repo: Repo) -> dict:
    """The data with its values; raises Refused with every reason."""
    data = load_json(repo, DATA)
    shape = shape_reasons(data, KEYS, ("plain",), DATA)
    for index, given in enumerate([] if shape else data["steps"]):
        shape += shape_reasons(given, STEP_KEYS, ("tally",), f"steps[{index}]")
    if shape:
        raise Refused(shape)
    texts = [data["lead"], *(given["says"] for given in data["steps"])]
    reasons = [*claim_reasons(repo, data["holds"], "banner.holds"), *sentence_reasons(texts, data, "banner")]
    if reasons:
        raise Refused(reasons)
    words = Words(repo, data["facts"], {})
    said = {key: words.fill(data[key], key) for key in ("kicker", "title", "lead")}
    said["steps"] = [
        {
            "title": words.fill(given["title"], "steps"),
            "says": words.fill(given["says"], "steps"),
            "colour": given["colour"],
            "tally": [(name, words.fill(f"{{{count}}}", "steps")) for name, count in given.get("tally", [])],
        }
        for given in data["steps"]
    ]
    if words.finish():
        raise Refused(words.finish())
    return said


def description(said: dict) -> str:
    """The banner in words, for a reader who does not see it."""
    told = [sentence(said["title"]), said["lead"]]
    for index, given in enumerate(said["steps"]):
        counts = [sentence(f"{name}: {count}") for name, count in given["tally"]]
        told += [f"{index + 1}. {given['title']}:", given["says"], *counts]
    return " ".join(told)


def _step(index: int, given: dict) -> Piece:
    ink = PAPER[given["colour"]]
    counts = [(name, int(count), ink) for name, count in given["tally"]]
    shown = [space(8), panel([tally(counts, "banner")])] if counts else []
    return step(index + 1, given["title"], ink, [prose(given["says"], "banner"), *shown])


def _languages(repo: Repo) -> str:
    """The languages by their names, and how many, as the README says them."""
    found = read_languages(repo)
    *others, last = found.deep + found.shallow
    return f"**Reads {len(others) + 1} languages:** {', '.join(others)} and {last}."


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the two blocks of the document: the one that shows it, and the languages."""
    said = read_banner(repo)
    says = description(said)
    view = View(said["kicker"], said["title"], said["lead"], says, f"{DATA} and src/")
    steps = [each for index, given in enumerate(said["steps"]) for each in (_step(index, given), space(BETWEEN))]
    image = f'  <img src="{PICTURE}" alt="{escape(says)}" width="{SHOWN}"/>'
    return {PICTURE: picture(view, [stack(steps)])}, [
        Block(DOCUMENT, "codebase-banner", (DATA, "tests/"), [image]),
        Block(DOCUMENT, "codebase-languages", ("src/",), [_languages(repo)]),
    ]

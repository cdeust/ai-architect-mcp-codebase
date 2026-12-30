"""assets/banner.svg: the one picture of README.md, a question and its answer on less than one screen of a phone.

The words are in docs/diagrams/codebase-banner.json. The answer is the one that a
release of the server gave, byte for byte, in the file that `example` names: the
picture and the text of README.md take the function, its callers and their number
from there, so they show the same example. Each sentence names the code and the
test that hold it, or is one that a person reads (diagram_evidence). The
languages that the README lists under it are read from the parser.
"""

from __future__ import annotations

from html import escape

from diagram_cards import LEFT, PAPER, WORD, Piece, Room, View, panel, picture, prose, space, stack, step, within
from diagram_evidence import claim_reasons, sentence_reasons
from diagram_markdown import Block
from diagram_server import read_languages
from diagram_sources import Refused, Repo, Words, load_json, shape_reasons
from diagram_story import sentence

DATA = "docs/diagrams/codebase-banner.json"
PICTURE = "assets/banner.svg"
DOCUMENT = "README.md"
KEYS = ("version", "about", "kicker", "title", "lead", "example", "steps", "holds")
STEP_KEYS = ("title", "says", "colour")
# `answer` is the file with what the server returned; the others say what it was asked about, and which server.
EXAMPLE_KEYS = ("answer", "library", "home", "version", "release")
# How wide a page shows it: a phone gives it less, and a wide screen keeps what is under it in sight.
SHOWN = 460
# Its width in units: three quarters of that of the other pictures, so that a phone shows its text a third larger.
WIDTH = 540
CARD = Room(LEFT, WIDTH - 2 * LEFT)
# From one step to the next: less than between the cards of a long picture, so that the whole of this one is in sight.
BETWEEN = 12


def _short(qualified_name: str) -> str:
    """The name of a function without its file and its type."""
    return qualified_name.rpartition("::")[2]


def read_example(repo: Repo, given) -> dict:
    """What the server was asked, and the callers that it named; raises Refused when its answer is another kind of one.

    The words around it say that more callers may exist: an answer that is not marked so needs other words.
    """
    if shape_reasons(given, EXAMPLE_KEYS, (), "example"):
        raise Refused(["DATA_BAD_SHAPE example"])
    answer = load_json(repo, given["answer"])
    callers = [each["qualified_name"] for each in answer.get("callers", [])]
    said = (answer.get("tool"), answer.get("callers_total"), answer.get("epistemic"))
    if not callers or said != ("get_impact", len(callers), "lower-bound"):
        raise Refused([f"EXAMPLE_NOT_READ {given['answer']}: {said}, {len(callers)} callers listed"])
    return {**given, "tool": said[0], "label": said[2], "function": _short(answer["qualified_name"]), "callers": callers}


def read_banner(repo: Repo) -> dict:
    """The data with its values; raises Refused with every reason."""
    data = load_json(repo, DATA)
    shape = shape_reasons(data, KEYS, ("plain",), DATA)
    for index, given in enumerate([] if shape else data["steps"]):
        shape += shape_reasons(given, STEP_KEYS, ("shows",), f"steps[{index}]")
        shape += [] if given.get("shows", "callers") == "callers" else [f"LIST_UNKNOWN steps[{index}]"]
    if shape:
        raise Refused(shape)
    texts = [data["lead"], *(given["says"] for given in data["steps"])]
    reasons = [*claim_reasons(repo, data["holds"], "banner.holds"), *sentence_reasons(texts, data, "banner")]
    if reasons:
        raise Refused(reasons)
    example = read_example(repo, data["example"])
    values = {key: example[key] for key in ("function", "library")}
    words = Words(repo, {}, {**values, "callers": str(len(example["callers"]))})
    said = {key: words.fill(data[key], key) for key in ("kicker", "title", "lead")}
    said["steps"] = [
        {
            "title": words.fill(given["title"], "steps"),
            "says": words.fill(given["says"], "steps"),
            "colour": given["colour"],
            "names": [_short(each) for each in example["callers"]] if "shows" in given else [],
        }
        for given in data["steps"]
    ]
    if words.finish():
        raise Refused(words.finish())
    return {**said, "example": example}


def description(said: dict) -> str:
    """The banner in words, for a reader who does not see it."""
    told = [sentence(said["title"]), said["lead"]]
    for index, given in enumerate(said["steps"]):
        names = [sentence(", ".join(given["names"]))] if given["names"] else []
        told += [f"{index + 1}. {given['title']}:", given["says"], *names]
    return " ".join(told)


def _step(index: int, given: dict) -> Piece:
    ink, room = PAPER[given["colour"]], within(CARD)
    names = [prose([name], "banner", Room(room.x + 16, room.width - 32), WORD) for name in given["names"]]
    shown = [space(8), panel(names, room=room)] if names else []
    return step(index + 1, given["title"], ink, [prose(given["says"], "banner", room), *shown], CARD)


def _languages(repo: Repo) -> str:
    """The languages by their names, and how many, as the README says them."""
    found = read_languages(repo)
    *others, last = found.told(found.deep + found.shallow)
    return f"**Reads {len(others) + 1} languages:** {', '.join(others)} and {last}."


def _quoted(name: str) -> str:
    """A name as the server gives it. A narrow page may cut the line after the file, and the text keeps every letter."""
    file, colons, rest = escape(name).partition("::")
    return f"<code>{file}{colons}<wbr>{rest}</code>"


def _answer(example: dict) -> list[str]:
    """The question and its answer, as the README tells them: a list, since a phone scrolls a block of code sideways."""
    library = f"[{example['library']}]({example['home']}/tree/v{example['version']}) {example['version']}"
    return [
        f"*Who calls `{example['function']}` in the Python library {library}?*",
        "",
        *(f"- {_quoted(name)}" for name in example["callers"]),
        "",
        f"These are the names that the tool `{example['tool']}` of release {example['release']} returns. "
        f"It marks the list `{example['label']}`: more callers may exist.",
    ]


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the blocks of the document: the picture, the languages, the example in full."""
    said = read_banner(repo)
    says, answer = description(said), said["example"]["answer"]
    view = View(said["kicker"], said["title"], said["lead"], says, f"{DATA} and {answer}", width=WIDTH)
    steps = [each for index, given in enumerate(said["steps"]) for each in (_step(index, given), space(BETWEEN))]
    image = f'  <img src="{PICTURE}" alt="{escape(says)}" width="{SHOWN}"/>'
    return {PICTURE: picture(view, [stack(steps)])}, [
        Block(DOCUMENT, "codebase-banner", (DATA, answer), [image]),
        Block(DOCUMENT, "codebase-languages", ("src/",), [_languages(repo)]),
        Block(DOCUMENT, "codebase-example", (DATA, answer), _answer(said["example"])),
    ]

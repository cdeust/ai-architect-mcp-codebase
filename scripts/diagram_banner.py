"""assets/banner.svg: the one picture of README.md, a question and its answer in three steps.

The words are in docs/diagrams/codebase-banner.json. The answer is the one that a
release of the server gave, byte for byte, in the file that `example` names: the
picture and the text of README.md take the function, its callers and their number
from there, so they show the same example. Each sentence names the code and the
test that hold it, or is one that a person reads (diagram_evidence). Its frame is
in diagram_frame. The languages that the README lists under it are read from the
parser.
"""

from __future__ import annotations

from html import escape

from diagram_cards import listed
from diagram_evidence import claim_reasons, sentence_reasons
from diagram_frame import Banner, Step, banner
from diagram_look import PAPER
from diagram_markdown import Block, markdown_text
from diagram_server import read_languages
from diagram_sources import Refused, Repo, Words, load_json, shape_reasons
from diagram_story import sentence

DATA = "docs/diagrams/codebase-banner.json"
PICTURE = "assets/banner.svg"
DOCUMENT = "README.md"
KEYS = ("version", "about", "kicker", "title", "example", "steps", "holds")
STEP_KEYS = ("by", "title", "says")
# `answer` is the file with what the server returned; the others say what it was asked about, and which server.
EXAMPLE_KEYS = ("answer", "library", "home", "version", "release")
# Who acts at a step: the tag, the ink and the sheet of its card. The server acts on a tinted sheet.
ACTORS = {
    "server": ("THE SERVER", PAPER["isolated"], PAPER["isolatedSheet"]),
    "assistant": ("YOUR ASSISTANT", PAPER["accentInk"], PAPER["sheet"]),
}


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
    return {
        **given,
        "tool": said[0],
        "label": said[2],
        "function": _short(answer["qualified_name"]),
        "callers": callers,
    }


def _step_reasons(steps) -> list[str]:
    """Why these are not steps that the banner can draw."""
    if not isinstance(steps, list) or not steps:
        return ["DATA_BAD_SHAPE steps"]
    reasons: list[str] = []
    for index, given in enumerate(steps):
        if shape := shape_reasons(given, STEP_KEYS, ("shows",), f"steps[{index}]"):
            reasons += shape
            continue
        reasons += [] if given["by"] in ACTORS else [f"ACTOR_UNKNOWN steps[{index}]: {given['by']}"]
        reasons += [] if given.get("shows", "callers") == "callers" else [f"LIST_UNKNOWN steps[{index}]"]
    return reasons


def read_banner(repo: Repo) -> dict:
    """The data with its values; raises Refused with every reason."""
    data = load_json(repo, DATA)
    if shape := shape_reasons(data, KEYS, ("plain",), DATA) or _step_reasons(data["steps"]):
        raise Refused(shape)
    texts = [given["says"] for given in data["steps"]]
    reasons = [*claim_reasons(repo, data["holds"], "banner.holds"), *sentence_reasons(texts, data, "banner")]
    if reasons:
        raise Refused(reasons)
    example = read_example(repo, data["example"])
    words = Words(repo, {}, {"function": example["function"], "callers": str(len(example["callers"]))})
    said = {key: words.fill(data[key], key) for key in ("kicker", "title")}
    said["steps"] = [
        {
            "by": given["by"],
            "title": words.fill(given["title"], "steps"),
            "says": words.fill(given["says"], "steps"),
            "names": [_short(each) for each in example["callers"]] if "shows" in given else [],
        }
        for given in data["steps"]
    ]
    if words.finish():
        raise Refused(words.finish())
    return {**said, "example": example}


def description(said: dict) -> str:
    """The banner in words, for a reader who does not see it."""
    told = [sentence(said["title"])]
    for index, given in enumerate(said["steps"]):
        names = [sentence(", ".join(given["names"]))] if given["names"] else []
        told += [f"{index + 1}. {given['title']}:", given["says"], *names]
    return " ".join(told)


def _step(given: dict) -> Step:
    """The card of a step. The names that the server returned are in bold."""
    names = [("legend", listed(given["names"]))] if given["names"] else []
    tag, ink, sheet = ACTORS[given["by"]]
    return Step(tag, given["title"], ink, sheet, [("brick-text", given["says"]), *names])


def _languages(repo: Repo) -> str:
    """The languages by their names, and how many, as the README says them."""
    found = read_languages(repo)
    *others, last = found.told(found.deep + found.shallow)
    return f"**Reads {len(others) + 1} languages:** {', '.join(others)} and {last}."


def _answer(example: dict) -> list[str]:
    """The question and its answer, as the README tells them: a list, since a phone scrolls a block of code sideways.

    A phone cuts a long name where its line ends, so the name of the function stands before what the server returned.
    """
    library = f"[{example['library']}]({example['home']}/tree/v{example['version']}) {example['version']}"
    return [
        f"*Who calls `{example['function']}` in the Python library {library}?*",
        "",
        *(f"- **{markdown_text(_short(name))}**: `{name}`" for name in example["callers"]),
        "",
        f"After each name is what the tool `{example['tool']}` of release {example['release']} returns. "
        f"It marks the list `{example['label']}`: more callers may exist.",
    ]


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the blocks of the document: the picture, the languages, the example in full."""
    said = read_banner(repo)
    says, answer = description(said), said["example"]["answer"]
    steps = [_step(given) for given in said["steps"]]
    image = f'  <img src="{PICTURE}" alt="{escape(says)}"/>'
    return {PICTURE: banner(Banner(said["kicker"], said["title"], says, f"{DATA} and {answer}", steps))}, [
        Block(DOCUMENT, "codebase-banner", (DATA, answer), [image]),
        Block(DOCUMENT, "codebase-languages", ("src/",), [_languages(repo)]),
        Block(DOCUMENT, "codebase-example", (DATA, answer), _answer(said["example"])),
    ]

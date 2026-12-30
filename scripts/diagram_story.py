"""A story in steps: a picture that draws the least of each step, and the text that tells it whole beside the picture.

The words are data (a file of docs/diagrams/). What the code says is not: a
number comes from a fact, a list from a reader that the view brings under a name,
and each sentence stands in `holds` with the code that does what it says and the
test that proves it (diagram_evidence). A sentence without them is refused, and so
is a list that nobody shows.

The picture is read on a phone, so a card has few words: its title, the sentences
that `draws` picks among its own, and what stops it. The document has
every sentence, under the picture (`told`), then what holds each one (`evidence`).
"""

from __future__ import annotations

from collections.abc import Callable
from typing import NamedTuple

from diagram_cards import (
    FLUSH,
    PAPER,
    Card,
    Piece,
    View,
    card,
    closing,
    listed,
    picture,
    prose,
    space,
    stops,
)
from diagram_evidence import claim_reasons, sentence_reasons, sentences
from diagram_markdown import claim_table, folded, markdown_text
from diagram_sources import Refused, Repo, Words, load_json, shape_reasons

KEYS = ("version", "about", "kicker", "title", "lead", "facts", "holds", "cards")
CARD_KEYS = ("id", "tag", "title", "says", "draws", "colour", "holds")
CARD_OPTIONS = ("aside", "rows", "terms", "shows", "stops", "status", "plain")
CLOSING_KEYS = ("title", "says", "draws")
CLOSING_OPTIONS = ("shows", "rows", "holds", "plain")
Rows = list[tuple[str, str]]


class Story(NamedTuple):
    """The data of a picture, with its texts filled in and its lists read. `where` is its file."""

    where: str
    data: dict
    claims: list[dict]
    plain: list[str]


class Lists(NamedTuple):
    """What a view reads in the code for its cards: rows of a name and what it means, and numbers by their name."""

    rows: dict[str, Rows]
    numbers: dict[str, str]


def _fill_rows(rows: Rows, words: Words, where: str) -> Rows:
    return [(words.fill(name, where), words.fill(says, where)) for name, says in rows]


def _parts(data: dict) -> list[tuple[str, dict, list[str]]]:
    """Every part of the picture that says something: its name, what holds it, and its texts as the data writes them."""
    lead = [("lead", data, [data["lead"]])]
    foot = [("closing", data["closing"], [data["closing"]["says"]])] if "closing" in data else []
    cards = [
        (given["id"], given, [given["says"], *([f"Stops if {given['stops']}"] if "stops" in given else [])])
        for given in data["cards"]
    ]
    return [
        (where, part, [*texts, *(says for key in ("rows", "terms") for _, says in part.get(key, []))])
        for where, part, texts in [*lead, *cards, *foot]
    ]


def _drawn_reasons(data: dict) -> list[str]:
    """Why what the picture draws is not made of sentences of the same part, which are held."""
    reasons: list[str] = []
    for where, part, texts in _parts(data)[1:]:
        said = [each for text in texts for each in sentences(text)]
        draws = part["draws"]
        if not isinstance(draws, list) or not draws:
            reasons.append(f"DATA_NOT_LIST {where}.draws")
        else:
            reasons += [f"DRAWN_NOT_SAID {where}: {each}" for each in draws if each not in said]
    return reasons


def _with_lists(data: dict, lists: Lists) -> list[str]:
    """Put each list where the data asks for it, before the rows that stand there; give those that nothing names."""
    asking = [*data["cards"], *([data["closing"]] if "closing" in data else [])]
    asked = {part["shows"]: part.get("id", "closing") for part in asking if "shows" in part}
    for part in asking:
        part["rows"] = [*lists.rows.get(part.get("shows"), []), *part.get("rows", [])]
    return [f"LIST_UNKNOWN {where}:{name}" for name, where in asked.items() if name not in lists.rows] + [
        f"LIST_NOT_SHOWN {name}" for name in lists.rows if name not in asked
    ]


def _fill(part: dict, words: Words, where: str) -> None:
    """Put the values in the texts of a part of the picture, and in those of its claims."""
    for key in ("tag", "title", "says", "aside", "stops"):
        if key in part:
            part[key] = words.fill(part[key], f"{where}.{key}")
    for key in ("rows", "terms"):
        part[key] = _fill_rows(part.get(key, []), words, f"{where}.{key}")
    if "draws" in part:
        part["draws"] = [words.fill(each, f"{where}.draws") for each in part["draws"]]
    for claim in part.get("holds", []):
        claim["claim"] = words.fill(claim["claim"], f"{where}.holds")
    part["plain"] = [words.fill(each, f"{where}.plain") for each in part.get("plain", [])]


def _shape(data: dict, where: str, own: tuple[str, ...]) -> list[str]:
    reasons = shape_reasons(data, (*KEYS, *own), ("legend", "closing", "plain"), where)
    for index, given in enumerate(data["cards"] if not reasons else []):
        reasons += shape_reasons(given, CARD_KEYS, CARD_OPTIONS, f"cards[{index}]")
    return reasons + (
        shape_reasons(data["closing"], CLOSING_KEYS, CLOSING_OPTIONS, "closing")
        if not reasons and "closing" in data
        else []
    )


def read_story(repo: Repo, where: str, own: tuple[str, ...], read_lists: Callable[[dict], Lists]) -> Story:
    """The story of a file of data; raises Refused with every reason.

    `read_lists` is given the data, with the keys that only its view has: `own`.
    """
    data = load_json(repo, where)
    if _shape(data, where, own):
        raise Refused(_shape(data, where, own))
    lists = read_lists(data)
    reasons = _with_lists(data, lists) + _drawn_reasons(data)
    for name, part, texts in _parts(data):
        reasons += claim_reasons(repo, part["holds"], f"{name}.holds") if "holds" in part else []
        reasons += sentence_reasons(texts, part, name)
    if reasons:
        raise Refused(reasons)
    words = Words(repo, data["facts"], lists.numbers)
    parts = [(name, part) for name, part, _ in _parts(data)]
    for name, part in parts:
        _fill(part, words, name)
    data["lead"] = words.fill(data["lead"], "lead")
    if words.finish():
        raise Refused(words.finish())
    claims = [claim for _, part in parts for claim in part.get("holds", [])]
    return Story(where, data, claims, [each for _, part in parts for each in part["plain"]])


def _pieces(given: dict) -> list[Piece]:
    """What a card shows under its title: the sentences it draws and what stops it."""
    where = given["id"]
    pieces = [prose(" ".join(given["draws"]), where), space(12)]
    if "stops" in given:
        pieces += [stops(given["stops"], where), space(8)]
    return pieces[:-1]


def _card(given: dict, number: int) -> Piece:
    ink = PAPER[given["colour"]]
    return card(
        Card(
            id=f"step-{given['id']}",
            tag=given["tag"],
            title=given["title"],
            ink=ink,
            number=number,
            aside=given.get("aside", ""),
            status=given.get("status", ""),
            pieces=_pieces(given),
        )
    )


def sentence(text: str) -> str:
    """A text as a voice reads it, with a stop before what follows."""
    return text if text.endswith((".", "?", "!", ":")) else f"{text}."


def _drawn(part: dict) -> list[str]:
    """What a part of the picture shows, sentence after sentence."""
    return [*part["draws"], *([f"Stops if {part['stops']}"] if "stops" in part else [])]


def _names(foot: dict) -> list[str]:
    return [name for name, _ in foot["rows"]]


def description(story: Story) -> str:
    """The picture in words, for a reader who does not see it: every card with its status, and what closes it."""
    data = story.data
    said = [sentence(data["title"]), data["lead"]]
    for index, given in enumerate(data["cards"]):
        status = f" ({given['status']})" if "status" in given else ""
        said += [f"{index + 1}. {given['title']}{status}:", *_drawn(given)]
    if "closing" in data:
        foot = data["closing"]
        said += [sentence(foot["title"]), *foot["draws"], sentence(", ".join(_names(foot)))]
    return " ".join(said)


def _told_rows(part: dict, under: str) -> list[str]:
    """A line for each row of a part, as the document tells it."""
    rows = [*part.get("terms", []), *part["rows"]]
    return [f"{under}- {markdown_text(name)}: {markdown_text(says)}" for name, says in rows]


def told(story: Story) -> list[str]:
    """The whole story, for the document that shows the picture: every sentence and every row of each step."""
    lines: list[str] = []
    for index, given in enumerate(story.data["cards"]):
        status = f" (`{given['status']}`)" if "status" in given else ""
        stops = f" **Stops if** {markdown_text(given['stops'])}" if "stops" in given else ""
        head = f"{index + 1}. **{markdown_text(given['title'])}**{status}."
        lines += [f"{head} {markdown_text(given['says'])}{stops}", *_told_rows(given, "   ")]
    if "closing" in story.data:
        foot = story.data["closing"]
        lines += ["", f"**{markdown_text(foot['title'])}.** {markdown_text(foot['says'])}", "", *_told_rows(foot, "")]
    return lines


def render(story: Story) -> str:
    """The picture of the story."""
    data = story.data
    view = View(
        data["kicker"],
        data["title"],
        data["lead"],
        description(story),
        story.where,
        tuple(map(tuple, data.get("legend", []))),
    )
    parts = [_card(given, index + 1) for index, given in enumerate(data["cards"])]
    foot = data.get("closing")
    if foot:
        names = prose(listed(_names(foot)), "closing", FLUSH)
        parts.append(closing(foot["title"], [prose(" ".join(foot["draws"]), "closing", FLUSH), names, space(20)]))
    return picture(view, parts)


def evidence(story: Story, document: str) -> list[str]:
    """What holds each sentence of the story, as a part of the document that a reader opens."""
    return folded(
        "The code and the test behind each sentence",
        claim_table(story.claims, story.plain, document),
    )

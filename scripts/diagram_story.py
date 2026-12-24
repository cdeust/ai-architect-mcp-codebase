"""A picture told in cards, from top to bottom: what happens, one step after the other, with what holds each step.

The words are data (a file of docs/diagrams/). What the code says is not: a
number comes from a fact, a list from a reader that the view brings under a name,
and each card names in `holds` the code that does what it says and the test that
proves it. A card without them is refused, and so is a list that nobody shows.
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
    named,
    panel,
    picture,
    prose,
    space,
    stops,
    tally,
    terms,
)
from diagram_markdown import claim_table, folded
from diagram_sources import Refused, Repo, Words, claim_reasons, load_json, shape_reasons

KEYS = ("version", "about", "kicker", "title", "lead", "facts", "cards")
CARD_KEYS = ("id", "tag", "title", "says", "colour", "holds")
CARD_OPTIONS = ("aside", "rows", "terms", "tally", "shows", "stops", "status")
Rows = list[tuple[str, str]]


class Story(NamedTuple):
    """The data of a picture, with its texts filled in and its lists read. `where` is its file."""

    where: str
    data: dict
    foot: dict | None
    claims: list[dict]


class Lists(NamedTuple):
    """What a view reads in the code for its cards: rows of a name and what it means, and numbers by their name."""

    rows: dict[str, Rows]
    numbers: dict[str, str]


def _fill_rows(rows: Rows, words: Words, where: str) -> Rows:
    return [(words.fill(name, where), words.fill(says, where)) for name, says in rows]


def _fill_card(given: dict, words: Words, lists: Lists) -> list[str]:
    """Put the values in the texts of a card, and give the lists it asks for that no reader has."""
    where = given["id"]
    for key in ("tag", "title", "says", "aside", "stops"):
        if key in given:
            given[key] = words.fill(given[key], f"{where}.{key}")
    given["rows"] = [*lists.rows.get(given.get("shows"), []), *given.get("rows", [])]
    for key in ("rows", "terms"):
        given[key] = _fill_rows(given.get(key, []), words, f"{where}.{key}")
    given["tally"] = [
        (words.fill(name, f"{where}.tally"), words.fill(f"{{{count}}}", f"{where}.tally"))
        for name, count in given.get("tally", [])
    ]
    for claim in given["holds"]:
        claim["claim"] = words.fill(claim["claim"], f"{where}.holds")
    asked = given.get("shows")
    return [f"LIST_UNKNOWN {where}:{asked}"] if asked is not None and asked not in lists.rows else []


def _shape(data: dict, where: str, own: tuple[str, ...]) -> list[str]:
    reasons = shape_reasons(data, (*KEYS, *own), ("legend", "closing"), where)
    for index, given in enumerate(data["cards"] if not reasons else []):
        reasons += shape_reasons(given, CARD_KEYS, CARD_OPTIONS, f"cards[{index}]")
    return reasons


def read_story(repo: Repo, where: str, own: tuple[str, ...], read_lists: Callable[[dict], Lists]) -> Story:
    """The story of a file of data; raises Refused with every reason.

    `read_lists` is given the data, with the keys that only its view has: `own`.
    """
    data = load_json(repo, where)
    if _shape(data, where, own):
        raise Refused(_shape(data, where, own))
    lists = read_lists(data)
    reasons = [
        reason for given in data["cards"] for reason in claim_reasons(repo, given["holds"], f"{given['id']}.holds")
    ]
    if reasons:
        raise Refused(reasons)
    words = Words(repo, data["facts"], lists.numbers)
    for key in ("title", "lead"):
        data[key] = words.fill(data[key], key)
    for given in data["cards"]:
        reasons += _fill_card(given, words, lists)
    foot = data.get("closing")
    if foot:
        foot = {
            "title": words.fill(foot["title"], "closing"),
            "says": words.fill(foot["says"], "closing"),
            "rows": _fill_rows([*lists.rows.get(foot.get("shows"), []), *foot.get("rows", [])], words, "closing"),
        }
    shown = {given.get("shows") for given in data["cards"]} | {(data.get("closing") or {}).get("shows")}
    reasons += [f"LIST_NOT_SHOWN {name}" for name in lists.rows if name not in shown] + words.finish()
    if reasons:
        raise Refused(reasons)
    return Story(where, data, foot, [claim for given in data["cards"] for claim in given["holds"]])


def _pieces(given: dict, ink: str) -> list[Piece]:
    """What a card shows under its title: its sentence, then its lists, its counts and what stops it."""
    where = given["id"]
    pieces = [prose(given["says"], where), space(12)]
    if given["terms"]:
        pieces += [terms(given["terms"], where), space(12)]
    if given["rows"]:
        pieces += [panel([named(given["rows"], where)]), space(12)]
    if given["tally"]:
        pieces += [panel([tally([(name, int(count), ink) for name, count in given["tally"]], where)]), space(12)]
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
            pieces=_pieces(given, ink),
        )
    )


def sentence(title: str) -> str:
    """A title as a voice reads it, with a stop before what follows."""
    return title if title.endswith(("?", ".")) else f"{title}."


def description(story: Story) -> str:
    """The picture in words, for a reader who does not see it: every card, with its lists and what stops it."""

    def said(number: int, given: dict) -> str:
        rows = [f"{name}: {says}" for name, says in [*given["terms"], *given["rows"], *given["tally"]]]
        parts = [f"{number}. {given['title']}: {given['says']}", "; ".join(rows) + ("." if rows else "")]
        return " ".join(part for part in [*parts, f"Stops if {given['stops']}" if "stops" in given else ""] if part)

    cards = [said(index + 1, given) for index, given in enumerate(story.data["cards"])]
    return " ".join([sentence(story.data["title"]), story.data["lead"], *cards])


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
    if story.foot:
        rows = [terms(story.foot["rows"], "closing", FLUSH), space(20)] if story.foot["rows"] else [space(16)]
        parts.append(closing(story.foot["title"], [prose(story.foot["says"], "closing", FLUSH), space(10), *rows]))
    return picture(view, parts)


def evidence(story: Story, document: str) -> list[str]:
    """What holds each claim of the picture, as a part of the document that a reader opens."""
    return folded(
        "What holds this picture: the code and the test behind each step", claim_table(story.claims, document)
    )

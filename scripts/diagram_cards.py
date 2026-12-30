"""The pieces of a picture drawn for a phone: 720 units wide, an axis on the left and one card per claim at its right.

A piece is the room it takes and its marks from the top it is given. Each text is
wrapped to its room (`diagram_look.fit` refuses a word that does not fit), so a
piece knows its height before it is placed, and `diagram_figure` reads the figure
that comes out. It follows ai-architect-mcp-spec's scripts/diagrams/card-kit.mjs.
"""

from __future__ import annotations

import math
from collections.abc import Callable
from typing import NamedTuple

from diagram_look import LOOK, PAPER, badge, badge_width, document, esc, fit, measure, number, say, wrap

WIDTH = LOOK["portrait"]["width"]
LOCKUP = LOOK["portrait"]["lockup"]
LEFT = LOCKUP["left"]
ACROSS = WIDTH - 2 * LEFT

# The geometry of a card, in units of the picture. source: architect-os b39977ca, features/support/card-kit.ts (AXIS,
# CARD, CARD_W, IN, IN_W), and ai-architect-mcp-spec's card-kit.mjs for the rest, so that the pictures of the three
# repositories line up.
AXIS = 58
CARD = 122
CARD_WIDTH = 574
INSIDE = CARD + 24
INSIDE_WIDTH = CARD_WIDTH - 48
RIGHT = INSIDE + INSIDE_WIDTH
HEAD = 100
FOOT = 18
BETWEEN = 30
LINE = 27
LEAD = 28
TITLE_LINE = 36


class Room(NamedTuple):
    """Where a text goes: its left side and its width."""

    x: float
    width: float


CARD_ROOM = Room(INSIDE, INSIDE_WIDTH)
PANEL_ROOM = Room(INSIDE + 16, INSIDE_WIDTH - 32)


class Ink(NamedTuple):
    """How a text is written: its role in the type scale and its colour."""

    role: str
    colour: str


TEXT = Ink("brick-text", PAPER["text"])
WORD = Ink("legend", PAPER["title"])
NAME = Ink("brick-name", PAPER["title"])


class Piece(NamedTuple):
    height: float
    draw: Callable[[float], list[str]]
    # The colour of its number on the axis, and that number. None: the piece stands off the axis.
    numbered: bool | None = None


class Card(NamedTuple):
    """What a card says over its pieces. `number` puts it on the axis; `aside` stands at the right of its tag."""

    id: str
    tag: str
    title: str
    ink: str
    pieces: list[Piece]
    number: int | None = None
    aside: str = ""
    status: str = ""


class View(NamedTuple):
    """The words around the cards of a picture. `source` names the data it is made from."""

    kicker: str
    title: str
    lead: str
    desc: str
    source: str
    legend: tuple[tuple[str, str], ...] = ()


def _box(at: Room, y: float, height: float, paint: str) -> str:
    return f'<rect x="{number(at.x)}" y="{number(y)}" width="{number(at.width)}" height="{number(height)}" {paint}/>'


def _line(path: str, stroke: str, width: float = 3) -> str:
    ends = 'stroke-linecap="round" stroke-linejoin="round"'
    return f'<path d="{path}" fill="none" stroke="{stroke}" stroke-width="{width}" {ends}/>'


def _arrow(start: float, end: float, y: float, stroke: str) -> list[str]:
    """An arrow to the right."""
    y = number(y)
    tip, barb = number(end), number(end - 11)
    return [
        _line(f"M{number(start)} {y}H{number(end - 2)}", stroke),
        _line(f"M{barb} {number(float(y) - 9)}L{tip} {y}L{barb} {number(float(y) + 9)}", stroke),
    ]


def stack(pieces: list[Piece]) -> Piece:
    """Pieces one under the other, as one."""

    def draw(y: float) -> list[str]:
        marks: list[str] = []
        for piece in pieces:
            marks.extend(piece.draw(y))
            y += piece.height
        return marks

    return Piece(sum(piece.height for piece in pieces), draw)


def space(height: float) -> Piece:
    return Piece(height, lambda y: [])


def prose(content: str | list[str], where: str, room: Room = CARD_ROOM, ink: Ink = TEXT) -> Piece:
    """A paragraph."""
    lines = wrap(content, ink.role, room.width, where)
    return Piece(
        len(lines) * LINE,
        lambda y: [say((room.x, y + 19 + i * LINE), ink.role, each, ink.colour) for i, each in enumerate(lines)],
    )


def panel(pieces: list[Piece], fill: str = PAPER["white"]) -> Piece:
    """A sheet inside a card, for pieces laid in PANEL_ROOM."""
    inside = stack([space(11), *pieces, space(9)])
    return Piece(
        inside.height, lambda y: [_box(CARD_ROOM, y, inside.height, f'rx="10" fill="{fill}"'), *inside.draw(y)]
    )


def listed(names: list[str]) -> list[str]:
    """Names as the entries of a list: the text is cut between them alone."""
    return [f"{name}," for name in names[:-1]] + names[-1:]


def terms(rows: list[tuple[str, str | list[str]]], where: str, room: Room = CARD_ROOM, ink: Ink = WORD) -> Piece:
    """Rows of a word and what it means: the words in one column, as wide as the widest."""
    column = max(measure(word, ink.role) or 0 for word, _ in rows) + 16

    def row(word: str, says: str | list[str]) -> Piece:
        fit(word, ink.role, room.width, where)
        meaning = prose(says, where, Room(room.x + column, room.width - column))
        return Piece(meaning.height, lambda y: [say((room.x, y + 19), ink.role, word, ink.colour), *meaning.draw(y)])

    return stack([row(word, says) for word, says in rows])


DOT = 9
DOT_STEP = 26


def tally(rows: list[tuple[str, int, str]], where: str, room: Room = PANEL_ROOM) -> Piece:
    """Rows of a word, one dot for each thing it counts, and the count."""
    column = max(measure(word, "legend") or 0 for word, _, _ in rows) + 26

    def row(word: str, count: int, colour: str) -> Piece:
        after = room.x + column + count * DOT_STEP
        fit(f"{word} {count}", "legend", room.width - column - count * DOT_STEP, where)

        def draw(y: float) -> list[str]:
            dots = [
                f'<circle cx="{number(room.x + column + i * DOT_STEP)}" cy="{number(y + 12)}" r="{DOT}" '
                f'fill="{colour}"/>'
                for i in range(count)
            ]
            return [say((room.x, y + 19), "legend", word), *dots, say((after, y + 19), "legend", str(count), colour)]

        return Piece(LINE + 2, draw)

    return stack([row(*each) for each in rows])


def stops(what: str, where: str) -> Piece:
    """The strip at the foot of a card: what stops it."""
    x = INSIDE + 56 + measure("Stops if", "legend")
    says = prose(what, where, Room(x, RIGHT - 14 - x))
    height = says.height + 18

    def draw(y: float) -> list[str]:
        cx, cy = INSIDE + 24, y + 22
        n = number
        sign = (
            f"M{n(cx - 5)} {n(cy - 12)}H{n(cx + 5)}L{n(cx + 12)} {n(cy - 5)}V{n(cy + 5)}"
            f"L{n(cx + 5)} {n(cy + 12)}H{n(cx - 5)}L{n(cx - 12)} {n(cy + 5)}V{n(cy - 5)}Z"
        )
        return [
            _box(CARD_ROOM, y, height, f'rx="10" fill="{PAPER["gapWash"]}"'),
            f'<path d="{sign}" fill="{PAPER["gap"]}"/>',
            _line(f"M{n(cx - 5)} {n(cy)}H{n(cx + 5)}", PAPER["white"]),
            say((INSIDE + 48, y + 29), "legend", "Stops if", PAPER["gap"]),
            *says.draw(y + 10),
        ]

    return Piece(height, draw)


def _sheet(y: float, height: float) -> list[str]:
    """The sheet of paper of a card, over its shadow."""
    edge = f'stroke="{PAPER["hair"]}" stroke-width="1.5"'
    return [
        _box(Room(CARD + 3, CARD_WIDTH), y + 7, height, f'rx="22" fill="{PAPER["shadow"]}"'),
        _box(Room(CARD, CARD_WIDTH), y, height, f'rx="22" fill="{PAPER["sheet"]}" {edge}'),
    ]


def _numbered(value: int, y: float, ink: str) -> list[str]:
    """A number on the axis, centred on `y`, and its arrow to the card."""
    return [
        f'<circle cx="{AXIS}" cy="{number(y)}" r="25" fill="{PAPER["sheet"]}" stroke="{ink}" stroke-width="3.5"/>',
        say((AXIS, y + 8, "middle"), "brick-name", str(value), ink),
        *_arrow(AXIS + 30, CARD - 5, y, ink),
    ]


def _head(card: Card, titles: list[str], y: float) -> list[str]:
    """The tag of a card, what stands beside it, and its title; its number and its arrow when it has them."""
    ink = card.ink
    mark = [] if card.number is None else _numbered(card.number, y + 44, ink)
    tag = badge(card.status, INSIDE + 2, y + 42) if card.status else say((INSIDE + 2, y + 42), "badge", card.tag, ink)
    aside = [say((RIGHT, y + 42, "end"), "label", card.aside, PAPER["quiet"])] if card.aside else []
    return [
        *mark,
        tag,
        *aside,
        *(say((INSIDE + 2, y + 82 + i * TITLE_LINE), "section-title", each) for i, each in enumerate(titles)),
    ]


def card(given: Card) -> Piece:
    """A card of the picture, read out as one group: its tag and its title."""
    fit(given.tag, "badge", INSIDE_WIDTH, given.id)
    titles = wrap(given.title, "section-title", INSIDE_WIDTH, given.id)
    inside = stack(given.pieces)
    top = HEAD + TITLE_LINE * (len(titles) - 1)
    height = top + inside.height + FOOT
    label = esc(f"{given.tag}: {given.title}")
    status = f' data-status="{given.status}"' if given.status else ""

    def draw(y: float) -> list[str]:
        return [
            f'<g id="{esc(given.id)}"{status} role="group" aria-label="{label}">',
            f"<title>{label}</title>",
            *_sheet(y, height),
            *_head(given, titles, y),
            *inside.draw(y + top),
            "</g>",
        ]

    return Piece(height, draw, given.number is not None)


# From the top of a step to what stands under its title.
STEP_HEAD = 58


def step(number_: int, title: str, ink: str, pieces: list[Piece]) -> Piece:
    """A card without a tag, for a picture that a page opens with: its number, its title and its pieces."""
    fit(title, "section-title", INSIDE_WIDTH, title)
    inside = stack(pieces)
    height = STEP_HEAD + inside.height + FOOT
    label = esc(title)

    def draw(y: float) -> list[str]:
        middle = y + 36
        return [
            f'<g id="step-{number_}" role="group" aria-label="{label}">',
            f"<title>{label}</title>",
            *_sheet(y, height),
            *_numbered(number_, middle, ink),
            say((INSIDE + 2, y + 46), "section-title", title),
            *inside.draw(y + STEP_HEAD),
            "</g>",
        ]

    return Piece(height, draw)


def closing(title: str, pieces: list[Piece]) -> Piece:
    """Text laid across the foot of the picture, under a title of its own."""
    head = Piece(50, lambda y: [say((LEFT, y + 30), "brick-name", fit(title, "brick-name", ACROSS, "closing"))])
    return stack([head, *pieces])


FLUSH = Room(LEFT, ACROSS)


def _legend(rows: tuple[tuple[str, str], ...], y: float) -> list[str]:
    column = LEFT + 1 + max((badge_width(status) for status, _ in rows), default=0) + 14
    marks: list[str] = []
    for index, (status, means) in enumerate(rows):
        base = y + 12 + index * 32
        fit(means, "brick-text", WIDTH - LEFT - column, "legend")
        marks += [badge(status, LEFT + 1, base), say((column, base), "brick-text", means, PAPER["text"])]
    return marks


def _opening(view: View) -> Piece:
    """The top of the picture: the kicker, the question it answers, the accent rule, what it says, and its legend."""
    titles = wrap(view.title, "diagram-title", ACROSS, "title")
    rule = LOCKUP["title_y"] + LOCKUP["title_line"] * (len(titles) - 1) + LOCKUP["rule_gap"]
    lines = wrap(view.lead, "brick-text", ACROSS, "lead")
    under = rule + 42 + LEAD * len(lines)
    accent = PAPER["accent"]

    def draw(_: float) -> list[str]:
        return [
            say((LEFT, LOCKUP["kicker_y"]), "label", fit(view.kicker, "label", ACROSS, "kicker"), PAPER["quiet"]),
            *(
                say((LEFT, LOCKUP["title_y"] + i * LOCKUP["title_line"]), "diagram-title", each)
                for i, each in enumerate(titles)
            ),
            f'<path d="M{LEFT} {rule}H{LOCKUP["rule_end"]}" fill="none" '
            f'stroke="{accent}" stroke-width="{LOCKUP["rule_width"]}"/>',
            f'<circle cx="{LOCKUP["dot_x"]}" cy="{rule}" r="{LOCKUP["dot_r"]}" fill="{accent}"/>',
            *(say((LEFT, rule + 42 + i * LEAD), "brick-text", each, PAPER["text"]) for i, each in enumerate(lines)),
            *_legend(view.legend, under),
        ]

    return Piece(under + len(view.legend) * 32 + 14, draw)


def picture(view: View, parts: list[Piece]) -> str:
    """The whole picture: its opening, then its parts from top to bottom over the axis that joins the numbered cards."""
    head = _opening(view)
    marks: list[str] = []
    numbered: list[float] = []
    y = head.height
    for part in parts:
        numbered += [y + 44] if part.numbered else []
        marks += part.draw(y)
        y += part.height + (0 if part.numbered is None else BETWEEN)
    axis = []
    if numbered:
        first, last = numbered[0] - 38, numbered[-1] + 38
        axis = [_box(Room(AXIS - 19, 38), first, last - first, f'rx="19" fill="{PAPER["groundDeep"]}"')]
    words = {"title": view.title, "desc": view.desc, "from": view.source}
    return document((WIDTH, math.ceil(y + 12)), words, [*head.draw(0), *axis, *marks])

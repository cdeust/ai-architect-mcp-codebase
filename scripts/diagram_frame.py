"""The frame of the banner of README.md, the one picture read on a computer: a claim, then its steps from left to right.

Why these numbers, measured in Chrome on the page of GitHub on 30 December 2026:

- 838 wide: the column of a README in windows of 1440 and 1920 px, and of 1280 px when no scroll bar shows, so one
  unit is one pixel. With its bar of 15 px, a window of 1280 px leaves 823: the banner is 823 by 334 there, and its
  smallest text 15.7 px. GitHub shrinks a wider picture and never enlarges a narrower one.
- 340 high: in a window of 720 px, a reader who has scrolled to the title still has it, the banner, and the title of
  the next section with two lines of text. The bar of the README takes 49 px, an estimate, so 671 px are left under the
  top of the title. The banner starts at 195 px, that section at 565, and its second line of text ends at 671.
- 16 for the smallest text: the size of the text of the README around it.

scripts/tests/test_diagram_banner.py holds the numbers a second time.
"""

from __future__ import annotations

from typing import NamedTuple

from diagram_figure import Reading
from diagram_look import PAPER, Overflow, document, esc, fit, number, say, wrap

WIDTH, HEIGHT = 838, 340
SCALE = {
    "diagram-title": {"family": "serif", "size": 38, "bold": True},
    "section-title": {"family": "serif", "size": 20, "bold": True},
    "brick-name": {"family": "serif", "size": 16, "bold": True},
    "brick-text": {"family": "sans", "size": 16, "bold": False},
    "badge": {"family": "mono", "size": 16, "bold": True},
    "legend": {"family": "sans", "size": 16, "bold": True},
    "label": {"family": "mono", "size": 16, "bold": False},
}
# How the banner is read back: the pixels it is shown on, and the smallest text it may hold there.
READING = Reading(SCALE, 838, 16, "in the column of a README")
LEFT = 21
ACROSS = WIDTH - 2 * LEFT
RULE = 94
# The cards: where they start, their height, what stands between two of them, and the room around what they hold.
TOP = 112
CARD = 206
BETWEEN = 20
PAD = 14
# From one line to the next, and what is left under a title or a paragraph.
TITLE_LINE = 24
LINE = 22
AFTER = 4


class Step(NamedTuple):
    """A card: who acts, in its ink and on its sheet, what happens, and what it says, by role. A list keeps its entries."""

    tag: str
    title: str
    ink: str
    sheet: str
    says: list[tuple[str, str | list[str]]]


class Banner(NamedTuple):
    """The words of the banner. `source` names the data it is made from."""

    kicker: str
    title: str
    desc: str
    source: str
    steps: list[Step]


def _write(at: tuple, role: str, content: str, fill: str) -> str:
    return say(at, role, content, fill, SCALE)


def _box(x: float, y: float, width: float, paint: str) -> str:
    return f'<rect x="{number(x)}" y="{y}" width="{number(width)}" height="{CARD}" rx="14" {paint}/>'


def _inside(step: Step, x: float, room: float) -> list[str]:
    """What a card says from its title to its last line; refused, by its title, when it runs past the card."""
    marks: list[str] = []
    y = TOP + 70
    for role, words in [("section-title", step.title), *step.says]:
        fill = PAPER["text"] if role == "brick-text" else PAPER["title"]
        for line in wrap(words, role, room, step.title, SCALE):
            marks.append(_write((x, y), role, line, fill))
            y += TITLE_LINE if role == "section-title" else LINE
        y += AFTER
    end, foot = y - AFTER - LINE, TOP + CARD - PAD
    if end > foot:
        raise Overflow(f"LAYOUT_CARD_OVERFLOW {step.title}: its last line stands at {end}, {foot} at most")
    return marks


def _arrow(x: float) -> str:
    """The arrow from the card on the left of `x` to the one that starts there."""
    tail, tip, middle = number(x - 13), number(x - 6), TOP + CARD // 2
    path = f"M{tail} {middle - 7}L{tip} {middle}L{tail} {middle + 7}"
    ends = 'stroke-linecap="round" stroke-linejoin="round"'
    return f'<path d="{path}" fill="none" stroke="{PAPER["quiet"]}" stroke-width="3" {ends}/>'


def _card(step: Step, index: int, width: float) -> list[str]:
    x, label = LEFT + index * (width + BETWEEN), esc(f"{step.tag}: {step.title}")
    ring, beside, ink = x + PAD + 17, width - 2 * PAD - 44, step.ink
    return [
        *([_arrow(x)] if index else []),
        f'<g id="step-{index + 1}" role="group" aria-label="{label}">',
        f"<title>{label}</title>",
        _box(x + 2, TOP + 5, width, f'fill="{PAPER["shadow"]}"'),
        _box(x, TOP, width, f'fill="{step.sheet}" stroke="{PAPER["hair"]}" stroke-width="1.5"'),
        f'<circle cx="{number(ring)}" cy="{TOP + 28}" r="17" fill="{PAPER["sheet"]}" stroke="{ink}" stroke-width="2.5"/>',
        _write((ring, TOP + 33, "middle"), "brick-name", str(index + 1), ink),
        _write((x + PAD + 44, TOP + 34), "badge", fit(step.tag, "badge", beside, step.title, SCALE), ink),
        *_inside(step, x + PAD, width - 2 * PAD),
        "</g>",
    ]


def banner(given: Banner) -> str:
    """The banner: its claim on one line, then its cards side by side, all as wide."""
    steps, accent = given.steps, PAPER["accent"]
    width = (ACROSS - BETWEEN * (len(steps) - 1)) / len(steps)
    kicker = fit(given.kicker, "label", ACROSS, "kicker", SCALE)
    title = fit(given.title, "diagram-title", ACROSS, "title", SCALE)
    body = [
        _write((LEFT, 34), "label", kicker, PAPER["quiet"]),
        _write((LEFT, 76), "diagram-title", title, PAPER["title"]),
        f'<path d="M{LEFT} {RULE}H139" fill="none" stroke="{accent}" stroke-width="3"/>',
        f'<circle cx="146" cy="{RULE}" r="4" fill="{accent}"/>',
        *(mark for index, step in enumerate(steps) for mark in _card(step, index, width)),
    ]
    return document((WIDTH, HEIGHT), {"title": given.title, "desc": given.desc, "from": given.source}, body, SCALE)

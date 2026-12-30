"""The marks of the pictures of this repository, in the paper look that its three sister repositories share.

architect-os, ai-architect-mcp-spec and this repository draw alike: a cream desk,
sheets of paper, a terracotta accent, serif titles, sans text, monospace labels.
The look is data, not code: docs/diagrams/paper-look.json holds the colours, the
type scale, the advance of each character in each family and the opening of a
view, and docs/diagrams/shared-data.sha256 records its digest. This file follows
ai-architect-mcp-spec's scripts/diagrams/svg-kit.mjs, mark for mark; no
repository imports the code of another.

No font is fetched: each family is a stack that a reader's system holds, and each
text is measured at the widest advance of the fonts of its stack.
"""

from __future__ import annotations

import json
import math
from html import escape
from pathlib import Path

LOOK_PATH = "docs/diagrams/paper-look.json"
LOOK = json.loads((Path(__file__).resolve().parent.parent / LOOK_PATH).read_text(encoding="utf-8"))
PAPER = LOOK["colours"]
# The scale of a view that is read on a phone: every one but the banner of the README, which has its own (diagram_frame).
TYPE = LOOK["portrait"]["type"]
FAMILY = LOOK["families"]
SQUARE = LOOK["portrait"]["square"]
STATUSES = ("ready", "next", "gap")
# From the square of a status to its word. source: ai-architect-mcp-spec scripts/diagrams/svg-kit.mjs, BADGE_GAP.
BADGE_GAP = 10


class Overflow(ValueError):
    """A text that its room cannot hold, or that holds a character no font of its stack is measured for."""


def esc(text: str) -> str:
    """A value as character data or as an attribute value, never as markup."""
    return escape(str(text), quote=True).replace("&#x27;", "&#39;")


def number(value: float) -> str:
    """A number as the picture writes it: one decimal at most, and no zero after it."""
    rounded = math.floor(value * 10 + 0.5) / 10
    return str(int(rounded)) if rounded == int(rounded) else str(rounded)


def _advance(character: str, family: str, bold: bool) -> float | None:
    advances = LOOK["advances"]
    plain, extra = 32 <= ord(character) <= 126, advances["extra"]
    if family == "mono":
        return advances["mono"] if plain or character in extra or character in advances["mono_only"] else None
    if plain:
        return advances[family][bold][ord(character) - 32]
    return extra[character][family][bold] if character in extra else None


def measure(content: str, role: str, scale: dict = TYPE) -> float | None:
    """The width of the text in its role, or None when a character of it has no measure."""
    font = scale[role]
    widths = [_advance(character, font["family"], font["bold"]) for character in content]
    return None if None in widths else sum(widths) * font["size"] / 1000


def fit(content: str, role: str, room: float, where: str, scale: dict = TYPE) -> str:
    """The text itself, when its room holds it."""
    width = measure(content, role, scale)
    if width is None:
        raise Overflow(
            f'LAYOUT_TEXT_UNMEASURED {where}: "{content}" holds a character that the {role} font has no advance for'
        )
    if width > room:
        raise Overflow(f'LAYOUT_TEXT_OVERFLOW {where}: "{content}" needs {width:.1f} of {room:.1f}')
    return content


def wrap(content: str | list[str], role: str, room: float, where: str, scale: dict = TYPE) -> list[str]:
    """The text in lines that its room holds. A list is cut between its entries alone, so a name keeps its number."""
    lines: list[str] = []
    line = ""
    for word in content if isinstance(content, list) else content.split():
        fit(word, role, room, where, scale)
        candidate = f"{line} {word}" if line else word
        if measure(candidate, role, scale) <= room:
            line = candidate
        else:
            lines.append(line)
            line = word
    return [*lines, line] if line else lines


def say(at: tuple, role: str, content: str, fill: str = PAPER["title"], scale: dict = TYPE) -> str:
    """A text in its role, at `(x, y)`, or at `(x, y, anchor)` when it does not start there.

    Its family is written where it is not that of the root (sans).
    """
    x, y, *anchor = at
    font = scale[role]
    attributes = [
        f'x="{number(x)}"',
        f'y="{number(y)}"',
        f'data-type-role="{role}"',
        *([] if font["family"] == "sans" else [f'font-family="{FAMILY[font["family"]]}"']),
        f'font-size="{font["size"]}"',
        *(['font-weight="600"'] if font["bold"] else []),
        *(f'text-anchor="{each}"' for each in anchor),
        f'fill="{fill}"',
    ]
    return f"<text {' '.join(attributes)}>{esc(content)}</text>"


def _square(x: float, y: float, status: str) -> str:
    """The square of a status: filled, or a dashed outline for what comes next."""
    look = LOOK["status"][status]
    fill = PAPER["white"] if status == "next" else look["stroke"]
    dash = f' stroke-dasharray="{look["dash"]}"' if look["dash"] else ""
    size = f'width="{SQUARE["width"]}" height="{SQUARE["height"]}" rx="{SQUARE["rx"]}"'
    paint = f'fill="{fill}" stroke="{look["stroke"]}" stroke-width="{SQUARE["outline"]}"{dash}'
    return f'<rect x="{number(x)}" y="{number(y)}" {size} {paint}/>'


def badge_width(status: str) -> float:
    return SQUARE["width"] + BADGE_GAP + measure(status, "badge")


def badge(status: str, x: float, y: float) -> str:
    """The one mark that carries a status word: its square, then the word in its colour. `y` is the baseline."""
    word = say((x + SQUARE["width"] + BADGE_GAP, y), "badge", status, LOOK["status"][status]["word"])
    return f'<g class="badge" data-status="{status}">{_square(x, y - 17, status)}{word}</g>'


def _typography(scale: dict) -> str:
    families = [f"family {family} = {FAMILY[family]}" for family in ("serif", "mono")]
    roles = [
        f"{role} = {font['size']}{'' if font['family'] == 'sans' else ' ' + font['family']}"
        for role, font in scale.items()
    ]
    return "\n".join(["<!--", "Typography (SVG units)", f"family = {FAMILY['sans']}", *families, *roles, "-->"])


def document(size: tuple[int, int], words: dict[str, str], body: list[str], scale: dict = TYPE) -> str:
    """The picture: its size, its `title`, its `desc` and what it is made `from`, then its marks."""
    width, height = size
    return "\n".join(
        [
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" '
            f'width="{width}" height="{height}" role="img" '
            f'aria-labelledby="t d" font-family="{FAMILY["sans"]}">',
            _typography(scale),
            f"<!-- Generated by scripts/codebase_diagrams.py from {words['from']}, in the look of {LOOK_PATH}. "
            "Do not edit: that program writes it. -->",
            f'<title id="t">{esc(words["title"])}</title>',
            f'<desc id="d">{esc(words["desc"])}</desc>',
            f'<rect x="0" y="0" width="{width}" height="{height}" fill="{PAPER["desk"]}"/>',
            *body,
            "</svg>",
            "",
        ]
    )

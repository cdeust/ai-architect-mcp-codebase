"""What a reader sees go wrong in a picture, read from its marks and the measure of its fonts, with no browser.

Two texts that touch, an edge that runs on a text, a shape drawn over a text, a
text that leaves the picture, and a text too small where it is read. It reads the
elements and attributes that READ names, their numbers written plainly, and paths
in absolute M, L, H, V and Z: what `diagram_cards` draws. Anything else is refused
by name, never skipped. It follows ai-architect-mcp-spec's
scripts/diagrams/figure-check.mjs, which follows architect-os's figure-check.ts.
"""

from __future__ import annotations

import math
import re
from html import unescape
from typing import NamedTuple

from diagram_look import LOOK, TYPE, measure

# The capital and the descender of the fonts of the three stacks, and the least distance between two marks a reader
# tells apart. source: architect-os features/support/figure-check.ts.
ASCENT = 0.74
DESCENT = 0.22
GAP = 3

PAINT = ("fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-dasharray")
READ = {
    "svg": ("xmlns", "viewBox", "width", "height", "role", "aria-labelledby", "font-family"),
    "title": ("id",),
    "desc": ("id",),
    "g": ("id", "class", "role", "aria-label", "data-status"),
    "text": ("x", "y", "fill", "text-anchor", "data-type-role", "font-family", "font-size", "font-weight"),
    "rect": ("x", "y", "width", "height", "rx", *PAINT),
    "circle": ("cx", "cy", "r", *PAINT),
    "path": ("d", *PAINT),
}
PLACE = {"rect": ("x", "y", "width", "height"), "circle": ("cx", "cy", "r"), "path": ()}
# A comment, or a tag and the text after it, each read where the one before it ends.
TOKEN = re.compile(r'<!--.*?-->\s*|<(/?)([\w:-]+)((?:\s+[\w:-]+="[^"]*")*)\s*/?>([^<]*)', re.S)
ATTRIBUTE = re.compile(r'([\w:-]+)="([^"]*)"')
NUMBER = re.compile(r"-?\d+(\.\d+)?")
PLAIN_PATH = re.compile(r"M[-\d.]+ [-\d.]+(L[-\d.]+ [-\d.]+|[HV][-\d.]+)*Z?")
SHARE = {"start": 0, "middle": 0.5, "end": 1}


class Box(NamedTuple):
    x1: float
    y1: float
    x2: float
    y2: float

    def grown(self, by: float) -> "Box":
        return Box(self.x1 - by, self.y1 - by, self.x2 + by, self.y2 + by)

    def touches(self, other: "Box", gap: float) -> bool:
        across = self.x1 < other.x2 + gap and other.x1 < self.x2 + gap
        return across and self.y1 < other.y2 + gap and other.y1 < self.y2 + gap


class Reading(NamedTuple):
    """Where a picture is read: its type scale, how many pixels show it, and the smallest text it may hold there."""

    type: dict
    screen: int
    floor: int
    on: str


ON_A_PHONE = Reading(TYPE, LOOK["portrait"]["phone"], LOOK["portrait"]["floor"], "on a phone")


class Text(NamedTuple):
    said: str
    at: int
    size: float
    box: Box


class Shape(NamedTuple):
    name: str
    at: int
    points: list[tuple[float, float]]
    box: Box
    filled: bool
    half: float


class Unreadable(Exception):
    """A mark this check does not read, in the words of its defect."""


def _enters(a: tuple[float, float], b: tuple[float, float], box: Box) -> bool:
    """Whether the segment from `a` to `b` enters the box (Liang and Barsky)."""
    start, end = 0.0, 1.0
    sides = [
        (a[0] - b[0], a[0] - box.x1),
        (b[0] - a[0], box.x2 - a[0]),
        (a[1] - b[1], a[1] - box.y1),
        (b[1] - a[1], box.y2 - a[1]),
    ]
    for step, room in sides:
        if step == 0 and room < 0:
            return False
        if step < 0:
            start = max(start, room / step)
        if step > 0:
            end = min(end, room / step)
    return start <= end


def _path_points(d: str) -> list[tuple[float, float]]:
    if not PLAIN_PATH.fullmatch(d):
        raise Unreadable("a path is drawn in a way this check does not read")
    points: list[tuple[float, float]] = []
    for command, written in re.findall(r"([MLHV])([^MLHVZ]*)", d):
        values = [float(each) for each in written.split()]
        if command == "H":
            points.append((values[0], points[-1][1]))
        elif command == "V":
            points.append((points[-1][0], values[0]))
        else:
            points.append((values[0], values[1]))
    return [*points, points[0]] if d.endswith("Z") else points


def _numbers(tag: str, read: dict[str, str], keys: tuple[str, ...]) -> list[float]:
    for key in keys:
        if not NUMBER.fullmatch(read.get(key, "")):
            raise Unreadable(f'a {tag} has no plain number for "{key}"')
    return [float(read[key]) for key in keys]


def _outline(tag: str, read: dict[str, str]) -> list[tuple[float, float]]:
    if tag == "path":
        return _path_points(read.get("d", ""))
    place = _numbers(tag, read, PLACE[tag])
    if tag == "circle":
        cx, cy, r = place
        turns = [i * math.pi / 16 for i in range(33)]
        return [(cx + r * math.cos(t), cy + r * math.sin(t)) for t in turns]
    x, y, width, height = place
    return [(x, y), (x + width, y), (x + width, y + height), (x, y + height), (x, y)]


def _read_text(read: dict[str, str], said: str, at: int, scale: dict) -> Text:
    """A text as the box it fills: as wide as the widest font of its stack, as tall as its capital and its descender."""
    role = read.get("data-type-role", "")
    width = measure(said, role, scale) if role in scale else None
    if width is None:
        raise Unreadable(f'"{said}" cannot be measured')
    x, y = _numbers("text", read, ("x", "y"))
    size = scale[role]["size"]
    if read.get("font-size") != str(size):
        raise Unreadable(f'"{said}" is not in the size of its role')
    share = SHARE.get(read.get("text-anchor", "start"))
    if share is None:
        raise Unreadable(f'"{said}" is anchored in a way this check does not read')
    left = x - share * width
    return Text(said, at, size, Box(left, y - ASCENT * size, left + width, y + DESCENT * size))


def _read_shape(tag: str, read: dict[str, str], at: int) -> Shape:
    drawn = read.get("stroke", "none") != "none"
    half = _numbers(tag, read, ("stroke-width",))[0] / 2 if drawn else 0
    points = _outline(tag, read)
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    return Shape(tag, at, points, Box(min(xs), min(ys), max(xs), max(ys)), read.get("fill") != "none", half)


def _read_figure(svg: str, scale: dict) -> tuple[list[Text], list[Shape], list[str]]:
    """The texts and the shapes in the order they are drawn, and what could not be read."""
    texts: list[Text] = []
    shapes: list[Shape] = []
    defects: list[str] = []
    end = 0
    while match := TOKEN.match(svg, end):
        closes, tag, written, content = match.groups()
        read = dict(ATTRIBUTE.findall(written or ""))
        at, end = match.start(), match.end()
        if tag is None or closes:
            continue
        unread = next((key for key in read if key not in READ.get(tag, ())), None)
        try:
            if tag not in READ:
                raise Unreadable(f'the figure holds "{tag}", which this check does not read')
            if unread:
                raise Unreadable(f'a {tag} holds "{unread}", which this check does not read')
            if tag == "text":
                texts.append(_read_text(read, unescape(content), at, scale))
            elif tag in PLACE:
                shapes.append(_read_shape(tag, read, at))
        except Unreadable as unreadable:
            defects.append(str(unreadable))
    return (
        texts,
        shapes,
        defects if end == len(svg) else [*defects, f'this check does not read "{svg[end : end + 40]}"'],
    )


def _shape_defects(text: Text, shapes: list[Shape]) -> list[str]:
    out = []
    for shape in shapes:
        near = text.box.grown(shape.half + GAP)
        if any(_enters(a, b, near) for a, b in zip(shape.points, shape.points[1:])):
            out.append(f'an edge of a {shape.name} runs on "{text.said}"')
        elif shape.filled and shape.at > text.at and text.box.touches(shape.box, 0):
            out.append(f'a {shape.name} is drawn over "{text.said}"')
    return out


def _text_defects(text: Text, others: list[Text], image: tuple[int, int], reading: Reading) -> list[str]:
    out = [f'"{text.said}" touches "{other.said}"' for other in others if text.box.touches(other.box, GAP)]
    box, (width, height) = text.box, image
    if box.x1 < GAP or box.y1 < GAP or box.x2 > width - GAP or box.y2 > height - GAP:
        out.append(f'"{text.said}" leaves the picture')
    seen = text.size * reading.screen / width
    if seen < reading.floor:
        out.append(f'"{text.said}" is {seen:.1f} px tall {reading.on}, {reading.floor} px at least')
    return out


def figure_defects(svg: str, reading: Reading = ON_A_PHONE) -> list[str]:
    """Every defect of the picture where it is read; an empty list when a reader sees none of them."""
    view = re.match(r'<svg [^>]*viewBox="0 0 (\d+) (\d+)"', svg)
    if view is None:
        return ["the figure has no viewBox from 0 0"]
    image = (int(view[1]), int(view[2]))
    texts, shapes, defects = _read_figure(svg, reading.type)
    for index, text in enumerate(texts):
        defects += _text_defects(text, texts[index + 1 :], image, reading) + _shape_defects(text, shapes)
    return defects

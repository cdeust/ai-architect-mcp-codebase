"""Tests for the kit that draws the pictures and for the check that reads them back as a phone shows them.

Each defect that scripts/diagram_figure.py names is made in a small picture and
seen refused: a check that never refused one would prove nothing.
"""

from __future__ import annotations

import re
import sys
import unittest
import xml.etree.ElementTree as ElementTree
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import codebase_diagrams as cd  # noqa: E402  (imports follow the path fix)
from diagram_cards import Card, View, card, picture, prose  # noqa: E402
from diagram_figure import figure_defects  # noqa: E402
from diagram_look import LOOK, PAPER, Overflow, fit, measure, say, wrap  # noqa: E402

REPO = cd.Repo(cd.ROOT)
PICTURES = {path: svg for view in cd.VIEWS for path, svg in view.draw(REPO)[0].items()}


def image(*marks: str, width: int = 720) -> str:
    opening = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} 400" width="{width}" height="400">'
    return f"{opening}{''.join(marks)}</svg>"


def small(title: str = "A title", says: str = "What it does.") -> str:
    given = Card(id="one", tag="Tag", title=title, ink=PAPER["accentInk"], number=1, pieces=[prose(says, "one")])
    return picture(View("KICKER", "The picture", "What it shows.", "In words.", "a source"), [card(given)])


class ADefectIsNamed(unittest.TestCase):
    HERE = say((100, 100), "brick-text", "Here")

    def test_a_picture_without_a_defect_has_none(self) -> None:
        self.assertEqual(figure_defects(small()), [])
        self.assertEqual(figure_defects(image(self.HERE)), [])

    def test_each_way_a_text_is_lost(self) -> None:
        cases = {
            "two texts that touch": (
                image(self.HERE, say((110, 104), "brick-text", "There")),
                '"Here" touches "There"',
            ),
            "a text out of the picture": (
                image(say((700, 100), "brick-text", "Far away")),
                '"Far away" leaves the picture',
            ),
            "a line on a text": (
                image(self.HERE, '<path d="M90 96L200 96" fill="none" stroke="#000000" stroke-width="2"/>'),
                'an edge of a path runs on "Here"',
            ),
            "a box over a text": (
                image(self.HERE, '<rect x="60" y="60" width="200" height="90" fill="#ffffff"/>'),
                'a rect is drawn over "Here"',
            ),
            "a text too small on a phone": (image(self.HERE, width=2400), "px tall on a phone"),
            "a mark that is not read": (image('<image href="x"/>'), 'the figure holds "image"'),
            "an attribute that is not read": (
                image(self.HERE.replace("<text ", '<text transform="scale(2)" ')),
                'a text holds "transform"',
            ),
            "a curve": (
                image('<path d="M0 0Q1 1 2 2" fill="none"/>'),
                "a path is drawn in a way this check does not read",
            ),
            "a character without a measure": (image(self.HERE.replace("Here", "\u4e16")), "cannot be measured"),
            "a text in another size": (
                image(self.HERE.replace('font-size="', 'font-size="1')),
                "is not in the size of its role",
            ),
            "no view box": ("<svg></svg>", "the figure has no viewBox from 0 0"),
        }
        for name, (svg, defect) in cases.items():
            with self.subTest(name):
                self.assertTrue(any(defect in found for found in figure_defects(svg)), figure_defects(svg))

    def test_the_command_refuses_a_picture_with_a_defect(self) -> None:
        path = "docs/diagrams/codebase-inside.svg"
        self.assertEqual(cd._defects(path, PICTURES[path]), [])
        first = PICTURES[path].index("<text")
        moved = PICTURES[path][:first] + PICTURES[path][first:].replace(' x="', ' x="90', 1)
        self.assertRegex(cd._defects(path, moved)[0], rf"^PICTURE_DEFECT {path}: .* leaves the picture$")


class ATextStaysInItsRoom(unittest.TestCase):
    def test_a_word_wider_than_its_room_and_a_character_without_a_measure_are_refused(self) -> None:
        with self.assertRaisesRegex(Overflow, "^LAYOUT_TEXT_OVERFLOW here: "):
            fit("a" * 200, "brick-text", 100, "here")
        with self.assertRaisesRegex(Overflow, "^LAYOUT_TEXT_UNMEASURED here: "):
            fit("\u4e16", "brick-text", 100, "here")
        with self.assertRaises(Overflow):
            small(says="w" * 200)

    def test_lines_hold_every_word_and_none_is_wider_than_its_room(self) -> None:
        text = "The server walks the folders of your repository and says what it passes over. " * 4
        lines = wrap(text, "brick-text", 300, "here")
        self.assertEqual(" ".join(lines).split(), text.split())
        self.assertLessEqual(max(measure(line, "brick-text") for line in lines), 300)

    def test_a_list_is_cut_between_its_entries_alone(self) -> None:
        lines = wrap(
            ["1 The door,", "2 The tools,", "3 The rules"], "brick-text", measure("1 The door, 2", "brick-text"), "here"
        )
        self.assertEqual(lines, ["1 The door,", "2 The tools,", "3 The rules"])

    def test_a_value_is_a_text_and_never_a_mark(self) -> None:
        svg = small(says='a <script> & "quotes"')
        self.assertEqual(figure_defects(svg), [])
        self.assertNotIn("<script", svg)


MIT_BADGE = "https://img.shields.io/badge/License-MIT-blue.svg"


class EveryPictureOfThisRepository(unittest.TestCase):
    # What a page has of the screen of an iPhone 14, under the bars of its browser.
    # source: Playwright, packages/playwright-core/src/server/deviceDescriptorsSource.json, "iPhone 14".
    SCREEN = (390, 664)

    def test_it_is_a_passive_portrait_svg_with_a_title_and_a_description(self) -> None:
        self.assertEqual(len(PICTURES), 5)
        for path, svg in PICTURES.items():
            with self.subTest(path):
                root = ElementTree.fromstring(svg)
                space = "{http://www.w3.org/2000/svg}"
                opens = path == "assets/banner.svg"
                width, height = int(root.get("width")), int(root.get("height"))
                self.assertEqual((root.tag, root.get("aria-labelledby")), (f"{space}svg", "t d"))
                # The banner opens the page: its text is larger, and one screen of a phone shows the whole of it.
                self.assertEqual(width, 540 if opens else 720)
                self.assertEqual(height * self.SCREEN[0] / width <= self.SCREEN[1], opens)
                self.assertTrue(root.findtext(f"{space}title"))
                self.assertGreater(len(root.findtext(f"{space}desc")), 200)
                self.assertNotRegex(svg, r"href|url\(|@import|<script|<foreignObject|<image| on[a-z]+=")

    def test_it_is_drawn_in_the_colours_of_the_shared_look(self) -> None:
        look = REPO.read("docs/diagrams/paper-look.json")
        for path, svg in PICTURES.items():
            for colour in {word.strip('"') for word in re.findall(r'"#[0-9A-Fa-f]{6}"', svg)}:
                self.assertIn(colour, look, path)
        self.assertEqual(LOOK["portrait"]["type"]["brick-text"]["family"], "sans")

    def test_a_document_shows_it_under_its_description(self) -> None:
        documents = {block.document for view in cd.VIEWS for block in view.draw(REPO)[1]}
        banner, *cards = PICTURES
        readme = REPO.read("README.md")
        self.assertEqual(readme.count(f'<img src="{banner}" alt="Who uses this function? '), 1)
        # One picture on the page that a stranger opens: the others are in the pages of docs/.
        self.assertEqual(re.findall(r"[\w/.-]+\.svg(?=[\")])", readme.replace(MIT_BADGE, "")), [banner])
        for path in cards:
            shown = [
                REPO.read(document).count(f"{'../' * document.count('/')}{path})") for document in sorted(documents)
            ]
            self.assertEqual(sum(shown), 1, path)


if __name__ == "__main__":
    unittest.main()

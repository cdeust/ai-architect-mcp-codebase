"""Tests for the banner of README.md: its frame, and its words, which follow the server.

The numbers of the frame stand here a second time, apart from scripts/diagram_frame.py, so that a frame changed there
alone is refused.
"""

from __future__ import annotations

import json
import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import codebase_diagrams as cd  # noqa: E402  (imports follow the path fix)
import diagram_banner as banner  # noqa: E402
from diagram_figure import figure_defects  # noqa: E402
from diagram_fixtures import REPO, Views  # noqa: E402
from diagram_frame import ACROSS, READING, SCALE, Banner, Step  # noqa: E402
from diagram_frame import banner as framed  # noqa: E402
from diagram_look import Overflow, measure  # noqa: E402

FRAME = {
    "view": "0 0 838 340",
    "size": (838, 340),
    "kicker": (21, 34),
    "title": (21, 76),
    "rule": ("M21 94H139", "butt"),
    "dot": (146, 94),
    "type": {
        "label": 16,
        "diagram-title": 38,
        "section-title": 20,
        "brick-name": 16,
        "badge": 16,
        "brick-text": 16,
        "legend": 16,
    },
    "cards": [(21, 112, 252, 206, 14), (293, 112, 252, 206, 14), (565, 112, 252, 206, 14)],
}


def numbers(found: tuple[str, ...]) -> tuple[float, ...]:
    return tuple(float(each) for each in found)


def frame_of(svg: str) -> dict:
    """What a banner shows of its frame, read from the picture alone."""
    [(view, *size)] = re.findall(r'^<svg [^>]*viewBox="([^"]+)" width="(\d+)" height="(\d+)"', svg)
    [kicker] = re.findall(r'<text x="(\d+)" y="(\d+)" data-type-role="label"', svg)
    [title] = re.findall(r'<text x="(\d+)" y="(\d+)" data-type-role="diagram-title"', svg)
    [(rule, paint)] = re.findall(r'<path d="(M\d+ \d+H\d+)"([^>]*)>', svg)
    ends = re.search(r'stroke-linecap="(\w+)"', paint)
    [dot] = re.findall(r'<circle cx="(\d+)" cy="(\d+)" r="4"', svg)
    card = r'<rect x="([\d.]+)" y="(\d+)" width="([\d.]+)" height="(\d+)" rx="(\d+)" [^>]*stroke='
    return {
        "view": view,
        "size": numbers(size),
        "kicker": numbers(kicker),
        "title": numbers(title),
        "rule": (rule, ends[1] if ends else "butt"),
        "dot": numbers(dot),
        "type": {
            role: int(size) for role, size in re.findall(r'data-type-role="([\w-]+)"[^>]*? font-size="(\d+)"', svg)
        },
        "cards": [numbers(each) for each in re.findall(card, svg)],
    }


def drawn(steps: int = 3, says: str = "It says.", **words: str) -> str:
    """A banner of the frame with these words."""
    given = {"kicker": "K", "title": "T", "tag": "YOU", "head": "H", **words}
    step = Step(given["tag"], given["head"], "#a53e00", "#f8f7f2", [("brick-text", says)])
    return framed(Banner(given["kicker"], given["title"], "In words.", "a source", [step] * steps))


class TheBannerStandsInItsFrame(unittest.TestCase):
    SVG = REPO.read(banner.PICTURE)

    def test_the_committed_banner_has_the_frame_and_no_other_size_passes_for_it(self) -> None:
        self.assertEqual(frame_of(self.SVG), FRAME)
        for old, new in (
            ('width="838" height="340" role', 'width="360" height="340" role'),
            ('width="838" height="340" role', 'width="838" height="360" role'),
            ('viewBox="0 0 838 340"', 'viewBox="0 0 540 874"'),
            ('x="293" y="112"', 'x="293" y="120"'),
            ('x="21" y="34"', 'x="21" y="38"'),
            ('stroke-width="3"/>', 'stroke-width="3" stroke-linecap="round"/>'),
        ):
            with self.subTest(new):
                self.assertIn(old, self.SVG)
                self.assertNotEqual(frame_of(self.SVG.replace(old, new)), FRAME)

    def test_the_readme_shows_it_at_its_own_size(self) -> None:
        """An image of Markdown has no width of its own: the page shows the 838 pixels that the picture asks for."""
        page = REPO.read("README.md")
        self.assertEqual(
            len(re.findall(r"^!\[Who uses this function\? 1\. .*\]\(assets/banner\.svg\)$", page, re.M)), 1
        )
        self.assertNotIn("<img", page)

    def test_the_cards_are_as_wide_and_an_arrow_stands_between_two(self) -> None:
        four = drawn(steps=4)
        self.assertEqual([card[:3] for card in frame_of(four)["cards"]], [(x, 112, 184) for x in (21, 225, 429, 633)])
        self.assertEqual(len(re.findall(r'<path d="M[^"]+L[^"]+L', four)), 3)

    def test_it_reads_in_the_column_of_the_page(self) -> None:
        self.assertEqual(figure_defects(self.SVG, READING), [])
        small = figure_defects(self.SVG, READING._replace(screen=830))
        self.assertIn('"THE SERVER" is 15.8 px tall in the column of a README, 16 px at least', small)
        # The command reads this picture in that place, and another one on a phone, where 16 units are too small.
        self.assertEqual(cd._defects(banner.PICTURE, self.SVG), [])
        self.assertRegex(
            " ".join(cd._defects("docs/diagrams/other.svg", self.SVG)), "PICTURE_DEFECT docs/diagrams/other.svg"
        )

    def test_a_text_that_runs_past_its_card_is_refused_by_the_title_of_the_card(self) -> None:
        # Each word takes a line of its own: a card holds five under a title of one line.
        self.assertIn('y="298"', drawn(says=" ".join(["w" * 15] * 5)))
        with self.assertRaisesRegex(Overflow, "^LAYOUT_CARD_OVERFLOW H: its last line stands at 320, 304 at most$"):
            drawn(says=" ".join(["w" * 15] * 6))

    def test_a_text_wider_than_its_line_is_refused_by_its_name(self) -> None:
        for name, role, room, where in (
            ("kicker", "label", ACROSS, "kicker"),
            ("title", "diagram-title", ACROSS, "title"),
            ("tag", "badge", 180, "H"),
        ):
            with self.subTest(name):
                most = int(room / measure("x", role, SCALE))
                self.assertIn("x" * most, drawn(**{name: "x" * most}))
                with self.assertRaisesRegex(Overflow, f"^LAYOUT_TEXT_OVERFLOW {where}: "):
                    drawn(**{name: "x" * (most + 1)})


class TheBannerFollowsTheServer(Views):
    ANSWER = "docs/diagrams/requests-get-impact.json"

    def answered(self, edit) -> cd.Repo:
        """The repository with another answer of the server."""
        answer = json.loads(REPO.read(self.ANSWER))
        edit(answer)
        return REPO.overlay({self.ANSWER: json.dumps(answer)})

    def test_the_picture_and_the_text_show_the_callers_that_the_server_named(self) -> None:
        answer = json.loads(REPO.read(self.ANSWER))
        names = [each["qualified_name"] for each in answer["callers"]]
        page, picture = REPO.read(banner.DOCUMENT), REPO.read(banner.PICTURE)
        # The text between the marks of code, as it stands: nothing is folded, escaped or put in another order.
        self.assertEqual(re.findall(r"^- \*\*\S+\*\*: `(.*)`$", page, re.M), names)
        for name in [answer["qualified_name"], *names]:
            self.assertIn(name.rpartition("::")[2], picture)
        self.assertIn(f"*Who calls `{answer['qualified_name'].rpartition('::')[2]}` in ", page)

    def test_another_answer_asks_for_a_new_picture_and_a_new_text(self) -> None:
        def join(answer: dict) -> None:
            answer["callers"].append({"qualified_name": "src/new.py::<Late>::joined"})
            answer["callers_total"] += 1

        more = self.answered(join)
        self.drawn_again(banner, more, ">5 functions call</text>")
        self.drawn_again(banner, more, ">joined</text>")
        self.told_again(banner, more, "- **joined**: `src/new.py::<Late>::joined`")

    def test_an_answer_that_the_words_do_not_fit_is_refused(self) -> None:
        for other in ({"epistemic": "no-known-gap"}, {"callers_total": 5}, {"tool": "get_symbol"}, {"callers": []}):
            with self.subTest(other):
                self.refused(banner, self.answered(lambda answer: answer.update(other)), "EXAMPLE_NOT_READ ")
        self.refused(banner, self.said(banner, lambda d: d["example"].pop("release")), "DATA_BAD_SHAPE example")
        self.refused(banner, self.said(banner, lambda d: d["steps"][1].update(shows="x")), "LIST_UNKNOWN steps[1]")

    def test_a_language_that_joins_asks_for_a_new_line(self) -> None:
        [line] = [each for each in self.page(banner, REPO).splitlines() if each.startswith("**Reads ")]
        self.assertIn(", TypeScript (and JavaScript), ", line)
        names = line.removeprefix("**Reads ").removesuffix(".").split(" languages:** ")
        self.assertEqual(int(names[0]), len(names[1].replace(" and ", ", ").split(", ")))
        joined = self.edited("src/parser/language.rs", "pub enum Language {", "pub enum Language {\n    Zig,")
        self.told_again(banner, joined, f"**Reads {int(names[0]) + 1} languages:** ")
        self.assertIn("Zig", self.page(banner, joined))

    def test_a_count_written_by_hand_or_a_sentence_that_nothing_holds_is_refused(self) -> None:
        text = "It answers in 2 seconds."
        self.refused(banner, self.said(banner, lambda d: d.update(title=text)), "TEXT_WRITES_A_NUMBER title")
        staged = self.said(banner, lambda d: d["steps"][0].update(says="It works in stages."))
        self.refused(banner, staged, "SENTENCE_WITHOUT_CLAIM banner: It works in stages.")

    def test_a_step_without_its_words_or_with_others_is_refused(self) -> None:
        self.refused(banner, self.said(banner, lambda d: d["steps"][0].pop("says")), "DATA_BAD_SHAPE steps[0]")
        self.refused(banner, self.said(banner, lambda d: d["steps"][1].update(more="x")), "DATA_BAD_SHAPE steps[1]")
        self.refused(banner, self.said(banner, lambda d: d["steps"].append(None)), "DATA_BAD_SHAPE steps[3]")
        for steps in (None, [], {"by": "server"}):
            with self.subTest(steps=steps):
                refused = self.said(banner, lambda d, steps=steps: d.update(steps=steps))
                self.assertEqual(self.reasons(banner, refused), ["DATA_BAD_SHAPE steps"])

    def test_a_step_by_nobody_that_the_banner_knows_is_refused(self) -> None:
        cloud = self.said(banner, lambda d: d["steps"][0].update(by="cloud"))
        self.assertEqual(self.reasons(banner, cloud), ["ACTOR_UNKNOWN steps[0]: cloud"])


if __name__ == "__main__":
    unittest.main()

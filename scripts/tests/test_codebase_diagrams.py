"""Tests for scripts/codebase_diagrams.py: the loop diagram and README block of this repository.

They hold the committed view to its sources (a hand edit is refused), the
shared files to their recorded digests (a copy edited here alone is refused),
each source to its shape (a broken copy is refused by name and place), and the
view to the closed vocabulary of the paper look. Standard library only.
"""

from __future__ import annotations

import copy
import json
import re
import sys
import unittest
import xml.etree.ElementTree as ElementTree
from pathlib import Path
from tempfile import TemporaryDirectory

# This directory's parent, so the generator imports from any working directory:
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import codebase_diagrams as cd  # noqa: E402  (import follows the path fix)

REPO = cd.Repo(cd.ROOT)
LOOK_DATA = json.loads(REPO.read(cd.LOOK_PATH))
LOOK = cd.Look(LOOK_DATA)
LOOP = json.loads(REPO.read(cd.LOOP_PATH))
SLICE = json.loads(REPO.read(cd.SLICE_PATH))


def run(repo: cd.Repo, argv: list[str]) -> tuple[int, list[str], dict[str, str]]:
    lines: list[str] = []
    written: dict[str, str] = {}
    code = cd.main(argv, repo, written.__setitem__, lines.append)
    return code, lines, written


class TheCommittedViewsFollowTheirSources(unittest.TestCase):
    def test_the_check_passes_on_the_committed_tree(self) -> None:
        self.assertEqual(run(REPO, []), (0, [], {}))

    def test_write_rewrites_the_view_and_the_readme_and_nothing_else(self) -> None:
        code, lines, written = run(REPO, ["--write"])
        self.assertEqual((code, lines), (0, []))
        self.assertEqual(sorted(written), sorted([cd.VIEW_PATH, cd.README_PATH]))
        self.assertEqual(written[cd.VIEW_PATH], REPO.read(cd.VIEW_PATH))

    def test_a_hand_edited_view_is_stale(self) -> None:
        svg = REPO.read(cd.VIEW_PATH)
        edited = svg.replace('<g data-status="next" data-to="approve-admit">', '<g data-status="ready" data-to="approve-admit">')
        self.assertNotEqual(edited, svg)
        code, lines, _ = run(REPO.overlay({cd.VIEW_PATH: edited}), [])
        self.assertEqual(code, 1)
        self.assertEqual(lines, [f"VIEW_STALE {cd.VIEW_PATH}: run `python3 scripts/codebase_diagrams.py --write`"])

    def test_a_hand_edited_readme_block_is_stale(self) -> None:
        readme = REPO.read(cd.README_PATH)
        edited = readme.replace("`next`", "`ready`", 1)
        self.assertNotEqual(edited, readme)
        self.assertEqual(run(REPO.overlay({cd.README_PATH: edited}), [])[0], 1)

    def test_a_readme_without_its_block_is_refused(self) -> None:
        readme = REPO.read(cd.README_PATH)
        for broken in (readme.replace(cd.END, ""), readme.replace(cd.BEGIN, ""), readme + cd.BEGIN + cd.END, None):
            code, lines, written = run(REPO.overlay({cd.README_PATH: broken}), ["--write"])
            self.assertEqual((code, written), (2, {}))
            self.assertEqual(lines, ["README_BLOCK_MISSING README.md needs exactly one codebase-loop block"])

    def test_an_unknown_argument_is_refused(self) -> None:
        self.assertEqual(run(REPO, ["--check"])[:2], (2, ["USAGE: python3 scripts/codebase_diagrams.py [--write]"]))
        self.assertEqual(run(REPO, ["--write", "--write"])[0], 2)


class TheSharedFilesKeepTheirDigests(unittest.TestCase):
    DIGESTS = REPO.read(cd.DIGEST_PATH)
    LOOK_TEXT = REPO.read(cd.LOOK_PATH)
    LOOP_TEXT = REPO.read(cd.LOOP_PATH)

    def test_the_record_is_the_format_shasum_reads(self) -> None:
        pin = REPO.read(cd.LOOP_VIEW_DIGEST_PATH)
        self.assertEqual(
            self.DIGESTS,
            f"{cd.sha256(self.LOOK_TEXT)}  paper-look.json\n{cd.sha256(self.LOOP_TEXT)}  architect-os-loop.json\n"
            f"{cd.sha256(pin)}  loop-view.sha256\n",
        )

    def test_a_digest_is_of_the_bytes_as_committed(self) -> None:
        # A checkout that turned LF into CRLF changes the bytes: refused, as `shasum -c` refuses it.
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for name in (*cd.SHARED_FILES, "shared-data.sha256"):
                (root / "docs/diagrams").mkdir(parents=True, exist_ok=True)
                data = (cd.ROOT / "docs/diagrams" / name).read_bytes()
                (root / "docs/diagrams" / name).write_bytes(data.replace(b"\n", b"\r\n") if name == "architect-os-loop.json" else data)
            self.assertEqual(cd.check_digests(cd.Repo(root)), ["SHARED_FILE_CHANGED architect-os-loop.json"])

    def test_the_layout_pin_holds_both_drawings_to_one_picture(self) -> None:
        pin = REPO.read(cd.LOOP_VIEW_DIGEST_PATH)
        self.assertEqual(pin, f"{cd.layout_digest(LOOK, LOOP)}  loop-view\n")
        body, height, desc = cd.loop_layout(LOOK, LOOP)
        self.assertEqual(cd.layout_digest(LOOK, LOOP), cd.sha256("\n".join([desc, str(height), *body])))
        self.assertNotEqual(cd.layout_digest(LOOK, LOOP, "ai-architect-mcp-spec"), cd.layout_digest(LOOK, LOOP))
        drifted = "0" * 64 + "  loop-view\n"
        record = self.DIGESTS.replace(cd.sha256(pin), cd.sha256(drifted))
        code, lines, written = run(REPO.overlay({cd.LOOP_VIEW_DIGEST_PATH: drifted, cd.DIGEST_PATH: record}), ["--write"])
        self.assertEqual((code, written), (2, {}))
        self.assertEqual(lines, [f"LOOP_VIEW_DRIFT {cd.LOOP_VIEW_DIGEST_PATH}: the layout gives {pin.strip()}"])
        self.assertEqual(cd.sha256("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")

    def test_each_broken_copy_is_refused_and_draws_nothing(self) -> None:
        cases = {
            "a look edited here alone": ({cd.LOOK_PATH: self.LOOK_TEXT.replace("#cf6e39", "#cf6e3a")}, ["SHARED_FILE_CHANGED paper-look.json"]),
            "a loop edited here alone": ({cd.LOOP_PATH: self.LOOP_TEXT.replace('"status": "next"', '"status": "ready"', 1)}, ["SHARED_FILE_CHANGED architect-os-loop.json"]),
            "a shared file removed": ({cd.LOOP_PATH: None}, ["SHARED_FILE_MISSING architect-os-loop.json"]),
            "no digest record": ({cd.DIGEST_PATH: None}, [f"SHARED_DIGEST_MISSING {cd.DIGEST_PATH}"]),
            "a record in another order": ({cd.DIGEST_PATH: "\n".join(reversed(self.DIGESTS.split("\n")))}, [f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"]),
            "a record with one space": ({cd.DIGEST_PATH: self.DIGESTS.replace("  paper", " paper")}, [f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"]),
            "a short digest": ({cd.DIGEST_PATH: self.DIGESTS[2:]}, [f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"]),
            "a third file named": ({cd.DIGEST_PATH: self.DIGESTS + "a" * 64 + "  extra.json\n"}, [f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"]),
        }
        for name, (files, expected) in cases.items():
            with self.subTest(name):
                repo = REPO.overlay(files)
                self.assertEqual(cd.check_digests(repo), expected)
                self.assertEqual(run(repo, ["--write"]), (2, expected, {}))

    def test_the_look_and_the_loop_name_one_architect_os_commit(self) -> None:
        self.assertEqual(LOOK_DATA["source"]["repository"], "cdeust/architect-os")
        self.assertRegex(LOOP["source"]["commit"], r"^[0-9a-f]{40}$")
        self.assertEqual(LOOK_DATA["source"]["commit"], LOOP["source"]["commit"])


class ABrokenLoopIsRefusedByNameAndPlace(unittest.TestCase):
    def test_the_committed_loop_holds(self) -> None:
        self.assertEqual(cd.validate_loop(LOOP, LOOK.paper), [])
        self.assertEqual(tuple(r["id"] for r in LOOP["repositories"]), cd.REPOSITORIES)

    def test_each_broken_copy(self) -> None:
        def edit(change):
            loop = copy.deepcopy(LOOP)
            replaced = change(loop)
            return loop if replaced is None else replaced

        cases = [
            ("a list", lambda l: [l], "LOOP_NOT_OBJECT loop"),
            ("an unknown key", lambda l: l.update(extra=1), "LOOP_UNKNOWN_KEY loop.extra"),
            ("no invariant", lambda l: l.pop("invariant") and None, "LOOP_MISSING_KEY loop.invariant"),
            ("a blank invariant", lambda l: l.update(invariant=" "), "LOOP_BAD_TEXT invariant"),
            ("a short commit", lambda l: l["source"].update(commit="39c87fb3"), "LOOP_BAD_COMMIT source.commit"),
            ("a zone ink the look lacks", lambda l: l["zones"]["host"].update(ink="violet"), "LOOP_UNKNOWN_COLOUR zones.host"),
            ("zones as a list", lambda l: l.update(zones=[]), "LOOP_NOT_OBJECT zones"),
            ("stations as an object", lambda l: l.update(stations={}), "LOOP_NOT_LIST stations"),
            ("a station out of order", lambda l: l["stations"][1].update(number=3), "LOOP_STATION_ORDER stations[1]"),
            ("a station listed twice", lambda l: l["stations"][1].update(id="intent-spec"), "LOOP_BAD_ID stations[1]"),
            ("a station name stating a status", lambda l: l["stations"][2].update(name="Build, ready"), "LOOP_BAD_TEXT stations[2].name"),
            ("a station in an unknown zone", lambda l: l["stations"][2].update(zone="cloud"), "LOOP_UNKNOWN_ZONE stations[2]"),
            ("commands as text", lambda l: l["stations"][0].update(commands="plan:spec"), "LOOP_BAD_TEXT stations[0].commands"),
            ("a fourth repository", lambda l: l["repositories"].append({"id": "other", "role": "x"}), "LOOP_REPOSITORIES repositories"),
            ("a repository without a role", lambda l: l["repositories"][1].update(role=""), "LOOP_BAD_TEXT repositories[1].role"),
            ("a link of the host itself", lambda l: l["links"][0].update(repository="architect-os"), "LOOP_UNKNOWN_REPOSITORY links[0]"),
            ("a link to an unknown station", lambda l: l["links"][0].update(station="ship"), "LOOP_UNKNOWN_STATION links[0]"),
            ("a link with another status", lambda l: l["links"][0].update(status="done"), "LOOP_BAD_STATUS links[0]"),
            ("a link citing no brick", lambda l: l["links"][0].update(bricks=[]), "LOOP_WITHOUT_BRICK links[0]"),
            ("a brick that is not an id", lambda l: l["links"][0].update(bricks=["Plan Spec"]), "LOOP_WITHOUT_BRICK links[0]"),
            ("words stating a status", lambda l: l["links"][2].update(says="its brief, next"), "LOOP_BAD_TEXT links[2].says"),
            ("a null link", lambda l: l["links"].append(None), f"LOOP_NOT_OBJECT links[{len(LOOP['links'])}]"),
            ("a seventh station", lambda l: l["stations"].append({**l["stations"][5], "id": "reflect", "number": 7, "name": "Reflect"}), "LOOP_STATION_COUNT stations"),
            ("five stations", lambda l: l["stations"].pop() and None, "LOOP_STATION_COUNT stations"),
            ("a station id ending in a newline", lambda l: l["stations"][0].update(id="intent-spec\n"), "LOOP_BAD_ID stations[0]"),
            ("a brick id ending in a newline", lambda l: l["links"][0].update(bricks=["plan-spec\n"]), "LOOP_WITHOUT_BRICK links[0]"),
        ]
        for name, change, reason in cases:
            with self.subTest(name):
                self.assertIn(reason, cd.validate_loop(edit(change), LOOK.paper))


class ACapabilityIsDrawnOnlyWithItsEvidence(unittest.TestCase):
    def test_the_committed_slice_holds(self) -> None:
        self.assertEqual(cd.validate_slice(SLICE, REPO), [])

    def test_each_broken_copy(self) -> None:
        def edit(change):
            slice_ = copy.deepcopy(SLICE)
            change(slice_)
            return slice_

        cases = [
            ("an unknown key", lambda s: s.update(extra=1), "SLICE_BAD_SHAPE slice"),
            ("another version", lambda s: s.update(version=2), "SLICE_BAD_VERSION version"),
            ("no capability", lambda s: s.update(capabilities=[]), "SLICE_NOT_LIST capabilities"),
            ("a capability listed twice", lambda s: s["capabilities"].append(copy.deepcopy(s["capabilities"][0])), f"SLICE_BAD_ID capabilities[{len(SLICE['capabilities'])}]"),
            ("a title stating a status", lambda s: s["capabilities"][0].update(title="the brief, ready"), "SLICE_BAD_TEXT capabilities[0].title"),
            ("a path ending in a newline", lambda s: s["capabilities"][0]["code"].update(path="src/x.rs\n"), "SLICE_BAD_PATH capabilities[0].code"),
            ("a path outside the repository", lambda s: s["capabilities"][0]["code"].update(path="../etc/passwd"), "SLICE_BAD_PATH capabilities[0].code"),
            ("an absolute path", lambda s: s["capabilities"][0]["test"].update(path="/etc/passwd"), "SLICE_BAD_PATH capabilities[0].test"),
            ("a path with an empty part", lambda s: s["capabilities"][0]["test"].update(path="src//x.rs"), "SLICE_BAD_PATH capabilities[0].test"),
            ("a code file that is gone", lambda s: s["capabilities"][0]["code"].update(path="src/gone.rs"), "EVIDENCE_MISSING_FILE capabilities[0].code:src/gone.rs"),
            ("a test that no longer names it", lambda s: s["capabilities"][1]["test"].update(symbol="no_such_test_name"), "EVIDENCE_MISSING_NAME capabilities[1].test:no_such_test_name"),
            ("evidence without a symbol", lambda s: s["capabilities"][2]["test"].update(symbol=""), "SLICE_BAD_SHAPE capabilities[2].test"),
        ]
        for name, change, reason in cases:
            with self.subTest(name):
                self.assertIn(reason, cd.validate_slice(edit(change), REPO))

    def test_a_removed_test_function_is_refused_even_when_its_tool_is_still_named(self) -> None:
        test_path = SLICE["capabilities"][0]["test"]["path"]
        source = REPO.read(test_path)
        gone = source.replace("fn build_codebase_brief_answers_deterministically_over_stdio", "fn another_test")
        self.assertIn("build_codebase_brief", gone)
        code, lines, _ = run(REPO.overlay({test_path: gone}), [])
        self.assertEqual(code, 2)
        self.assertEqual(lines, [f"EVIDENCE_MISSING_NAME capabilities[0].test:fn build_codebase_brief_answers_deterministically_over_stdio"])
        for cap in SLICE["capabilities"]:
            self.assertRegex(cap["test"]["symbol"], r"^(fn|def) \w+$")

    def test_a_removed_function_is_refused_by_the_command(self) -> None:
        code_path = SLICE["capabilities"][2]["code"]["path"]
        source = REPO.read(code_path)
        gone = source.replace("fn check_output_outside_repo", "fn renamed_guard")
        code, lines, written = run(REPO.overlay({code_path: gone}), ["--write"])
        self.assertEqual((code, written), (2, {}))
        self.assertEqual(lines, [f"EVIDENCE_MISSING_NAME capabilities[2].code:fn check_output_outside_repo"])

    def test_the_readme_lists_each_capability_with_its_code_and_test(self) -> None:
        block = cd.render_block(LOOP, SLICE)
        for cap in SLICE["capabilities"]:
            self.assertIn(f"| `ready` | [code]({cap['code']['path']}) · [test]({cap['test']['path']}) |", block)


class TheLoopViewFollowsTheLoopFile(unittest.TestCase):
    def test_one_square_per_link_in_its_status_under_its_station(self) -> None:
        svg = cd.render_loop(LOOK, LOOP)
        for repository in cd.REPOSITORIES:
            start = svg.index(f'<g id="lane-{repository}">')
            following = [svg.index(f'<g id="lane-{other}">') for other in cd.REPOSITORIES if svg.index(f'<g id="lane-{other}">') > start]
            lane = svg[start:min(following)] if following else svg[start:]
            drawn = re.findall(r'<g data-status="(\w+)" data-to="([\w-]+)">', lane)
            expected = [(l["status"], l["station"]) for l in LOOP["links"] if l["repository"] == repository]
            self.assertEqual(drawn, expected, repository)
        turned = copy.deepcopy(LOOP)
        turned["links"][3]["status"] = "ready"
        self.assertIn('<g data-status="ready" data-to="approve-admit">', cd.render_loop(LOOK, turned))

    def test_the_stations_carry_architect_os_names_in_their_zones(self) -> None:
        svg = cd.render_loop(LOOK, LOOP)
        for station in LOOP["stations"]:
            start = svg.index(f'<g id="station-{station["id"]}">')
            group = svg[start:svg.index("</g>", start)]
            zone = LOOP["zones"][station["zone"]]
            self.assertIn(f">{cd.esc(station['name'])}</text>", group)
            self.assertIn(f">{zone['word']}</text>", group)
            self.assertIn(f'fill="{LOOK.paper[zone["sheet"]]}"', group)

    def test_only_this_repository_lane_wears_the_accent(self) -> None:
        svg = cd.render_loop(LOOK, LOOP)
        washed = re.findall(r'<g id="lane-([\w-]+)">\s*<path [^>]*/>\s*<path [^>]*fill="(#[0-9a-f]{6})" stroke="(#[0-9a-f]{6})"', svg)
        accent = (LOOK.paper["accentWash"], LOOK.paper["accent"])
        self.assertEqual([(lane, (fill, stroke) == accent) for lane, fill, stroke in washed], [
            ("architect-os", False), ("ai-architect-mcp-spec", False), ("ai-architect-mcp-codebase", True),
        ])
        self.assertEqual(svg.count("THIS REPOSITORY"), 1)

    def test_the_legend_shows_only_the_statuses_the_links_use(self) -> None:
        def legend(svg: str) -> list[str]:
            return re.findall(r'<g class="badge" data-status="(\w+)">', svg[: svg.index('<g id="station-')])

        self.assertEqual(legend(cd.render_loop(LOOK, LOOP)), ["ready", "next"])
        gap = copy.deepcopy(LOOP)
        gap["links"][5]["status"] = "gap"
        self.assertEqual(legend(cd.render_loop(LOOK, gap)), ["ready", "next", "gap"])
        self.assertIn(">named as missing by architect-os</text>", cd.render_loop(LOOK, gap))
        ready = copy.deepcopy(LOOP)
        for link in ready["links"]:
            link["status"] = "ready"
        self.assertEqual(legend(cd.render_loop(LOOK, ready)), ["ready"])

    def test_a_source_not_json_and_a_text_too_wide_exit_2_by_name(self) -> None:
        self.assertEqual(run(REPO.overlay({cd.SLICE_PATH: "{"}), []), (2, [f"SOURCE_NOT_JSON {cd.SLICE_PATH}"], {}))
        self.assertEqual(run(REPO.overlay({cd.SLICE_PATH: None}), []), (2, [f"SOURCE_MISSING {cd.SLICE_PATH}"], {}))
        # A loop changed with its record, whose link no longer fits its column.
        loop_text = REPO.read(cd.LOOP_PATH)
        wide = loop_text.replace(LOOP["links"][0]["says"], "x" * 26, 1)
        record = REPO.read(cd.DIGEST_PATH).replace(cd.sha256(loop_text), cd.sha256(wide))
        code, lines, written = run(REPO.overlay({cd.LOOP_PATH: wide, cd.DIGEST_PATH: record}), ["--write"])
        self.assertEqual((code, written), (2, {}))
        self.assertEqual(len(lines), 1)
        self.assertTrue(lines[0].startswith("LAYOUT_TEXT_OVERFLOW: "), lines[0])

    def test_a_link_too_wide_for_its_column_is_refused(self) -> None:
        wide = copy.deepcopy(LOOP)
        wide["links"][0]["says"] = "x" * 26
        with self.assertRaisesRegex(ValueError, "LAYOUT_TEXT_OVERFLOW: link ai-architect-mcp-spec intent-spec"):
            cd.render_loop(LOOK, wide)
        wide["links"][0]["says"] = "x" * 25
        cd.render_loop(LOOK, wide)

    def test_the_view_is_the_same_bytes_on_every_run(self) -> None:
        self.assertEqual(cd.render_loop(LOOK, LOOP), cd.render_loop(LOOK, copy.deepcopy(LOOP)))
        self.assertNotIn("\r", cd.render_loop(LOOK, LOOP))


class TheViewHoldsOnlyWhatThePaperLookAdmits(unittest.TestCase):
    SVG = REPO.read(cd.VIEW_PATH)

    def test_it_is_well_formed_xml(self) -> None:
        root = ElementTree.fromstring(self.SVG)
        self.assertEqual(root.tag, "{http://www.w3.org/2000/svg}svg")
        hostile = copy.deepcopy(LOOP)
        hostile["repositories"][2]["role"] = 'A role with <script>alert("x")</script> & -- in it'
        ElementTree.fromstring(cd.render_loop(LOOK, hostile))

    def test_only_closed_elements_attributes_and_the_look_colours(self) -> None:
        # Every colour the look names: its palette and the strokes, washes and words of its statuses.
        PALETTE = set(LOOK_DATA["colours"].values()) | {v for look in LOOK_DATA["status"].values() for k, v in look.items() if k != "dash"}
        elements = set(LOOK_DATA["closed"]["elements"])
        attributes = set(LOOK_DATA["closed"]["attributes"])
        # A comment is matched as a whole by the first branch, so its text is never read as a tag;
        # the view holds exactly its two header comments.
        marks = re.findall(r"<!--[\s\S]*?-->|<([a-zA-Z]+)((?:\s+[\w:-]+=\"[^\"]*\")*)\s*/?>", self.SVG)
        self.assertEqual(sum(1 for name, _ in marks if name == ""), 2)
        tags = [(name, attrs) for name, attrs in marks if name != ""]
        self.assertGreater(len(tags), 50)
        for name, attrs in tags:
            self.assertIn(name, elements)
            for key, value in re.findall(r'([\w:-]+)="([^"]*)"', attrs):
                if key == "xmlns":
                    continue
                self.assertIn(key, attributes, f"{key} on <{name}>")
                if key in ("fill", "stroke"):
                    self.assertTrue(value == "none" or value in PALETTE, f'{key}="{value}"')
        self.assertNotRegex(self.SVG, r"href|url\((?!#[am]\))|@import|<script|filter")

    def test_each_text_has_its_role_family_size_and_weight(self) -> None:
        texts = [dict(re.findall(r'([\w-]+)="([^"]*)"', attrs)) for attrs in re.findall(r"<text ([^>]*)>", self.SVG)]
        self.assertGreater(len(texts), 20)
        for attrs in texts:
            spec = LOOK_DATA["type"][attrs["data-type-role"]]
            self.assertEqual(attrs["font-size"], str(spec["size"]))
            self.assertEqual(attrs.get("font-family"), None if spec["family"] == "sans" else LOOK_DATA["families"][spec["family"]])
            self.assertEqual(attrs.get("font-weight"), "600" if spec["bold"] else None)

    def test_it_opens_with_the_lockup(self) -> None:
        self.assertRegex(self.SVG, r'<text x="64" y="70" data-type-role="label"[^>]*>AI-ARCHITECT-MCP-CODEBASE · THE ARCHITECT-OS LOOP</text>')
        self.assertRegex(self.SVG, r'<text x="64" y="124" data-type-role="diagram-title"[^>]*>Where Codebase sits in the loop</text>')
        self.assertIn(f'<path d="M64 146H180" fill="none" stroke="{LOOK.paper["accent"]}" stroke-width="2"/>', self.SVG)


class TheMeasureIsTheLookOfTheSibling(unittest.TestCase):
    """The same numbers ai-architect-mcp-spec's svg-kit pins, so both siblings lay out alike."""

    def test_measures(self) -> None:
        self.assertAlmostEqual(LOOK.measure("x", "brick-text"), 7.5)
        self.assertAlmostEqual(LOOK.measure("x", "brick-name"), 9.452)
        self.assertAlmostEqual(LOOK.measure("ab", "label"), 14.472)
        self.assertAlmostEqual(LOOK.measure("A", "diagram-title"), 30.32)
        self.assertIsNone(LOOK.measure("é", "brick-text"))
        self.assertIsNone(LOOK.measure("é", "label"))
        self.assertAlmostEqual(LOOK.measure("·▲", "label"), 2 * 7.236)
        with self.assertRaisesRegex(ValueError, "LAYOUT_TEXT_UNMEASURED: here"):
            LOOK.fit("é", "brick-text", 100, "here")

    def test_fit_and_wrap(self) -> None:
        with self.assertRaisesRegex(ValueError, 'LAYOUT_TEXT_OVERFLOW: here: "x{40}" needs 300.0 of 100'):
            LOOK.fit("x" * 40, "brick-text", 100, "here")
        self.assertEqual(LOOK.fit("x" * 10, "brick-text", 75, "here"), "x" * 10)
        self.assertEqual(LOOK.wrap("xx yy zz", "brick-text", 20), ["xx", "yy", "zz"])
        self.assertEqual(LOOK.wrap("xx yy zz", "brick-text", 40), ["xx yy", "zz"])
        self.assertEqual(LOOK.wrap("", "brick-text", 30), [])

    def test_badge_is_the_sibling_string(self) -> None:
        self.assertEqual(
            LOOK.badge("next", 10, 20),
            '<g class="badge" data-status="next"><rect x="10" y="9" width="12" height="14" rx="3" fill="none" stroke="#61554e" stroke-dasharray="3 2.5"/>'
            '<text x="28" y="20" data-type-role="badge" font-family="Menlo, Consolas, DejaVu Sans Mono, Liberation Mono, monospace" font-size="12" font-weight="600" fill="#61554e">next</text></g>',
        )

    def test_markdown_text_escapes_each_active_character_once_and_flattens_line_breaks(self) -> None:
        self.assertEqual(cd.markdown_text("a|b"), "a\\|b")
        self.assertEqual(cd.markdown_text("\\|`*_~[]<>&$#"), "\\\\\\|\\`\\*\\_\\~\\[\\]\\<\\>\\&\\$\\#")
        self.assertEqual(cd.markdown_text("a\r\nb\nc\rd\u2028e\u2029f"), "a b c d e f")
        row = cd.render_block({**LOOP, "repositories": [{**r, "role": "x | y\n`z`"} if r["id"] == "architect-os" else r for r in LOOP["repositories"]]}, SLICE)
        self.assertIn("| x \\| y \\`z\\` | every station |", row)

    def test_numbers_round_half_up_to_one_decimal(self) -> None:
        self.assertEqual([cd.num(v) for v in (1.25, 1.0, 2.05, -0.05, 146)], ["1.3", "1", "2.1", "0", "146"])


if __name__ == "__main__":
    unittest.main()

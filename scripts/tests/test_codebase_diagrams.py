"""Tests for scripts/codebase_diagrams.py, the command, and for the view of architect-os's loop.

They hold every picture and every block of a document to its sources (a hand edit
is refused), the copy of architect-os's picture and the shared look to their
recorded digests (a copy edited here is refused), and each capability to the code
and the test it names. The other views are in test_diagram_views.py. Standard
library only.
"""

from __future__ import annotations

import copy
import json
import sys
import unittest
import xml.etree.ElementTree as ElementTree
from pathlib import Path
from tempfile import TemporaryDirectory

# This directory's parent, so the generator imports from any working directory:
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import codebase_diagrams as cd  # noqa: E402  (imports follow the path fix)
import diagram_loop as loop  # noqa: E402
from diagram_markdown import begin, end, markdown_text  # noqa: E402

REPO = cd.Repo(cd.ROOT)
PICTURE = REPO.read(loop.SHARED_PATH)
SLICE = json.loads(REPO.read(loop.SLICE_PATH))
BLOCKS = [block for view in cd.VIEWS for block in view.draw(REPO)[1]]
WRITTEN = [
    "assets/banner.svg",
    "docs/diagrams/codebase-answer.svg",
    "docs/diagrams/codebase-playbook.svg",
    "docs/diagrams/codebase-inside.svg",
    "docs/diagrams/codebase-change.svg",
    "README.md",
    "docs/architect-os.md",
    "docs/architecture.md",
    "docs/development.md",
    "docs/how-it-works.md",
]
STALE = "run `python3 scripts/codebase_diagrams.py --write`"


def run(repo: cd.Repo, argv: list[str]) -> tuple[int, list[str], dict[str, str]]:
    lines: list[str] = []
    written: dict[str, str] = {}
    code = cd.main(argv, repo, written.__setitem__, lines.append)
    return code, lines, written


class TheDocumentsFollowTheirSources(unittest.TestCase):
    def test_the_check_passes_on_the_committed_tree(self) -> None:
        self.assertEqual(run(REPO, []), (0, [], {}))

    def test_write_rewrites_the_pictures_and_their_documents_and_nothing_else(self) -> None:
        self.assertEqual(run(REPO, ["--write"]), (0, [], {path: REPO.read(path) for path in WRITTEN}))

    def test_a_picture_or_a_block_edited_by_hand_is_stale(self) -> None:
        edits = {
            "README.md": ("**Reads ", "**Reads all "),
            "docs/architect-os.md": ("| `ready` |", "| `gap` |"),
            "docs/development.md": ("1. **", "1. ***"),
            "docs/how-it-works.md": ("1. **", "1. ***"),
            "docs/architecture.md": ("| `graph_store` |", "| `graph_shop` |"),
            **{path: ("</text>", " indeed</text>") for path in WRITTEN if path.endswith(".svg")},
        }
        self.assertEqual(sorted(edits), sorted(WRITTEN))
        for path, (old, new) in edits.items():
            with self.subTest(path):
                edited = REPO.read(path).replace(old, new, 1)
                self.assertNotEqual(edited, REPO.read(path))
                self.assertEqual(run(REPO.overlay({path: edited}), []), (1, [f"VIEW_STALE {path}: {STALE}"], {}))

    def test_the_prose_around_a_block_is_not_touched(self) -> None:
        readme = f"{REPO.read('README.md')}\nA new last line.\n"
        self.assertEqual(run(REPO.overlay({"README.md": readme}), []), (0, [], {}))

    def test_a_picture_that_is_gone_is_stale_and_one_that_no_view_draws_is_refused(self) -> None:
        self.assertEqual(run(REPO.overlay({WRITTEN[0]: None}), []), (1, [f"VIEW_STALE {WRITTEN[0]}: {STALE}"], {}))
        left = "docs/diagrams/codebase-old.svg"
        self.assertEqual(run(REPO.overlay({left: "<svg/>"}), ["--write"]), (2, [f"PICTURE_WITHOUT_VIEW {left}"], {}))

    def test_a_document_without_one_of_its_blocks_is_refused(self) -> None:
        for block in BLOCKS:
            held, first, last = REPO.read(block.document), begin(block), end(block)
            broken = [held.replace(last, ""), held.replace(first, ""), held + first + last, None]
            for text in broken:
                with self.subTest(block=block.name, copy=broken.index(text)):
                    code, lines, written = run(REPO.overlay({block.document: text}), ["--write"])
                    self.assertEqual((code, written), (2, {}))
                    document = (
                        next(each for each in BLOCKS if each.document == block.document) if text is None else block
                    )
                    self.assertEqual(lines, [f"BLOCK_MISSING {block.document} needs exactly one {document.name} block"])

    def test_a_text_that_leaves_its_card_or_has_no_measure_is_refused(self) -> None:
        path = "docs/diagrams/codebase-inside.json"
        for word, reason in (("W" * 80, "LAYOUT_TEXT_OVERFLOW"), ("\u4e16", "LAYOUT_TEXT_UNMEASURED")):
            text = REPO.read(path).replace('"title": "Talk to the assistant"', f'"title": "{word}"')
            code, lines, written = run(REPO.overlay({path: text}), ["--write"])
            self.assertEqual((code, len(lines), written), (2, 1, {}))
            self.assertRegex(lines[0], f"^{reason} ")

    def test_the_reasons_of_every_view_are_given_together(self) -> None:
        gone = {loop.SLICE_PATH: None, "docs/diagrams/codebase-change.json": "{"}
        lines = run(REPO.overlay(gone), [])[1]
        self.assertEqual(
            lines, [f"SOURCE_MISSING {loop.SLICE_PATH}", "SOURCE_NOT_JSON docs/diagrams/codebase-change.json"]
        )

    def test_an_unknown_argument_is_refused(self) -> None:
        self.assertEqual(run(REPO, ["--check"])[:2], (2, ["USAGE: python3 scripts/codebase_diagrams.py [--write]"]))
        self.assertEqual(run(REPO, ["--write", "--write"])[0], 2)


class TheSharedFilesKeepTheirDigests(unittest.TestCase):
    RECORD = REPO.read(loop.DIGEST_PATH)
    LOOK = "docs/diagrams/paper-look.json"

    def test_the_record_is_the_format_shasum_reads(self) -> None:
        self.assertEqual(
            self.RECORD,
            f"{loop.sha256(PICTURE)}  three-repositories.svg\n{loop.sha256(REPO.read(self.LOOK))}  paper-look.json\n",
        )
        self.assertEqual(loop.sha256("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")

    def test_a_digest_is_of_the_bytes_as_committed(self) -> None:
        # A checkout that turned LF into CRLF changes the bytes: refused, as `shasum -c` refuses it.
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "docs/diagrams").mkdir(parents=True)
            (root / loop.DIGEST_PATH).write_bytes((cd.ROOT / loop.DIGEST_PATH).read_bytes())
            (root / self.LOOK).write_bytes((cd.ROOT / self.LOOK).read_bytes())
            (root / loop.SHARED_PATH).write_bytes((cd.ROOT / loop.SHARED_PATH).read_bytes().replace(b"\n", b"\r\n"))
            self.assertEqual(loop.check_shared(cd.Repo(root)), ["SHARED_FILE_CHANGED three-repositories.svg"])

    def test_each_broken_copy_is_refused_and_writes_nothing(self) -> None:
        without = PICTURE.replace("<desc", "<title").replace("</desc>", "</title>")
        look = REPO.read(self.LOOK)
        cases = {
            "a picture edited here alone": (
                {loop.SHARED_PATH: PICTURE.replace("Stops if", "Goes on if", 1)},
                "SHARED_FILE_CHANGED three-repositories.svg",
            ),
            "a picture removed": ({loop.SHARED_PATH: None}, "SHARED_FILE_MISSING three-repositories.svg"),
            "a picture with no description": (
                {
                    loop.SHARED_PATH: without,
                    loop.DIGEST_PATH: self.RECORD.replace(loop.sha256(PICTURE), loop.sha256(without)),
                },
                "SHARED_FILE_WITHOUT_DESCRIPTION three-repositories.svg",
            ),
            "a look edited here alone": (
                {self.LOOK: look.replace("#", "# ", 1)},
                "SHARED_FILE_CHANGED paper-look.json",
            ),
            "a look removed": ({self.LOOK: None}, "SHARED_FILE_MISSING paper-look.json"),
            "no digest record": ({loop.DIGEST_PATH: None}, f"SHARED_DIGEST_MISSING {loop.DIGEST_PATH}"),
            "a record with one space": (
                {loop.DIGEST_PATH: self.RECORD.replace("  ", " ")},
                f"SHARED_DIGEST_MALFORMED {loop.DIGEST_PATH}",
            ),
            "a short digest": ({loop.DIGEST_PATH: self.RECORD[2:]}, f"SHARED_DIGEST_MALFORMED {loop.DIGEST_PATH}"),
            "another file named": (
                {loop.DIGEST_PATH: self.RECORD.replace("three", "other")},
                f"SHARED_DIGEST_MALFORMED {loop.DIGEST_PATH}",
            ),
            "a file named twice": ({loop.DIGEST_PATH: self.RECORD * 2}, f"SHARED_DIGEST_MALFORMED {loop.DIGEST_PATH}"),
            "the look without its record": (
                {loop.DIGEST_PATH: self.RECORD.splitlines()[0] + "\n"},
                f"SHARED_DIGEST_MALFORMED {loop.DIGEST_PATH}",
            ),
        }
        for name, (files, expected) in cases.items():
            with self.subTest(name):
                self.assertEqual(run(REPO.overlay(files), ["--write"]), (2, [expected], {}))

    def test_the_picture_is_a_passive_svg_that_its_page_shows_under_its_description(self) -> None:
        root = ElementTree.fromstring(PICTURE)
        self.assertEqual(root.tag, "{http://www.w3.org/2000/svg}svg")
        self.assertNotRegex(PICTURE, r"href|url\(|@import|<script|<foreignObject|<image| on[a-z]+=")
        description = root.findtext("{http://www.w3.org/2000/svg}desc")
        page = REPO.read(loop.DOCUMENT)
        self.assertEqual(page.count(f"![{markdown_text(description)}](../{loop.SHARED_PATH})"), 1)
        self.assertNotIn(loop.SHARED_NAME, REPO.read("README.md"))


class ACapabilityIsDrawnOnlyWithItsEvidence(unittest.TestCase):
    CASES = [
        ("an unknown key", lambda s: s.update(extra=1), "SLICE_BAD_SHAPE slice"),
        ("another version", lambda s: s.update(version=2), "SLICE_BAD_VERSION version"),
        ("no capability", lambda s: s.update(capabilities=[]), "SLICE_NOT_LIST capabilities"),
        (
            "a capability listed twice",
            lambda s: s["capabilities"].append(copy.deepcopy(s["capabilities"][0])),
            f"SLICE_BAD_ID capabilities[{len(SLICE['capabilities'])}]",
        ),
        (
            "a title stating a status",
            lambda s: s["capabilities"][0].update(title="the brief, ready"),
            "SLICE_BAD_TEXT capabilities[0].title",
        ),
        (
            "a path ending in a newline",
            lambda s: s["capabilities"][0]["code"].update(path="src/x.rs\n"),
            "DATA_BAD_PATH capabilities[0].code",
        ),
        (
            "a path outside the repository",
            lambda s: s["capabilities"][0]["code"].update(path="../etc/passwd"),
            "DATA_BAD_PATH capabilities[0].code",
        ),
        (
            "an absolute path",
            lambda s: s["capabilities"][0]["test"].update(path="/etc/passwd"),
            "DATA_BAD_PATH capabilities[0].test",
        ),
        (
            "a path with an empty part",
            lambda s: s["capabilities"][0]["test"].update(path="src//x.rs"),
            "DATA_BAD_PATH capabilities[0].test",
        ),
        (
            "a code file that is gone",
            lambda s: s["capabilities"][0]["code"].update(path="src/gone.rs"),
            "EVIDENCE_MISSING_FILE capabilities[0].code:src/gone.rs",
        ),
        (
            "a test that no longer names it",
            lambda s: s["capabilities"][1]["test"].update(symbol="no_such_test_name"),
            "EVIDENCE_MISSING_NAME capabilities[1].test:no_such_test_name",
        ),
        (
            "evidence without a symbol",
            lambda s: s["capabilities"][2]["test"].update(symbol=""),
            "DATA_BAD_SHAPE capabilities[2].test",
        ),
    ]

    def test_the_committed_slice_holds(self) -> None:
        self.assertEqual(loop.validate_slice(SLICE, REPO), [])

    def test_each_broken_copy(self) -> None:
        def edit(change):
            slice_ = copy.deepcopy(SLICE)
            change(slice_)
            return slice_

        for name, change, reason in self.CASES:
            with self.subTest(name):
                self.assertIn(reason, loop.validate_slice(edit(change), REPO))

    def test_a_removed_test_function_is_refused_even_when_its_tool_is_still_named(self) -> None:
        test_path = SLICE["capabilities"][0]["test"]["path"]
        source = REPO.read(test_path)
        gone = source.replace("fn build_codebase_brief_answers_deterministically_over_stdio", "fn another_test")
        self.assertIn("build_codebase_brief", gone)
        code, lines, _ = run(REPO.overlay({test_path: gone}), [])
        self.assertEqual(code, 2)
        name = "fn build_codebase_brief_answers_deterministically_over_stdio"
        places = ("capabilities[0]", "requirements.holds[2]")
        self.assertEqual(lines, [f"EVIDENCE_MISSING_NAME {where}.test:{name}" for where in places])
        for cap in SLICE["capabilities"]:
            self.assertRegex(cap["test"]["symbol"], r"^(fn|def) \w+$")

    def test_a_removed_function_is_refused_by_the_command(self) -> None:
        code_path = SLICE["capabilities"][2]["code"]["path"]
        source = REPO.read(code_path)
        gone = source.replace("fn check_output_outside_repo", "fn renamed_guard")
        code, lines, written = run(REPO.overlay({code_path: gone}), ["--write"])
        self.assertEqual((code, written), (2, {}))
        places = (
            "capabilities[2]",
            "graph.holds[2]",
            "graph.holds[0].also[0]",
            "shared.holds[0]",
            "shared.holds[1]",
        )
        self.assertEqual(
            lines, [f"EVIDENCE_MISSING_NAME {where}.code:fn check_output_outside_repo" for where in places]
        )

    def test_the_page_lists_each_capability_with_its_code_and_test(self) -> None:
        block = loop.block_lines(PICTURE, SLICE)
        for cap in SLICE["capabilities"]:
            evidence = f"[code](../{cap['code']['path']}) · [test](../{cap['test']['path']})"
            self.assertIn(f"| {markdown_text(cap['title'])} | `ready` | {evidence} |", block)

    def test_a_slice_that_is_gone_or_not_json_is_refused_by_name(self) -> None:
        self.assertEqual(run(REPO.overlay({loop.SLICE_PATH: "{"}), []), (2, [f"SOURCE_NOT_JSON {loop.SLICE_PATH}"], {}))
        self.assertEqual(run(REPO.overlay({loop.SLICE_PATH: None}), []), (2, [f"SOURCE_MISSING {loop.SLICE_PATH}"], {}))

    def test_markdown_text_escapes_each_active_character_once_and_flattens_line_breaks(self) -> None:
        self.assertEqual(markdown_text("a|b"), "a\\|b")
        self.assertEqual(markdown_text("\\|`*_~[]<>&$#"), "\\\\\\|\\`\\*\\_\\~\\[\\]\\<\\>\\&\\$\\#")
        self.assertEqual(markdown_text("a\r\nb\nc\rd\u2028e\u2029f"), "a b c d e f")


if __name__ == "__main__":
    unittest.main()

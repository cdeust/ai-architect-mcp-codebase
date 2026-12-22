"""Tests for scripts/codebase_diagrams.py: the shared picture and the README block of this repository.

They hold the README block to its sources (a hand edit is refused), the copy of
architect-os's picture to its recorded digest (a copy edited here is refused),
and each capability to the code and the test it names. Standard library only.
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
PICTURE = REPO.read(cd.SHARED_PATH)
SLICE = json.loads(REPO.read(cd.SLICE_PATH))


def run(repo: cd.Repo, argv: list[str]) -> tuple[int, list[str], dict[str, str]]:
    lines: list[str] = []
    written: dict[str, str] = {}
    code = cd.main(argv, repo, written.__setitem__, lines.append)
    return code, lines, written


class TheReadmeFollowsItsSources(unittest.TestCase):
    def test_the_check_passes_on_the_committed_tree(self) -> None:
        self.assertEqual(run(REPO, []), (0, [], {}))

    def test_write_rewrites_the_readme_and_nothing_else(self) -> None:
        self.assertEqual(run(REPO, ["--write"]), (0, [], {cd.README_PATH: REPO.read(cd.README_PATH)}))

    def test_a_hand_edited_readme_block_is_stale(self) -> None:
        readme = REPO.read(cd.README_PATH)
        edited = readme.replace("| `ready` |", "| `gap` |", 1)
        self.assertNotEqual(edited, readme)
        code, lines, _ = run(REPO.overlay({cd.README_PATH: edited}), [])
        self.assertEqual((code, lines), (1, [f"VIEW_STALE {cd.README_PATH}: run `python3 scripts/codebase_diagrams.py --write`"]))

    def test_a_readme_without_its_block_is_refused(self) -> None:
        readme = REPO.read(cd.README_PATH)
        for broken in (readme.replace(cd.END, ""), readme.replace(cd.BEGIN, ""), readme + cd.BEGIN + cd.END, None):
            code, lines, written = run(REPO.overlay({cd.README_PATH: broken}), ["--write"])
            self.assertEqual((code, written), (2, {}))
            self.assertEqual(lines, ["README_BLOCK_MISSING README.md needs exactly one codebase-loop block"])

    def test_an_unknown_argument_is_refused(self) -> None:
        self.assertEqual(run(REPO, ["--check"])[:2], (2, ["USAGE: python3 scripts/codebase_diagrams.py [--write]"]))
        self.assertEqual(run(REPO, ["--write", "--write"])[0], 2)


class TheSharedPictureKeepsItsDigest(unittest.TestCase):
    RECORD = REPO.read(cd.DIGEST_PATH)

    def test_the_record_is_the_format_shasum_reads(self) -> None:
        self.assertEqual(self.RECORD, f"{cd.sha256(PICTURE)}  three-repositories.svg\n")
        self.assertEqual(cd.sha256("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")

    def test_a_digest_is_of_the_bytes_as_committed(self) -> None:
        # A checkout that turned LF into CRLF changes the bytes: refused, as `shasum -c` refuses it.
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "docs/diagrams").mkdir(parents=True)
            (root / cd.DIGEST_PATH).write_bytes((cd.ROOT / cd.DIGEST_PATH).read_bytes())
            (root / cd.SHARED_PATH).write_bytes((cd.ROOT / cd.SHARED_PATH).read_bytes().replace(b"\n", b"\r\n"))
            self.assertEqual(cd.check_shared(cd.Repo(root)), ["SHARED_FILE_CHANGED three-repositories.svg"])

    def test_each_broken_copy_is_refused_and_writes_nothing(self) -> None:
        without = PICTURE.replace("<desc", "<title").replace("</desc>", "</title>")
        cases = {
            "a picture edited here alone": ({cd.SHARED_PATH: PICTURE.replace("Stops if", "Goes on if", 1)}, "SHARED_FILE_CHANGED three-repositories.svg"),
            "a picture removed": ({cd.SHARED_PATH: None}, "SHARED_FILE_MISSING three-repositories.svg"),
            "a picture with no description": (
                {cd.SHARED_PATH: without, cd.DIGEST_PATH: f"{cd.sha256(without)}  three-repositories.svg\n"},
                "SHARED_FILE_WITHOUT_DESCRIPTION three-repositories.svg",
            ),
            "no digest record": ({cd.DIGEST_PATH: None}, f"SHARED_DIGEST_MISSING {cd.DIGEST_PATH}"),
            "a record with one space": ({cd.DIGEST_PATH: self.RECORD.replace("  ", " ")}, f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"),
            "a short digest": ({cd.DIGEST_PATH: self.RECORD[2:]}, f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"),
            "another file named": ({cd.DIGEST_PATH: self.RECORD.replace("three", "other")}, f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"),
            "a second file named": ({cd.DIGEST_PATH: self.RECORD * 2}, f"SHARED_DIGEST_MALFORMED {cd.DIGEST_PATH}"),
        }
        for name, (files, expected) in cases.items():
            with self.subTest(name):
                self.assertEqual(run(REPO.overlay(files), ["--write"]), (2, [expected], {}))

    def test_the_picture_is_a_passive_svg_the_readme_shows_under_its_description(self) -> None:
        root = ElementTree.fromstring(PICTURE)
        self.assertEqual(root.tag, "{http://www.w3.org/2000/svg}svg")
        self.assertNotRegex(PICTURE, r"href|url\(|@import|<script|<foreignObject|<image| on[a-z]+=")
        description = root.findtext("{http://www.w3.org/2000/svg}desc")
        readme = REPO.read(cd.README_PATH)
        self.assertEqual(readme.count(f"![{cd.markdown_text(description)}]({cd.SHARED_PATH})"), 1)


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
        block = cd.render_block(PICTURE, SLICE)
        for cap in SLICE["capabilities"]:
            self.assertIn(f"| `ready` | [code]({cap['code']['path']}) · [test]({cap['test']['path']}) |", block)

    def test_a_slice_that_is_gone_or_not_json_is_refused_by_name(self) -> None:
        self.assertEqual(run(REPO.overlay({cd.SLICE_PATH: "{"}), []), (2, [f"SOURCE_NOT_JSON {cd.SLICE_PATH}"], {}))
        self.assertEqual(run(REPO.overlay({cd.SLICE_PATH: None}), []), (2, [f"SOURCE_MISSING {cd.SLICE_PATH}"], {}))

    def test_markdown_text_escapes_each_active_character_once_and_flattens_line_breaks(self) -> None:
        self.assertEqual(cd.markdown_text("a|b"), "a\\|b")
        self.assertEqual(cd.markdown_text("\\|`*_~[]<>&$#"), "\\\\\\|\\`\\*\\_\\~\\[\\]\\<\\>\\&\\$\\#")
        self.assertEqual(cd.markdown_text("a\r\nb\nc\rd\u2028e\u2029f"), "a b c d e f")


if __name__ == "__main__":
    unittest.main()

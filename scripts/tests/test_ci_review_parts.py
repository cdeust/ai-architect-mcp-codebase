"""A diff of any size is divided into parts, and nothing of it is left out (ADR-0065)."""

from pathlib import Path
from types import SimpleNamespace
import importlib.util
import json
import re
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
HUNK = re.compile(rb"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def load():
    spec = importlib.util.spec_from_file_location("parts", ROOT / "scripts/ci_review_parts.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def section(path, *hunks):
    return b"diff --git a/%s b/%s\n--- a/%s\n+++ b/%s\n" % ((path.encode(),) * 4) + b"".join(hunks)


def numbered(piece):
    """Every changed or kept line of a piece, with its numbers on both sides, as a reader of the diff counts them."""
    found, old, new = [], 0, 0
    for line in piece.splitlines(keepends=True):
        hunk = HUNK.match(line)
        if hunk:
            old = int(hunk[1]) + (hunk[2] == b"0")
            new = int(hunk[3]) + (hunk[4] == b"0")
        elif old or new:
            if line[:1] in b" -+":
                found.append((line, old if line[:1] in b" -" else None, new if line[:1] in b" +" else None))
                old += line[:1] in b" -"
                new += line[:1] in b" +"
    return found


class PartsTests(unittest.TestCase):
    def setUp(self):
        self.ns = load()

    def test_twelve_hundred_files_are_each_in_one_part(self):
        body = b"@@ -0,0 +1,40 @@\n" + b"+0123456789012345678901234567890123456789\n" * 40
        files = [(f"src/f{number:04d}.rs", section(f"src/f{number:04d}.rs", body)) for number in range(1200)]
        parts = self.ns.parts_of(files)
        self.assertGreater(len(parts), 1)
        self.assertEqual([piece for part in parts for piece in part], files)
        for part in parts:
            self.assertLessEqual(sum(len(piece) for _, piece in part), self.ns.PART_BYTES)

    def test_a_file_larger_than_a_part_goes_on_with_its_own_line_numbers(self):
        first = b"@@ -1,3 +1,30001 @@ fn a()\n one\n" + b"".join(b"+new line %06d of the first hunk\n" % n for n in range(30_000))
        first += b"-two\n three\n"
        second = b"@@ -90,2 +30088,30001 @@ fn b()\n kept\n" + b"".join(b"+other line %06d of the second\n" % n for n in range(30_000))
        second += b"-gone\n\\ No newline at end of file\n"
        whole = section("big.rs", first, second)
        parts = self.ns.parts_of([("big.rs", whole)])
        self.assertGreater(len(parts), 2)
        pieces = [piece for part in parts for _, piece in part]
        self.assertEqual([line for piece in pieces for line in numbered(piece)], numbered(whole))
        for piece in pieces:
            self.assertTrue(piece.startswith(b"diff --git a/big.rs b/big.rs\n--- a/big.rs\n+++ b/big.rs\n@@ "))
            self.assertFalse(re.search(rb"^@@[^\n]*\n\\", piece, re.M), "the mark of a line stays with it")
        self.assertEqual(b"".join(pieces).count(b"\\ No newline at end of file\n"), 1)

    def test_a_diff_without_a_last_line_feed_loses_nothing(self):
        whole = section("a.txt", b"@@ -0,0 +1,3 @@\n+one\n+two\n+three")
        pieces = self.ns.pieces(whole, 10)
        self.assertGreater(len(pieces), 1)
        self.assertEqual([line for piece in pieces for line in numbered(piece)], numbered(whole))

    def test_past_the_jobs_of_a_matrix_a_part_holds_more_and_the_diff_stays_whole(self):
        self.ns.PART_BYTES = 200
        files = [(f"f{number}", section(f"f{number}", b"@@ -0,0 +1 @@\n+x\n")) for number in range(1000)]
        parts = self.ns.parts_of(files)
        # source: https://docs.github.com/en/actions/reference/limits, 256 jobs for a matrix.
        self.assertLessEqual(len(parts), 256)
        self.assertEqual([piece for part in parts for piece in part], files)

    def test_there_is_always_one_part(self):
        self.assertEqual(self.ns.parts_of([]), [[]])

    def test_an_earlier_blocker_goes_to_the_part_of_its_file_and_an_orphan_to_the_first(self):
        parts = [[("a", b"1"), ("b", b"2")], [("b", b"3"), ("c", b"4")]]
        earlier = [{"id": n, "file": file} for n, file in enumerate(["c", "b", "elsewhere"], 1)]
        self.ns.share(earlier, parts)
        self.assertEqual([one["part"] for one in earlier], [2, 1, 1])


class TakeTests(unittest.TestCase):
    def test_a_session_is_given_its_part_and_no_other(self):
        ns = load()
        ns.PART_BYTES = 60
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            files = [(name, section(name, b"@@ -0,0 +1 @@\n+x\n")) for name in ("a", "b")]
            last = SimpleNamespace(since="", before=SimpleNamespace(blockers=[{"id": 1, "file": "b"}]))
            self.assertEqual(ns.write(files, {"a": "a", "b": "b"}, last, out), 2)
            for part in ("0", "3", "../1", ""):
                with self.subTest(part=part), self.assertRaises(SystemExit):
                    ns.take(out, part)
            ns.take(out, "2")
            self.assertEqual(sorted(file.name for file in out.iterdir()), ["earlier.json", "part.diff", "part.txt"])
            self.assertEqual((out / "part.txt").read_text(), "b\n")
            self.assertEqual(json.loads((out / "earlier.json").read_text()), [{"id": 1, "file": "b", "part": 2}])
            opening, rest = (out / "part.diff").read_bytes().split(b"\n", 1)
            self.assertIn(b"PART 2 OF 2 of the diff of the pull request", opening)
            self.assertEqual(rest, files[1][1])


if __name__ == "__main__":
    unittest.main()

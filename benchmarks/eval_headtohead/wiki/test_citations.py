"""Issue #197. Synthetic sources and occurrences only."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import citations


def sha(data):
    return hashlib.sha256(data).hexdigest()


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        self.root = self.work / "export"
        (self.root / "src").mkdir(parents=True)
        self.source = self.root / "src/lib.rs"
        self.source.write_bytes(b"// example\nfn hello() {}\nhello();\n")
        self.asset = self.root / "asset"
        self.asset.write_bytes(b"\xff")
        self.pin = citations.snapshot(self.root)[0]
        self.symbol = {"line": 2, "column": 4, "symbol": "hello"}
        self.index = {"corpus_sha256": self.pin, "files": {"asset": [], "src/lib.rs": [self.symbol]}}
        self.hit = {"file": "src/lib.rs", "line": 2}

    def evaluate(self, items):
        reference = json.dumps(self.index).encode()
        return citations.score(self.root, reference, sha(reference), items)

    def test_hash_covers_raw_bytes_in_sorted_path_order(self):
        # Independent framing for the 64-bit #64 format, including a binary asset.
        data = self.source.read_bytes()
        expected = sha(b"asset\0\x01" + bytes(8) + b"\xffsrc/lib.rs\0"
                       + bytes([len(data)]) + bytes(8) + data)
        self.assertEqual(self.pin, expected)

    def test_binary_drift_invalidates_results_even_with_no_citations(self):
        self.asset.write_bytes(b"\xfe")
        with self.assertRaisesRegex(ValueError, "corpus digest"):
            self.evaluate([])

    def test_missing_reference_file_is_fatal(self):
        del self.index["files"]["asset"]
        with self.assertRaisesRegex(ValueError, "file set"):
            self.evaluate([self.hit])

    def test_no_following_directory_or_file_links(self):
        link = self.root / "link"
        for destination in (self.source, self.root):
            with self.subTest(destination=destination):
                link.symlink_to(destination, target_is_directory=destination.is_dir())
                with self.assertRaisesRegex(ValueError, "link"):
                    citations.snapshot(self.root)
                link.unlink()

    def test_reference_is_pinned_before_interpretation(self):
        reference = json.dumps(self.index).encode()
        with self.assertRaisesRegex(ValueError, "reference digest"):
            citations.score(self.root, reference + b" ", sha(reference), [self.hit])
        with self.assertRaisesRegex(ValueError, "duplicate JSON key"):
            invalid = b'{"files": {}, "files": {}}'
            citations.score(self.root, invalid, sha(invalid), [])

    def test_stale_reference_or_invalid_coordinate_aborts_instead_of_counting_loss(self):
        for key, value in (("column", 3), ("symbol", "bye"), ("line", True), ("line", 0)):
            with self.subTest(key=key):
                self.index["files"]["src/lib.rs"] = [{**self.symbol, key: value}]
                with self.assertRaisesRegex(ValueError, "source bytes"):
                    self.evaluate([self.hit])

    def test_duplicates_count_and_a_call_site_is_not_a_definition(self):
        report = self.evaluate([self.hit, {**self.hit, "line": 3}, self.hit,
                                {**self.hit, "symbol": "bye"}, {**self.hit, "file": "lib.rs"},
                                {**self.hit, "symbol": "hello"}])
        self.assertEqual((report["sound"], report["total"], report["citation_soundness"]), (3, 6, 0.5))
        self.assertEqual([(loss["occurrence"], loss["reason"]) for loss in report["losses"]],
                         [(2, "no_symbol_at_line"), (4, "wrong_symbol"), (5, "unknown_file")])

    def test_invalid_occurrences_remain_in_denominator(self):
        items = [None, "bad", {**self.hit, "line": True}, {**self.hit, "line": 0},
                 {**self.hit, "symbol": ""}, {**self.hit, "unexpected": 1}]
        items.extend({**self.hit, "file": name} for name in
                     ("../x", "C:x", "\\x", "/x", "./x", "a//b", "a\0b"))
        report = self.evaluate(items)
        self.assertEqual(report["total"], len(items))
        self.assertEqual(report["citation_soundness"], 0)
        self.assertEqual([x["reason"] for x in report["losses"]], ["invalid_citation"] * len(items))

    def test_repeated_cli_output_is_byte_identical_and_empty_is_explicit(self):
        reference = self.work / "index.json"
        reference.write_text(json.dumps(self.index))
        items = self.work / "citations.json"
        items.write_text(json.dumps({"corpus_sha256": self.pin, "citations": []}))
        cmd = [sys.executable, "-B", str(Path(citations.__file__)), "score", str(self.root),
               str(reference), sha(reference.read_bytes()), str(items)]
        first = subprocess.check_output(cmd)
        self.assertEqual(first, subprocess.check_output(cmd))
        report = json.loads(first)
        self.assertEqual(report["corpus_sha256"], self.pin)
        self.assertIsNone(report["citation_soundness"])
        self.assertEqual(report["reason"], "no_citations")
        self.assertEqual(report["citations_sha256"], sha(items.read_bytes()))
        items.write_text(json.dumps({"corpus_sha256": sha(b"stale"), "citations": []}))
        failure = subprocess.run(cmd, capture_output=True)
        self.assertNotEqual(failure.returncode, 0)
        self.assertFalse(failure.stdout)
        self.assertIn(b"different corpus", failure.stderr)


if __name__ == "__main__":
    unittest.main()

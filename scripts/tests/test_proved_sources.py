"""scripts/proved_sources.py: the server's loops are the proved text (ADR-0062)."""

import contextlib
import importlib.util
import io
from pathlib import Path
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]

PROVED = """//! Whether a row counts.

#![targets("x86_64-linux")]

/// The first row.
#[derive(Clone, Copy)]
#[total]
pub fn first(rows: &[bool], other: bool) -> bool
    requires { rows.now ≢ [] }
    ensures { result ≡ specs.first rows.now other }
{
    // requires { care }
    rows[0]
}
"""

COPY = """//! Whether a row counts.

/// The first row.
#[derive(Clone, Copy)]
pub fn first(rows: &[bool], other: bool) -> bool {
    // requires { care }
    rows[0]
}
"""


def load():
    path = ROOT / "scripts/proved_sources.py"
    spec = importlib.util.spec_from_file_location("proved_sources", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class ProvedSourcesTests(unittest.TestCase):
    def setUp(self):
        self.module = load()

    def test_a_copy_is_the_proved_text_less_what_the_prover_reads(self):
        self.assertEqual(self.module.server_copy(PROVED), COPY)

    def test_each_line_of_a_copy_is_one_that_was_proved(self):
        for proved, copy in self.module.COPIES.items():
            lines = iter((ROOT / proved).read_text().splitlines())
            for line in (ROOT / copy).read_text().splitlines():
                # `in` moves on in the proved text, so that the order counts as well.
                self.assertIn(line.removesuffix(" {") if line.startswith("pub fn") else line, lines)

    def test_every_proved_loop_has_its_copy_in_the_server(self):
        looping = {path.parts[-3] for path in (ROOT / "rattle").glob("*/proofs/Invariants.antt")}
        # The loops of the printing run in the programs alone.
        copied = {Path(proved).parts[1] for proved in self.module.COPIES}
        self.assertEqual(copied, looping - {"decision_table"})

    def run_main(self, root, *arguments):
        errors = io.StringIO()
        with (
            mock.patch.object(self.module, "ROOT", root),
            mock.patch.object(self.module, "COPIES", {"loop.rt": "server/loop.rs"}),
            contextlib.redirect_stderr(errors),
        ):
            return self.module.main(list(arguments)), errors.getvalue()

    def test_a_copy_that_differs_or_is_not_there_is_refused_until_it_is_written(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "loop.rt").write_text(PROVED, encoding="utf-8")
            status, errors = self.run_main(root, "--check")
            self.assertEqual(status, 1)
            self.assertIn("server/loop.rs is not the text of loop.rt", errors)
            self.assertEqual(self.run_main(root, "--write"), (0, ""))
            self.assertEqual(self.run_main(root, "--check"), (0, ""))
            (root / "server/loop.rs").write_text(COPY + "// more\n", encoding="utf-8")
            self.assertEqual(self.run_main(root, "--check")[0], 1)

    def test_any_other_call_says_how_to_use_it(self):
        status, errors = self.run_main(ROOT)
        self.assertEqual(status, 2)
        self.assertIn("--check | --write", errors)

    def test_the_copies_of_this_repository_are_current(self):
        self.assertEqual(self.module.main(["--check"]), 0)


if __name__ == "__main__":
    unittest.main()

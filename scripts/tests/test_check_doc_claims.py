"""Tests for scripts/check_doc_claims.py — the claim-comparison half (AP #160, #161).

unittest-style to match the sibling gate's suite, which CI runs with plain
`python3 -m unittest`.

Every arm the gate can take is exercised, including the ones whose whole
observable effect is a message: a gate that detects drift but cannot say
which claim drifted sends a maintainer back to the diff to guess.
"""

from __future__ import annotations

import contextlib
import io
import re
import sys
import unittest
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory

# This directory, so the shared fixtures import from any working directory:
# CI invokes the suite as `python3 -m unittest scripts/tests/<file>.py` from
# the repo root, which puts the root on the path but not this package-less dir.
sys.path.insert(0, str(Path(__file__).resolve().parent))

from doc_claim_fixtures import (  # noqa: E402  (import follows the path fix)
    FAKE_FULL,
    FAKE_ROWS,
    badges_with,
    complete_pages,
    fake_manifests,
    fake_src,
    llvm_cov_json,
    load,
    write_pages,
)

gate = load("check_doc_claims")


class AdvertisedCoverage(unittest.TestCase):
    def test_finds_both_the_badge_url_and_the_alt_text(self):
        found = gate.advertised_coverage(badges_with("81.59", "81.59"))
        self.assertEqual(
            sorted(found), [("badge URL", 81.59), ("badge alt text", 81.59)]
        )

    def test_finds_nothing_when_the_badge_is_absent(self):
        self.assertEqual(gate.advertised_coverage("# Page\n\nno badges here\n"), [])

    def test_accepts_an_integer_percentage(self):
        self.assertEqual(
            gate.advertised_coverage(badges_with("82", "82")),
            [("badge URL", 82.0), ("badge alt text", 82.0)],
        )


class CheckCoverage(unittest.TestCase):
    def test_passes_when_the_badge_floors_the_measurement(self):
        # The real shape: CI measured 81.56%, the badge reads 81%.
        self.assertEqual(gate.check_coverage(badges_with("81", "81"), 81.56), [])

    def test_passes_at_the_bottom_of_the_badge_bucket(self):
        self.assertEqual(gate.check_coverage(badges_with("81", "81"), 81.00), [])

    def test_fails_when_the_badge_overstates_at_all(self):
        # One hundredth of a point over is still a claim the project does not
        # meet — overstatement has no tolerance band by design. This is the
        # arm that catches coverage slipping out of the badge's bucket.
        failures = gate.check_coverage(badges_with("82", "82"), 81.99)
        self.assertEqual(len(failures), 2)
        self.assertTrue(all(f.startswith("OVERSTATED") for f in failures))
        self.assertIn("82.00", failures[0])
        self.assertIn("81.99", failures[0])

    def test_fails_when_the_badge_understates_beyond_tolerance(self):
        # Coverage climbed a full point past the badge: bump it.
        failures = gate.check_coverage(badges_with("80", "80"), 81.01)
        self.assertEqual(len(failures), 2)
        self.assertTrue(all(f.startswith("UNDERSTATED") for f in failures))

    def test_tolerance_boundary_is_inclusive(self):
        # Exactly COVERAGE_TOLERANCE_PP below passes; a hundredth more fails.
        # Pins the comparison as `>` rather than `>=`, which no other test sees.
        self.assertEqual(gate.check_coverage(badges_with("81", "81"), 82.00), [])
        self.assertNotEqual(gate.check_coverage(badges_with("81", "81"), 82.01), [])

    def test_fails_when_the_badge_carries_decimals(self):
        # The brittleness guard. An exact badge is correct for one commit and
        # OVERSTATED by the next hundredth-point dip.
        failures = gate.check_coverage(badges_with("81.56", "81.56"), 81.56)
        self.assertEqual(len(failures), 2)
        self.assertTrue(all(f.startswith("NOT_ROUND") for f in failures))
        # The message names the value that would be accepted.
        self.assertIn("81%", failures[0])

    def test_decimal_badge_fails_even_when_it_understates(self):
        # The whole-percent rule is not a proxy for overstatement — an
        # understating decimal badge is rejected too, or the rule has a hole.
        failures = gate.check_coverage(badges_with("81.10", "81.10"), 81.56)
        self.assertTrue(all(f.startswith("NOT_ROUND") for f in failures))

    def test_fails_when_the_badge_is_missing_entirely(self):
        failures = gate.check_coverage("# Page\n", 81.56)
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("MISSING_CLAIM"))

    def test_fails_when_url_and_alt_text_disagree(self):
        # The accessibility arm: a screen-reader user must not be told a
        # different number than a sighted one.
        failures = gate.check_coverage(badges_with("81", "90"), 81.56)
        self.assertTrue(any(f.startswith("INCONSISTENT") for f in failures))
        self.assertTrue(any(f.startswith("OVERSTATED") for f in failures))


class MainExitCodes(unittest.TestCase):
    def _run(self, badge: str, percent: float, extra: list[str] | None = None) -> int:
        with TemporaryDirectory() as d:
            root = Path(d)
            src = fake_src(root)
            fake_manifests(root)
            cov = root / "coverage.json"
            cov.write_text(llvm_cov_json(percent))
            write_pages(root, complete_pages(coverage=badge))
            return gate.main(
                [
                    "--coverage-json",
                    str(cov),
                    "--src",
                    str(src),
                ]
                + (extra or [])
            )

    def test_exit_0_when_consistent(self):
        self.assertEqual(self._run("81", 81.56), 0)

    def test_a_run_that_passes_says_what_it_measured(self):
        # The badge is whole, so only the log tells that a measure is about to leave its percent.
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(self._run("81", 81.02), 0)
            self.assertEqual(gate.main([]), 0)
        self.assertEqual(out.getvalue().count("81.02% of lines"), 1)

    def test_exit_1_on_drift(self):
        self.assertEqual(self._run("95", 81.56), 1)

    def test_exit_2_when_the_report_is_unreadable(self):
        with TemporaryDirectory() as d:
            missing = Path(d) / "nope.json"
            self.assertEqual(gate.main(["--coverage-json", str(missing)]), 2)

    def test_exit_2_when_a_document_is_unreadable(self):
        for gone in ("README.md", "docs/tools.md", "docs/development.md", "docs/architecture.md"):
            with self.subTest(gone=gone), TemporaryDirectory() as d:
                root = Path(d)
                src = fake_src(root)
                fake_manifests(root)
                write_pages(root, complete_pages())
                self.assertEqual(gate.main(["--src", str(src)]), 0)
                (root / gone).unlink()
                self.assertEqual(gate.main(["--src", str(src)]), 2)

    def test_a_claim_that_moves_to_another_page_is_missing_from_its_own(self):
        # Each fact lives in one page: the gate names the page that lost it.
        with TemporaryDirectory() as d:
            root = Path(d)
            src = fake_src(root)
            fake_manifests(root)
            pages = complete_pages()
            pages["README.md"], pages["docs/tools.md"] = pages["docs/tools.md"], pages["README.md"]
            write_pages(root, pages)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(gate.main(["--src", str(src)]), 1)
        for page, label in (("README.md", "language count"), ("docs/tools.md", "tool count"), ("docs/tools.md", "MCP tool list")):
            self.assertIn(f"MISSING_CLAIM: {page} advertises no {label}.", out.getvalue())

    def test_print_coverage_exits_0_without_checking_the_documents(self):
        # --print-coverage feeds the run summary and must not fail the job, even
        # when the badge is wildly wrong: the gate step is what fails.
        self.assertEqual(self._run("10", 81.56, ["--print-coverage"]), 0)


class CheckExact(unittest.TestCase):
    CLAIM = gate.EXACT_CLAIMS[0]

    def test_passes_when_every_site_matches(self):
        self.assertEqual(gate.check_exact(complete_pages()[self.CLAIM.document], self.CLAIM, 4), [])

    def test_reports_drift_naming_both_numbers_and_the_source(self):
        failures = gate.check_exact(complete_pages(tools=4)[self.CLAIM.document], self.CLAIM, 26)
        self.assertTrue(failures)
        self.assertTrue(all(f.startswith("DRIFTED") for f in failures))
        self.assertIn("4", failures[0])
        self.assertIn("26", failures[0])
        self.assertIn("tool_profile.rs", failures[0])

    def test_reports_a_missing_claim_rather_than_passing_silently(self):
        # Deleting the badge must not be a way to make the gate green.
        failures = gate.check_exact("# Page\n", self.CLAIM, 26)
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("MISSING_CLAIM"))

    def test_reports_sites_that_disagree_with_each_other(self):
        page = complete_pages(tools=4)[self.CLAIM.document].replace("#4-mcp-tools", "#9-mcp-tools")
        failures = gate.check_exact(page, self.CLAIM, 4)
        self.assertTrue(any(f.startswith("INCONSISTENT") for f in failures))


def development(**said: str) -> str:
    return complete_pages(**said)["docs/development.md"]


class CheckTests(unittest.TestCase):
    def test_passes_when_the_badge_floors_the_suite(self):
        self.assertEqual(gate.check_tests(development(tests="1000"), 1035), [])

    def test_fails_when_the_badge_overstates_the_suite(self):
        failures = gate.check_tests(development(tests="1100"), 1035)
        self.assertTrue(failures)
        self.assertTrue(all(f.startswith("OVERSTATED") for f in failures))
        self.assertIn("1035", failures[0])

    def test_fails_when_the_badge_is_a_full_bucket_stale(self):
        failures = gate.check_tests(development(tests="900"), 1035)
        self.assertTrue(all(f.startswith("UNDERSTATED") for f in failures))
        self.assertIn("1000+", failures[0])

    def test_bucket_boundary_is_exclusive_at_the_top(self):
        # Exactly one bucket stale fails; one test short of it passes. Pins the
        # comparison as `>=`, which no other test distinguishes.
        self.assertNotEqual(gate.check_tests(development(tests="1000"), 1100), [])
        self.assertEqual(gate.check_tests(development(tests="1000"), 1099), [])

    def test_fails_when_the_badge_is_not_a_round_bucket(self):
        # An exact count is correct for one commit and puts the page in the
        # diff of every PR that adds a test.
        failures = gate.check_tests(development(tests="1035"), 1035)
        self.assertTrue(all(f.startswith("NOT_ROUND") for f in failures))
        self.assertIn("1000+", failures[0])

    def test_reports_a_missing_claim(self):
        failures = gate.check_tests("# Page\n", 1035)
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("MISSING_CLAIM"))

    def test_reports_sites_that_disagree_with_each_other(self):
        page = development(tests="1000").replace('alt="1000+ tests"', 'alt="900+ tests"')
        failures = gate.check_tests(page, 1035)
        self.assertTrue(any(f.startswith("INCONSISTENT") for f in failures))


class CheckLayout(unittest.TestCase):
    def _repo(self, tree: str) -> tuple[Path, str]:
        d = TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root = Path(d.name)
        fake_src(root)
        fake_manifests(root)
        (root / "scripts").mkdir()
        (root / "scripts" / "check_doc_claims.py").touch()
        return root, complete_pages(layout=tree)["docs/architecture.md"]

    def test_passes_when_every_path_exists(self):
        root, page = self._repo(
            "ai-architect-mcp-codebase/\n"
            "├── src/\n"
            "│   ├── tool_profile.rs\n"
            "│   └── parser/\n"
            "└── scripts/"
        )
        self.assertEqual(gate.check_layout(page, root), [])

    def test_resolves_nested_entries_through_their_parent_directory(self):
        # The bug this whole check exists for: `src/graph_store.rs` shown as a
        # file long after it became `src/graph_store/`. Depth must come from
        # the tree glyphs, or a nested name is checked at the repo root and
        # wrongly reported missing.
        root, page = self._repo(
            "ai-architect-mcp-codebase/\n├── src/\n│   ├── parser/\n│   │   ├── language.rs"
        )
        self.assertEqual(gate.check_layout(page, root), [])

    def test_reports_a_path_the_repository_does_not_have(self):
        root, page = self._repo(
            "ai-architect-mcp-codebase/\n├── src/\n│   ├── graph_store.rs"
        )
        failures = gate.check_layout(page, root)
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("STALE_LAYOUT"))
        self.assertIn("src/graph_store.rs", failures[0])
        self.assertIn("line 3", failures[0])

    def test_checks_every_sibling_on_a_shared_line(self):
        # Siblings are written `a.rs · b.rs` to keep the tree readable; a
        # checker that reads only the first would miss the rest.
        root, page = self._repo(
            "ai-architect-mcp-codebase/\n├── src/\n│   ├── tool_profile.rs · gone.rs"
        )
        failures = gate.check_layout(page, root)
        self.assertEqual(len(failures), 1)
        self.assertIn("src/gone.rs", failures[0])

    def test_reports_a_missing_layout_section(self):
        root = Path(".")
        failures = gate.check_layout("# Page\n", root)
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("MISSING_CLAIM"))


class CheckToolInventory(unittest.TestCase):
    def _src(self, full: tuple[str, ...] = FAKE_FULL) -> Path:
        d = TemporaryDirectory()
        self.addCleanup(d.cleanup)
        return fake_src(Path(d.name), full=full)

    def _page(self, listed: tuple[str, ...] = FAKE_FULL) -> str:
        return complete_pages(tool_list=listed)["docs/tools.md"]

    def test_passes_when_the_list_names_every_registered_tool(self):
        self.assertEqual(gate.check_tool_inventory(self._page(), self._src()), [])

    def test_reports_a_registered_tool_the_page_never_documents(self):
        # The count-only hole: renaming the heading to 26 would satisfy a
        # counter while `index_status` stayed undocumented.
        page = self._page(("health_check", "get_symbol"))
        failures = gate.check_tool_inventory(page, self._src())
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("UNDOCUMENTED_TOOL"))
        self.assertIn("index_status", failures[0])
        self.assertIn("ingest_traces", failures[0])

    def test_reports_a_documented_tool_the_server_does_not_register(self):
        page = self._page(FAKE_FULL + ("removed_tool",))
        failures = gate.check_tool_inventory(page, self._src())
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("PHANTOM_TOOL"))
        self.assertIn("removed_tool", failures[0])

    def test_reads_its_own_fence_and_not_a_later_one(self):
        # Regression: a dot-all wildcard between the heading and the fence
        # swallowed this block and captured the fence of the next section
        # instead, reporting every tool as undocumented.
        page = self._page()
        self.assertIn("not_a_tool", page)
        self.assertEqual(gate.check_tool_inventory(page, self._src()), [])

    def test_reports_a_missing_tool_section(self):
        failures = gate.check_tool_inventory("# Page\n", self._src())
        self.assertEqual(len(failures), 1)
        self.assertTrue(failures[0].startswith("MISSING_CLAIM"))


class CheckToolTables(unittest.TestCase):
    """The list of the tools can be whole while a table under it or over it is not."""

    def _failures(self, **changed) -> list[str]:
        with TemporaryDirectory() as d:
            return gate.check_tool_tables(complete_pages(**changed)["docs/tools.md"], fake_src(Path(d)))

    def test_passes_when_each_table_names_the_registered_tools(self):
        self.assertEqual(self._failures(), [])

    def test_reports_a_row_that_is_gone_twice_or_of_no_tool(self):
        for rows in (FAKE_ROWS[:2], (*FAKE_ROWS, FAKE_ROWS[2]), (*FAKE_ROWS, ("`removed_tool`", " "))):
            with self.subTest(rows=rows):
                [failure] = self._failures(tool_rows=rows)
                self.assertTrue(failure.startswith("TOOL_TABLE: the tool table of docs/tools.md"), failure)

    def test_reports_a_mark_of_the_short_profile_that_is_wrong(self):
        for rows in ((("`health_check`", " "), *FAKE_ROWS[1:]), (*FAKE_ROWS[:2], (FAKE_ROWS[2][0], " yes "))):
            with self.subTest(rows=rows):
                [failure] = self._failures(tool_rows=rows)
                self.assertTrue(failure.startswith("TOOL_TABLE: the Core column of docs/tools.md"), failure)

    def test_reports_a_core_row_that_names_other_tools(self):
        for names in (("health_check",), ("health_check", "index_status")):
            with self.subTest(names=names):
                [failure] = self._failures(core_row=names)
                self.assertTrue(failure.startswith("TOOL_TABLE: the `core` row of docs/tools.md"), failure)

    def test_reports_a_table_that_is_gone(self):
        with TemporaryDirectory() as d:
            for page in ("# Page\n", complete_pages()["docs/tools.md"].replace("| Tool | Core |", "| Name | Core |")):
                [failure] = gate.check_tool_tables(page, fake_src(Path(d)))
                self.assertTrue(failure.startswith("MISSING_CLAIM"), failure)

    def test_the_number_of_the_core_row_is_compared(self):
        [claim] = [each for each in gate.EXACT_CLAIMS if each.label == "core-profile tool count"]
        page = complete_pages()["docs/tools.md"].replace("| `core` | 2: ", "| `core` | 3: ")
        self.assertIn("profile table claims a core-profile tool count of 3", gate.check_exact(page, claim, 2)[0])


class EachSiteOfAClaim(unittest.TestCase):
    """A number that the gate looks for and does not see is a number that nobody compares."""

    ROOT = Path(__file__).resolve().parents[2]

    def test_each_one_is_found_in_the_page_as_it_is(self):
        for claim in gate.EXACT_CLAIMS:
            seen = {where for where, _ in gate.claims_for((self.ROOT / claim.document).read_text(), claim)}
            self.assertEqual(seen, {where for where, _ in claim.patterns}, claim.label)

    def test_a_wrong_number_is_named_although_a_line_ends_in_its_sentence(self):
        [claim] = [each for each in gate.EXACT_CLAIMS if each.label == "core-profile tool count"]
        real, measured = (self.ROOT / claim.document).read_text(), claim.measure(self.ROOT / "src")
        pages = [(f"The profile registers just\nthe {n} code-intelligence\n  tools.\n", n) for n in (8, 9)]
        for page, right in [(real, measured), *pages]:
            with self.subTest(right=right, real=page is real):
                note = rf"(just\s+the\s+){right}(\s+code-intelligence\s+tools)"
                wrong, count = re.subn(note, rf"\g<1>{right + 1}\2", page)
                self.assertEqual((count, gate.check_exact(page, claim, right)), (1, []))
                [failure] = [each for each in gate.check_exact(wrong, claim, right) if each.startswith("DRIFTED")]
                self.assertIn(f"core profile note claims a core-profile tool count of {right + 1}, measured", failure)
        self.assertEqual(gate.advertised_tests("a suite of 2900+\ntests"), [("prose", 2900)])

    def test_a_space_of_a_pattern_keeps_its_meaning(self):
        """In a class or before a quantifier, a space that was rewritten there would find other texts."""
        for pattern, page, found in (
            (r"has[ :](\d+) tools", "it has:7\ntools, not has+8 tools", [7]),
            (r"all ?(\d+) tools", "all7 tools, all\n8 tools", [7, 8]),
            (r"all {2}(\d+) tools", "all  7\ntools, all 8 tools", [7]),
        ):
            with self.subTest(pattern):
                [given] = [each for each in gate.EXACT_CLAIMS if each.label == "tool count"]
                claim = replace(given, patterns=(("here", re.compile(pattern)),))
                self.assertEqual(gate.claims_for(page, claim), [("here", value) for value in found])

    def test_only_the_lines_of_a_paragraph_are_put_together(self):
        for page in ("the 7\n\ncore tools", "the 7\n## core tools", "the 7\n- core tools", "| the 7 |\n| core tools |"):
            self.assertEqual(gate._unwrapped(page), page)
        self.assertEqual(gate._unwrapped("- the 7  \n  `core`\n#444 tools"), "- the 7 `core` #444 tools")


class CheckManifests(unittest.TestCase):
    def _repo(self, **kwargs) -> Path:
        d = TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root = Path(d.name)
        fake_src(root)
        fake_manifests(root, **kwargs)
        return root

    def test_passes_when_every_manifest_agrees_with_the_source(self):
        root = self._repo()
        self.assertEqual(gate.check_manifests(root, root / "src"), [])

    def test_reports_every_manifest_advertising_a_stale_tool_count(self):
        # All five were stale at 24 while the README was, because nothing read
        # them — a user installing from the marketplace never opens a page.
        root = self._repo(tools=24)
        failures = gate.check_manifests(root, root / "src")
        self.assertTrue(failures)
        self.assertTrue(all(f.startswith("DRIFTED") for f in failures))
        named = " ".join(failures)
        for manifest in ("server.json", "manifest.json", "marketplace.json"):
            self.assertIn(manifest, named)

    def test_reports_a_stale_language_count(self):
        root = self._repo(languages=10)
        failures = gate.check_manifests(root, root / "src")
        self.assertTrue(any("languages" in f for f in failures))

    def test_reports_a_manifest_that_no_longer_states_its_count(self):
        # A rephrase must fail loudly rather than silently un-gate the claim.
        root = self._repo()
        (root / "server.json").write_text('{"description": "no count here"}\n')
        failures = gate.check_manifests(root, root / "src")
        self.assertTrue(any(f.startswith("MISSING_CLAIM") for f in failures))
        self.assertTrue(any("server.json" in f for f in failures))

    def test_reports_a_gated_manifest_that_has_been_deleted(self):
        root = self._repo()
        (root / "server.json").unlink()
        failures = gate.check_manifests(root, root / "src")
        self.assertTrue(any(f.startswith("MISSING_FILE") for f in failures))


class MainInputArms(unittest.TestCase):
    def test_print_coverage_without_a_report_is_an_error(self):
        self.assertEqual(gate.main(["--print-coverage"]), 2)

    def test_exit_2_when_the_test_log_is_unreadable(self):
        with TemporaryDirectory() as d:
            root = Path(d)
            src = fake_src(root)
            fake_manifests(root)
            write_pages(root, complete_pages())
            self.assertEqual(
                gate.main(
                    [
                        "--test-log",
                        str(root / "nope.log"),
                        "--src",
                        str(src),
                    ]
                ),
                2,
            )

    def test_static_claims_are_checked_with_no_inputs_at_all(self):
        # Tool, language and layout claims need no run to verify, so they are
        # checked on every invocation — not only when a report is supplied.
        with TemporaryDirectory() as d:
            root = Path(d)
            src = fake_src(root)
            fake_manifests(root)
            write_pages(root, complete_pages(tools=99))
            self.assertEqual(gate.main(["--src", str(src)]), 1)


class TheGuidesNameFilesThatExist(unittest.TestCase):
    """CONTRIBUTING.md sent a new contributor to three files of src/handlers/, a folder that is gone."""

    ROOT = Path(__file__).resolve().parents[2]
    NAMED = re.compile(r"`((?:src|scripts|tests)/[\w./*-]+\.(?:rs|py|sh))`")

    def absent(self, text: str) -> list[str]:
        """The files that a text names, a `*` standing for any name, and that this repository does not hold."""
        return [name for name in self.NAMED.findall(text) if not any(self.ROOT.glob(name))]

    def test_each_file_of_the_code_that_a_guide_names_is_there(self):
        for guide in ("CONTRIBUTING.md", "docs/ROADMAP.md"):
            text = (self.ROOT / guide).read_text(encoding="utf-8")
            self.assertEqual((guide, self.absent(text)), (guide, []))
            self.assertGreater(len(self.NAMED.findall(text)), 2)

    def test_a_file_that_is_gone_is_named(self):
        self.assertEqual(
            self.absent("See `src/handlers/get_impact.rs`, `src/server.rs` and `src/tool_schemas*.rs`."),
            ["src/handlers/get_impact.rs"],
        )


if __name__ == "__main__":
    unittest.main()

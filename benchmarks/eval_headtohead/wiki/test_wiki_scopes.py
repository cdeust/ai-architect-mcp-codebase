"""Issue #197. Synthetic wiki artifacts only, no evaluation arms."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import citations
import wiki_scopes


class CoverageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.source = root / "export"
        self.source.mkdir()
        (self.source / "demo.rs").write_text("fn demo() {}")
        self.manifest = root / "manifest.json"
        self.artifacts = root / "artifacts"
        # Cortex core/wiki_coverage.py::_MIN_PAGE_BYTES, in bytes, inclusive.
        self.page = ("é" * 400).encode()
        self.anchor = self.write("A", "reference/demo/architecture.md", self.page)
        self.write("A", "adr/demo/record.md", self.page)
        self.write("A", "reference/demo/services.md", self.page[:-2])
        self.write("B", "specs/demo/proposal.md", self.page)
        self.write("B", "adr/demo/nested/record.md", self.page)
        self.write("B", "reference/other/services.md", self.page)
        self.write("D", "reports/architecture.md", self.page)
        self.write("D", "reference/demo/api.md", self.page)
        self.manifest_data = {
            "domain": "demo", "corpus_sha256": citations.snapshot(self.source)[0],
            "artifacts": {arm: citations.snapshot(self.artifacts / arm)[0]
                          for arm in ("A", "B", "D")} | {"C": None},
        }

    def write(self, arm, rel, data):
        path = self.artifacts / arm / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return path

    def invoke(self, error=None):
        self.manifest.write_text(json.dumps(self.manifest_data))
        cmd = [sys.executable, "-B", str(Path(__file__).with_name("wiki_scopes.py")),
               self.source, self.artifacts, self.manifest]
        result = subprocess.run(cmd, capture_output=True)
        if error is not None:
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)
            self.assertIn(error, result.stderr.decode())
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
            return result.stdout

    def test_exact_scopes_losses_and_explicit_null(self):
        result = json.loads(self.invoke())
        self.assertEqual(result["corpus_sha256"], self.manifest_data["corpus_sha256"])
        self.assertEqual(set(result["arms"]), {"A", "B", "C", "D"})
        self.assertEqual(result["arms"]["C"], {
            "wiki_coverage": None, "reason": "no_narrative_artifact",
        })
        expected = {"A": {"architecture", "decisions"}, "B": {"prd"}, "D": {"api"}}
        for arm, hits in expected.items():
            row = result["arms"][arm]
            self.assertEqual(row["artifact_sha256"], self.manifest_data["artifacts"][arm])
            self.assertEqual(row["total"], 42)
            self.assertEqual(row["wiki_coverage"], len(hits) / 42)
            self.assertEqual(set(row["covered"]), hits)
            self.assertEqual(len(row["losses"]), 42 - len(hits))
            self.assertEqual(set(row["losses"]) | hits, set(result["scopes"]))
        self.assertEqual(result["arms"]["A"]["covered"]["architecture"]["anchor_page"],
                         "reference/demo/architecture.md")
        self.assertIsNone(result["arms"]["A"]["covered"]["decisions"]["anchor_page"])

    def test_replays_byte_identically_without_clock_or_mtime(self):
        first = self.invoke()
        os.utime(self.anchor, (0, 0))
        self.assertEqual(self.invoke(), first)

    def test_digest_drift_fails_closed(self):
        with patch.object(wiki_scopes, "RUBRIC_SHA256", ""):
            with self.assertRaisesRegex(ValueError, "rubric digest"):
                wiki_scopes.trusted_rubric()

    def test_partial_rubric_output_cannot_look_complete(self):
        rubric = wiki_scopes.trusted_rubric()
        with patch.object(rubric, "audit_domain", return_value=rubric.DomainCoverage("demo")):
            with self.assertRaisesRegex(ValueError, "incomplete scope audit"):
                wiki_scopes.report(self.source, self.artifacts, json.dumps(self.manifest_data).encode())

    def test_all_scope_hits_match_cortex_native_filesystem(self):
        from mcp_server.infrastructure import wiki_coverage_fs as fs

        rubric = wiki_scopes.trusted_rubric()
        rubric.configure_wiki_coverage_filesystem(
            stat_page=fs.stat_page, markdown_file_sizes=fs.markdown_file_sizes,
            domain_kind_membership=fs.domain_kind_membership,
            walk_source_files=fs.walk_source_files, walk_markdown_contents=fs.walk_markdown_contents,
        )
        # Exercise every canonical directory/anchor class alongside the
        # partial and unmatched layouts. The CLI runs in a separate process.
        for scope in rubric.SCOPES:
            name = scope.anchor_filenames[-1] if scope.anchor_filenames else "item.md"
            self.write("A", f"{scope.directories[-1]}/demo/{name}", self.page)
        self.manifest_data["artifacts"]["A"] = citations.snapshot(self.artifacts / "A")[0]
        result = json.loads(self.invoke())
        self.assertEqual(result["arms"]["A"]["losses"], [])
        for arm in ("A", "B", "D"):
            native = rubric.audit_domain(str(self.artifacts / arm), "demo", max_age_days=None)
            row = result["arms"][arm]
            self.assertEqual(row["wiki_coverage"], rubric.domain_coverage_coverage_ratio(native))
            self.assertEqual(row["losses"], [s.scope.name for s in native.scopes if not s.covered])
            self.assertEqual(row["covered"], {
                s.scope.name: {"anchor_page": s.anchor_page, "page_count": s.page_count}
                for s in native.scopes if s.covered
            })

    def test_flat_report_with_no_matches_scores_zero_and_lists_every_loss(self):
        (self.artifacts / "D/reference/demo/api.md").unlink()
        self.manifest_data["artifacts"]["D"] = citations.snapshot(self.artifacts / "D")[0]
        result = json.loads(self.invoke())
        self.assertEqual(result["arms"]["D"]["wiki_coverage"], 0)
        self.assertEqual(result["arms"]["D"]["losses"], result["scopes"])

    def test_arm_c_must_be_present_and_null(self):
        del self.manifest_data["artifacts"]["C"]
        self.invoke("expected A, B, C and D")
        self.manifest_data["artifacts"]["C"] = "present"
        self.invoke("C must be null")

    def test_missing_and_unexpected_artifacts_are_fatal(self):
        (self.artifacts / "D").rename(self.artifacts / "omitted")
        self.invoke("artifact directories")
        (self.artifacts / "omitted").rename(self.artifacts / "D")
        self.write("C", "hidden.md", self.page)
        self.invoke("artifact directories")

    def test_changes_to_unscored_files_also_invalidate_pin(self):
        self.write("D", "reports/image.png", b"asset")
        self.invoke("artifact digest mismatch for D")

    def test_corpus_digest_required_even_if_artifacts_match(self):
        (self.source / "demo.rs").write_text("fn different() {}")
        self.invoke("corpus digest mismatch")

    def test_rejects_relabelled_subtree_and_partial_rubric(self):
        self.manifest_data["domain"] = "demo/nested"
        self.invoke("invalid domain")
        self.manifest_data["domain"] = "demo"
        self.manifest_data["scopes"] = ["api"]
        self.invoke("invalid manifest")


if __name__ == "__main__":
    unittest.main()

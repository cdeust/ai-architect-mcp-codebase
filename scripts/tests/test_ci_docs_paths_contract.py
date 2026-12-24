"""ci.json may list documentation paths, and the validator that both workflows start
refuses an entry that can hold code or leave the repository (Cortex ADR-1133)."""

import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_contract  # noqa: E402

# source: ci.json of this repository. The install command copies the whole
# checkout, these paths included, and nothing opens them afterwards: neither
# scripts/ci_environment.sh nor scripts/smoke_claude_plugin.py reads them, and no
# build script or include_str! of the binary embeds them.
DOCS = ["docs/", "CHANGELOG.md"]


class ContractTests(unittest.TestCase):
    def faults(self, *listed):
        document = {key: "true" for key in ci_contract.KEYS}
        document.update(version_file="v.json", low_risk_files=[])
        if listed:
            document["docs_paths"] = listed[0]
        with tempfile.TemporaryDirectory() as root:
            Path(root, "v.json").write_text('{"version": "1.0.0"}')
            Path(root, "ci.json").write_text(json.dumps(document))
            return ci_contract.faults(Path(root))

    def test_the_key_is_optional_and_takes_directories_and_files(self):
        self.assertEqual(self.faults(), [])
        self.assertEqual(self.faults([]), [])
        self.assertEqual(self.faults(["docs/", "a/b/", "CHANGELOG.md"]), [])

    def test_a_path_that_can_hold_code_or_leave_the_repository_fails(self):
        for value in (
            "docs/", [""], [" docs/"], ["/docs/"], [".github/"], ["./docs/"],
            ["a/../b/"], ["ci.json"], [7], None,
        ):  # fmt: skip
            with self.subTest(value=value):
                self.assertEqual(
                    self.faults(value),
                    ["docs_paths: must be a list of paths inside the repository"],
                )

    def test_this_repository_s_ci_json_honours_the_contract(self):
        self.assertEqual(ci_contract.faults(ROOT), [])
        self.assertEqual(json.loads((ROOT / "ci.json").read_text())["docs_paths"], DOCS)


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""The step of release.yml that makes a release public and then verifies it: one that it did not verify is a draft again
(ADR-0061, point 8)."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

from silence_played import BASH, ROOT

ASSETS = [
    *(
        f"ai-architect-mcp-codebase-{platform}.tar.gz"
        for platform in ("macos-aarch64", "linux-x86_64", "linux-aarch64", "windows-x86_64")
    ),
    "ai-architect-mcp-codebase.mcpb",
    "ai-architect-mcp-codebase.cdx.json",
    "mcp-contract.json",
]
# The one release, whose state is a file. The call that has the words $AT fails, after it was done when its answer is
# $LOST. curl writes the name of what it downloads.
TOOLS = f"""#!{BASH}
call="${{0##*/}} $*"
[[ -n "$AT" && "$call" == *"$AT"* ]] && fails=1
[[ -n "$fails" && -z "$LOST" ]] && exit 1
case "$call" in
  "gh release edit v1.0.0 "*" --draft="*) echo "${{call##*--draft=}}" >> states ;;
  "gh release view v1.0.0 "*) printf '%s\\n' $NAMES ;;
  "gh attestation verify "*) ;;
  "curl "*) printf '%s' "${{!#}}" > "${{!#}}" ;;
  *) echo "nobody knows this call: $call" >&2; exit 97 ;;
esac
[[ -z "$fails" ]]
"""


class PublicationTests(unittest.TestCase):
    def setUp(self):
        self.place = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for name in ("gh", "curl"):
            (self.place / name).write_text(TOOLS)
            (self.place / name).chmod(0o755)
        held = yaml.safe_load((ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8"))
        [step] = held["jobs"]["publish_verified_release"]["steps"]
        self.step = step["run"]

    def publish(self, at="", lost=False):
        """Whether the step succeeds, whether the release is a draft at its end, and what the step says."""
        states = self.place / "states"
        states.write_text("true\n")
        checksums = {name: hashlib.sha256(name.encode()).hexdigest() for name in ASSETS}
        inventory = "".join(f"{name}\n" for name in sorted(ASSETS))
        env = {
            "PATH": f"{self.place}:{os.environ['PATH']}", "LC_ALL": "C", "AT": at, "LOST": "1" if lost else "",
            "NAMES": " ".join(ASSETS), "TAG": "v1.0.0", "REPOSITORY": "owner/server",
            "VERIFIED_CHECKSUMS": json.dumps(checksums),
            "VERIFIED_INVENTORY_SHA": hashlib.sha256(inventory.encode()).hexdigest(),
        }  # fmt: skip
        done = subprocess.run([BASH, "-e", "-c", self.step], cwd=self.place, env=env, capture_output=True, text=True)
        return done.returncode == 0, states.read_text().split()[-1] == "true", done.stdout + done.stderr

    def test_a_release_that_was_verified_stays_public(self):
        self.assertEqual(self.publish(), (True, False, ""))

    def test_a_step_that_stops_before_its_end_leaves_a_draft(self):
        """The first call can make the release public and lose its answer."""
        for at in ("--draft=false", f"-o {ASSETS[-1]}", "gh attestation verify", "gh release view", ASSETS[2]):
            for lost in (False, True):
                with self.subTest(at, lost=lost):
                    self.assertEqual(self.publish(at, lost)[:2], (False, True))

    def test_a_release_that_cannot_be_put_back_is_told(self):
        done, draft, said = self.publish("--draft=")
        self.assertEqual((done, draft), (False, True))
        self.assertIn("::error::v1.0.0 may still be public", said)


if __name__ == "__main__":
    unittest.main()

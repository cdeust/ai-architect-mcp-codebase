"""Tests for what a workflow does and a picture says, where no other test holds it.

Each program of a step is taken out of its workflow and run as GitHub runs it; the
condition of a job is read as an expression and asked about one event after another.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from diagram_workflows import read_workflows, told  # noqa: E402  (imports follow the path fix)
from diagram_sources import Repo  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"


def job(file: str, name: str) -> dict:
    return yaml.safe_load((WORKFLOWS / file).read_text(encoding="utf-8"))["jobs"][name]


def step(file: str, name: str, title: str) -> dict:
    return next(one for one in job(file, name)["steps"] if one.get("name") == title)


def answer(condition: str, github: dict) -> bool:
    """What an expression of GitHub says of an event: `&&`, `||`, `==`, `!=` and `contains`, on `github.` values."""

    def value(match: re.Match) -> str:
        held = github
        for key in match[1].split("."):
            held = held.get(key) if isinstance(held, dict) else None
        return repr(held if held is not None else "")

    code = condition.replace("&&", " and ").replace("||", " or ")
    code = re.sub(r"\bgithub\.([\w.]+)", value, code)
    return eval(code, {"__builtins__": {}, "contains": lambda text, word: word in text})  # noqa: S307


class ClaudeAnswersTheOwnerAlone(unittest.TestCase):
    CONDITION = job("claude.yml", "claude")["if"]

    def event(self, kind: str, sender: str, author: str, text: str) -> dict:
        issue = {"user": {"login": author}, "title": "A title", "body": text if kind == "issues" else ""}
        comment = {"body": text, "user": {"login": sender, "type": "User"}} if kind == "issue_comment" else None
        about = {"sender": {"login": sender}, "issue": issue, **({"comment": comment} if comment else {})}
        return {"event_name": kind, "repository_owner": "owner", "event": about}

    def test_only_the_owner_calls_claude(self) -> None:
        cases = [
            (sender, author, text)
            for sender in ("owner", "somebody")
            for author in ("owner", "somebody")
            for text in ("@claude, do this", "do this")
        ]
        for kind in ("issue_comment", "issues"):
            for sender, author, text in cases:
                with self.subTest(kind=kind, sender=sender, author=author, text=text):
                    self.assertIs(
                        answer(self.CONDITION, self.event(kind, sender, author, text)),
                        (sender, author) == ("owner", "owner") and "@claude" in text,
                    )

    def test_the_session_that_is_called_can_write(self) -> None:
        self.assertEqual(job("claude.yml", "claude")["permissions"]["contents"], "write")


class TheCoverageHasAFloor(unittest.TestCase):
    STEP = "Enforce the coverage floor"

    def test_a_report_under_the_floor_stops_the_job(self) -> None:
        run = step("pipeline.yml", "unit", self.STEP)["run"]
        floor = int(re.search(r"--min (\d+)", run)[1])
        for rate, code in ((f"0.{floor}", 0), (f"0.{floor - 1}99", 1), ("1", 0), (None, 2)):
            with self.subTest(rate=rate), TemporaryDirectory() as folder:
                Path(folder, "scripts").symlink_to(ROOT / "scripts")
                if rate is not None:
                    Path(folder, "coverage.xml").write_text(f'<coverage line-rate="{rate}"/>', encoding="utf-8")
                done = subprocess.run(
                    ["bash", "-eo", "pipefail", "-c", run], cwd=folder, capture_output=True, text=True, check=False
                )
                self.assertEqual(done.returncode, code, done.stdout + done.stderr)

    def test_no_condition_and_no_forgiveness_stands_before_it(self) -> None:
        held = read_workflows(Repo(ROOT))["pipeline.yml"].jobs["unit"]
        self.assertEqual(told(held), [])
        self.assertEqual([told(one) for one in held.steps if one.name == self.STEP], [[]])


class TheJobsBesideTheWay(unittest.TestCase):
    def test_the_parser_is_given_random_files(self) -> None:
        targets = job("fuzz.yml", "fuzz")["strategy"]["matrix"]["target"]
        held = {one.name for one in (ROOT / "fuzz/fuzz_targets").iterdir()}
        self.assertEqual({f"{name}.rs" for name in targets}, held)
        for name in targets:
            text = (ROOT / f"fuzz/fuzz_targets/{name}.rs").read_text(encoding="utf-8")
            self.assertRegex(text, r"(?m)^[^/\n]*\bparse_file\(&source, ")
        # One run for the clock, one for whoever starts it by hand: each event has exactly one of them.
        steps = job("fuzz.yml", "fuzz")["steps"]
        runs = [one for one in steps if one.get("run", "").startswith("cargo +nightly fuzz run")]
        for event in ("schedule", "workflow_dispatch"):
            self.assertEqual([answer(one["if"], {"event_name": event}) for one in runs].count(True), 1, event)

    def test_the_two_analyses_run_the_program_that_the_picture_names(self) -> None:
        for file, name, action in (
            ("codeql.yml", "analyze", "github/codeql-action/analyze@"),
            ("scorecard.yml", "analysis", "ossf/scorecard-action@"),
        ):
            used = [one for one in job(file, name)["steps"] if one.get("uses", "").startswith(action)]
            self.assertEqual([one.get("if") for one in used], [None], file)
        languages = [one["language"] for one in job("codeql.yml", "analyze")["strategy"]["matrix"]["include"]]
        self.assertEqual(languages, ["rust", "actions"])


class ARelease(unittest.TestCase):
    def test_it_is_public_only_after_its_attestations_were_checked(self) -> None:
        checked = step("release.yml", "verify_staged_assets", "Download and verify every launcher asset")
        # What this program refuses is played in test_verify_staged_release.py.
        self.assertEqual(checked["run"], "bash scripts/verify_staged_release.sh")
        self.assertNotIn("if", checked)
        self.assertIn("verify_staged_assets", job("release.yml", "publish_verified_release")["needs"])
        self.assertEqual({"build", "sbom", "package_mcpb"}, set(job("release.yml", "verify_staged_assets")["needs"]))


class TheSharedPicturesAreTheSameThere(unittest.TestCase):
    """The step of marketplace-pins.yml that reads the files that this repository shares with the two others."""

    NAME = "Compare the shared files with those of the other repositories"
    RUN = step("marketplace-pins.yml", "shared-pictures", NAME)
    HOST = "https://raw.githubusercontent.com/cdeust"
    HELD = {
        f"{HOST}/architect-os/main/docs/diagrams/three-repositories.svg": "docs/diagrams/three-repositories.svg",
        f"{HOST}/ai-architect-mcp-spec/main/docs/diagrams/paper-look.json": "docs/diagrams/paper-look.json",
    }

    def compared(self, there: dict[str, str]) -> subprocess.CompletedProcess:
        """The step run beside a `curl` that serves the files of `there`, by their addresses."""
        with TemporaryDirectory() as folder:
            served, tools = Path(folder, "served.json"), Path(folder, "tools")
            served.write_text(json.dumps(there), encoding="utf-8")
            tools.mkdir()
            curl = tools / "curl"
            curl.write_text(
                f"#!{sys.executable} -I\nimport json, sys\nheld = json.load(open({str(served)!r}))\n"
                "address = next(one for one in sys.argv if one.startswith('https://'))\n"
                "if address not in held: sys.exit(22)\n"
                "open(sys.argv[sys.argv.index('-o') + 1], 'w').write(held[address])\n",
                encoding="utf-8",
            )
            curl.chmod(0o755)
            env = {"PATH": f"{tools}:{os.environ['PATH']}", "RUNNER_TEMP": folder}
            return subprocess.run(
                ["bash", "-eo", "pipefail", "-c", self.RUN["run"]],
                cwd=ROOT,
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )

    def test_the_same_files_pass_and_another_one_is_named(self) -> None:
        same = {address: (ROOT / path).read_text(encoding="utf-8") for address, path in self.HELD.items()}
        self.assertEqual(self.compared(same).returncode, 0)
        for address, path in self.HELD.items():
            with self.subTest(path):
                changed = self.compared(same | {address: same[address] + " "})
                self.assertEqual(
                    (changed.returncode, path in changed.stdout), (1, True), changed.stdout + changed.stderr
                )
                self.assertNotEqual(
                    self.compared({key: text for key, text in same.items() if key != address}).returncode, 0
                )

    def test_it_is_not_asked_of_a_pull_request(self) -> None:
        # What another repository did last night is no fault of the change that is tested.
        for event, asked in (("schedule", True), ("workflow_dispatch", True), ("pull_request", False), ("push", False)):
            self.assertIs(answer(job("marketplace-pins.yml", "shared-pictures")["if"], {"event_name": event}), asked)


if __name__ == "__main__":
    unittest.main()

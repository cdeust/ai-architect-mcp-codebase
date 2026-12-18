"""The `regression` and `e2e` stages of ci.json, with every tool stubbed (ADR-0057).

Every check `ci.yml` ran on a pull request now runs in a Pipeline stage, where a
red result stops the merge; `ci.yml` is gone, and fuzzing and the Windows build
no longer run on pull requests. No Rust is compiled and nothing is fetched here.

Each stage is held to the exact list of calls it makes, read from a run of its
`main` with every tool replaced by a recorder, never from the script's text: a
command commented out, deleted, or given other arguments changes the list. Each
call is then made to fail once, and the stage must stop there with a non-zero
exit, so a `|| true` or a lost `set -e` on any call fails a test.
"""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
WORKFLOWS = ROOT / ".github" / "workflows"
BINARY = "target/release/ai-architect-mcp-codebase"

# Every tool a stage calls records `<tool> <arguments>` and exits 2 when that
# line equals FAIL_ON. The environment a call depends on is shown in brackets:
# the build variables on cargo, and a PATH or plugin root set for one call.
RECORDER = """
record() {
    local line="$1"
    case "$PATH" in "$PWD/target/release:"*) line+=" [PATH=target/release]" ;; esac
    if [ "${CLAUDE_PLUGIN_ROOT:-}" = "$PWD" ]; then line+=" [CLAUDE_PLUGIN_ROOT=.]"; fi
    printf '%s\\n' "$line"
    if [ "$line" = "${FAIL_ON:-}" ]; then return 2; fi
}
sudo() { record "sudo $*"; }
shellcheck() { record "shellcheck $*"; }
bash() { record "bash $*"; }
cargo() {
    record "cargo $* [L=${LBUG_BUILD_FROM_SOURCE:-} Z=${ZSTD_SYS_USE_PKG_CONFIG:-}]"
}
python3() {
    record "python3 $*" || return
    # The move proof's mutated copy differs from the original: exit 1, unless
    # MUTATED_EXIT says otherwise.
    case "$*" in *moved_fn_bodies/mutated*) return "${MUTATED_EXIT:-1}" ;; esac
}
"""

FIXTURES = "scripts/tests/fixtures/moved_fn_bodies"
REGRESSION = [
    *(
        f"python3 -m unittest discover -s scripts/tests -p {pattern}"
        for pattern in (
            "test_ci_review*.py",
            "test_ci_low_risk*.py",
            "test_ci_resolver_closes_issues.py",
            "test_ci_held_merge_is_not_a_failure.py",
            "test_ci_platform_selection.py",
            "test_ci_docs_paths_contract.py",
            "test_no_main_comparison_guard.py",
            "test_check_index_cost.py",
            "test_codebase_diagrams.py",
            "test_ci_environment.py",
            "test_ci_stages.py",
            "test_smoke_claude_plugin.py",
            "test_install_release_state.py",
            "test_check_sbom_identity.py",
            "test_claude_bootstrap_platforms.py",
            "test_discovery_nudge_hooks.py",
            "test_check_marketplace_pins*.py",
        )
    ),
    "python3 -m unittest scripts/tests/test_check_doc_claims.py "
    "scripts/tests/test_doc_claim_sources.py scripts/tests/test_check_moved_fn_bodies.py "
    "scripts/tests/test_bootstrap_pins.py scripts/tests/test_smoke_binary.py",
    f"python3 scripts/check_moved_fn_bodies.py dir:{FIXTURES}/before dir:{FIXTURES}/after "
    "lib.rs lib_tests.rs",
    f"python3 scripts/check_moved_fn_bodies.py dir:{FIXTURES}/before dir:{FIXTURES}/mutated "
    "lib.rs lib_tests.rs",
    "python3 scripts/sync_portable_skills.py --check",
    "python3 scripts/check_distribution_identity.py",
    "python3 scripts/test_plugin_bootstrap.py",
    "shellcheck -S warning bin/ensure-binary.sh bin/launch-plugin.sh launch.sh "
    "scripts/ci_regression.sh scripts/ci_e2e.sh scripts/ci_environment.sh "
    "scripts/run-codex-validators.sh",
    "cargo fmt --all --check [L= Z=]",
]

PLUGIN = "plugins/ai-architect-mcp-codebase"
E2E = [
    "sudo apt-get update -qq",
    "sudo apt-get install -y --no-install-recommends libzstd-dev pkg-config cmake",
    "cargo build --release --locked --bin ai-architect-mcp-codebase [L=1 Z=1]",
    f"python3 scripts/smoke_binary.py {BINARY}",
    "python3 scripts/smoke_portable_hosts.py [PATH=target/release]",
    "python3 scripts/smoke_claude_plugin.py [CLAUDE_PLUGIN_ROOT=.]",
    "python3 scripts/smoke_mcpb.py",
    f"python3 scripts/check_index_cost.py {BINARY}",
    "python3 -m pip install --disable-pip-version-check PyYAML==6.0.3",
    f"bash scripts/run-codex-validators.sh {PLUGIN} {PLUGIN}/skills/understand-codebase "
    f"{PLUGIN}/skills/impact-analysis {PLUGIN}/skills/validate-change-plan",
    "cargo clippy --release --locked --workspace --all-targets -- -D warnings [L=1 Z=1]",
    "cargo test --release --locked --doc [L=1 Z=1]",
]


def run_main(script, cwd=ROOT, **variables):
    """`main` of a stage script, every tool recorded; returns the result and
    its list of calls."""
    environment = {**os.environ, **variables}
    result = subprocess.run(
        ["bash", "-c", f'source "$1"; {RECORDER}\nmain', "probe", str(SCRIPTS / script)],
        capture_output=True,
        text=True,
        cwd=cwd,
        env=environment,
    )
    return result, result.stdout.splitlines()


def triggers(workflow):
    """The `on:` block of a workflow, up to the next top-level key."""
    lines = (WORKFLOWS / workflow).read_text().splitlines()
    start = lines.index("on:") + 1
    block = []
    for line in lines[start:]:
        if line and not line[0].isspace() and not line.startswith("#"):
            break
        block.append(line)
    return "\n".join(block)


def sha(body):
    return hashlib.sha256(body.encode()).hexdigest()


class StageWiringTests(unittest.TestCase):
    def test_the_stages_run_their_scripts(self):
        stages = json.loads((ROOT / "ci.json").read_text())
        self.assertEqual(stages["regression"], "bash scripts/ci_regression.sh")
        self.assertEqual(stages["e2e"], "bash scripts/ci_e2e.sh")
        self.assertEqual(stages["environment"], "bash scripts/ci_environment.sh")

    def test_the_duplicate_ci_workflow_is_gone(self):
        self.assertFalse((WORKFLOWS / "ci.yml").exists())

    def test_fuzz_and_windows_build_no_longer_run_on_pull_requests(self):
        # The design's non-goal: these workflows stop running on pull requests
        # (single-ci-design.md); fuzzing keeps its daily schedule.
        for name in ("fuzz.yml", "windows-build.yml"):
            self.assertNotIn("pull_request", triggers(name), name)
        self.assertIn("schedule:", triggers("fuzz.yml"))


class RegressionStageTests(unittest.TestCase):
    def test_every_check_runs_once_in_order_and_formatting_is_last(self):
        result, calls = run_main("ci_regression.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, REGRESSION)

    def test_every_failing_check_stops_the_stage_where_it_fails(self):
        for index, call in enumerate(REGRESSION):
            with self.subTest(call=call):
                result, calls = run_main("ci_regression.sh", FAIL_ON=call)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(calls, REGRESSION[: index + 1])

    def test_the_mutated_copy_must_exit_exactly_one(self):
        # 0: the proof accepted a copy that drops a `#[should_panic]`; 2: the
        # proof crashed. Neither is the difference it must report.
        mutated = next(i for i, call in enumerate(REGRESSION) if "/mutated " in call)
        for code in ("0", "2"):
            with self.subTest(exit=code):
                result, calls = run_main("ci_regression.sh", MUTATED_EXIT=code)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("must exit 1", result.stderr)
                self.assertEqual(calls, REGRESSION[: mutated + 1])

    def test_a_reintroduced_proof_gate_fails_the_stage(self):
        for name in ("gate.sh", "gate.d"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                (Path(directory) / "scripts").mkdir()
                (Path(directory) / "scripts" / name).write_text("")
                result, calls = run_main("ci_regression.sh", cwd=directory)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("must stay removed", result.stderr)
                self.assertEqual(calls, [])


class E2eStageTests(unittest.TestCase):
    def test_one_release_build_then_everything_that_reads_it(self):
        result, calls = run_main("ci_e2e.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, E2E)

    def test_every_failing_call_stops_the_stage_where_it_fails(self):
        for index, call in enumerate(E2E):
            with self.subTest(call=call):
                result, calls = run_main("ci_e2e.sh", FAIL_ON=call)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(calls, E2E[: index + 1])


class CodexValidatorFetchTests(unittest.TestCase):
    """run-codex-validators.sh in a copy whose pins name two fake bodies, with
    `curl` replaced by a stub that serves them and records its arguments."""

    PLUGIN_BODY = "import sys; print('PLUGIN', sys.argv[1])"
    SKILL_BODY = "import sys; print('SKILL', sys.argv[1])"

    def pins(self):
        return {
            "plugin": {"url": "https://example.test/plugin", "sha256": sha(self.PLUGIN_BODY)},
            "skill": {"url": "https://example.test/skill", "sha256": sha(self.SKILL_BODY)},
        }

    def run_validators(self, served, pins):
        with tempfile.TemporaryDirectory() as directory:
            directory = Path(directory)
            (directory / "scripts").mkdir()
            script = directory / "scripts" / "run-codex-validators.sh"
            shutil.copy(SCRIPTS / "run-codex-validators.sh", script)
            (directory / "scripts" / "codex-validators.json").write_text(json.dumps(pins))
            bodies = directory / "bodies"
            bodies.mkdir()
            for name, body in served.items():
                (bodies / name).write_text(body)
            stub = directory / "bin" / "curl"
            stub.parent.mkdir()
            stub.write_text(
                "#!/usr/bin/env bash\n"
                f'printf "%s\\n" "$*" >> "{directory}/curl.log"\n'
                "for last; do :; done\n"
                'while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done\n'
                f'cp "{bodies}/${{last##*/}}" "$out"\n'
            )
            stub.chmod(0o755)
            result = subprocess.run(
                ["bash", str(script), "the-plugin", "skill-a", "skill-b"],
                capture_output=True,
                text=True,
                env={**os.environ, "PATH": f"{stub.parent}:{os.environ['PATH']}"},
            )
            log = directory / "curl.log"
            result.curl = log.read_text().splitlines() if log.exists() else []
            return result

    def test_bodies_that_match_their_pins_validate_the_plugin_and_every_skill(self):
        served = {"plugin": self.PLUGIN_BODY, "skill": self.SKILL_BODY}
        result = self.run_validators(served, self.pins())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            ["PLUGIN the-plugin", "SKILL skill-a", "SKILL skill-b"],
        )
        self.assertEqual(
            [line.rsplit(" ", 1)[1] for line in result.curl],
            ["https://example.test/plugin", "https://example.test/skill"],
        )
        for line in result.curl:
            for flag in ("--fail", "--proto =https", "--proto-redir =https", "--tlsv1.2"):
                self.assertIn(flag, line)

    def test_a_body_that_differs_from_its_pin_is_never_executed(self):
        for changed in ("plugin", "skill"):
            with self.subTest(changed=changed):
                served = {"plugin": self.PLUGIN_BODY, "skill": self.SKILL_BODY}
                served[changed] = "import sys; print('EXECUTED'); sys.exit(0)"
                result = self.run_validators(served, self.pins())
                self.assertEqual(result.returncode, 1)
                self.assertIn("validator body changed", result.stderr)
                self.assertEqual(result.stdout, "")

    def test_a_broken_pins_file_stops_before_its_fetch(self):
        served = {"plugin": self.PLUGIN_BODY, "skill": self.SKILL_BODY}
        missing_skill = self.pins()
        del missing_skill["skill"]
        empty_url = self.pins()
        empty_url["plugin"]["url"] = ""
        for pins, fetched in ((missing_skill, 1), (empty_url, 0)):
            with self.subTest(pins=pins):
                result = self.run_validators(served, pins)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")
                self.assertEqual(len(result.curl), fetched)

    def test_the_pins_name_immutable_openai_commits_and_full_digests(self):
        pins = json.loads((SCRIPTS / "codex-validators.json").read_text())
        self.assertEqual(set(pins), {"plugin", "skill"})
        repositories = {"plugin": "openai/codex", "skill": "openai/skills"}
        for name, pin in pins.items():
            self.assertEqual(set(pin), {"url", "sha256"})
            prefix = f"https://raw.githubusercontent.com/{repositories[name]}/"
            self.assertTrue(pin["url"].startswith(prefix), pin["url"])
            commit = pin["url"][len(prefix) :].split("/", 1)[0]
            self.assertRegex(commit, r"^[0-9a-f]{40}$")
            self.assertRegex(pin["sha256"], r"^[0-9a-f]{64}$")

    def test_the_fetch_needs_no_github_token(self):
        text = (SCRIPTS / "run-codex-validators.sh").read_text()
        code = "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("#"))
        self.assertNotRegex(code, r"\bgh (api|auth)\b")
        self.assertNotIn("GH_TOKEN", code)
        self.assertNotIn("GITHUB_TOKEN", code)


if __name__ == "__main__":
    unittest.main()

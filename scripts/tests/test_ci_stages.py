"""The `regression` and `e2e` stages of ci.json, with every tool stubbed (ADR-0057).

Every check `ci.yml` ran on a pull request now runs in a Pipeline stage, where a
red result stops the merge; `ci.yml` is gone, and fuzzing and the Windows build
no longer run on pull requests. No Rust is compiled and nothing is fetched here.
"""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
WORKFLOWS = ROOT / ".github" / "workflows"

# Each command `ci.yml` ran on a pull request (main at f172f53e), and the stage
# text that must now hold it. The suite, the graph-accuracy gate and the 80 %
# floor are `unit`'s `cargo llvm-cov --workspace` run and the Pipeline's 90 %
# floor; the README claims read that same run.
MOVED = {
    "unit": [
        "cargo llvm-cov --workspace --locked --no-report",
        "python3 scripts/check_doc_claims.py --test-log test-output.log "
        "--coverage-json coverage.json",
    ],
    "regression": [
        "if [ -e scripts/gate.sh ] || [ -e scripts/gate.d ]; then",
        "scripts/tests/test_check_doc_claims.py",
        "scripts/tests/test_doc_claim_sources.py",
        "scripts/tests/test_check_moved_fn_bodies.py",
        "scripts/tests/test_bootstrap_pins.py",
        "scripts/tests/test_smoke_binary.py",
        "python3 scripts/check_moved_fn_bodies.py",
        "python3 scripts/sync_portable_skills.py --check",
        "python3 scripts/check_distribution_identity.py",
        "python3 scripts/test_plugin_bootstrap.py",
        "shellcheck -S warning bin/ensure-binary.sh bin/launch-plugin.sh launch.sh",
        "cargo fmt --all --check",
    ],
    "e2e": [
        "cargo build --release --locked --bin ai-architect-mcp-codebase",
        'python3 scripts/smoke_binary.py "$BINARY"',
        'PATH="$PWD/target/release:$PATH" python3 scripts/smoke_portable_hosts.py',
        'CLAUDE_PLUGIN_ROOT="$PWD" python3 scripts/smoke_claude_plugin.py',
        "python3 scripts/smoke_mcpb.py",
        "python3 -m pip install --disable-pip-version-check PyYAML==6.0.3",
        "bash scripts/run-codex-validators.sh",
        "cargo clippy --release --locked --workspace --all-targets -- -D warnings",
        "cargo test --release --locked --doc",
    ],
}


def commands_of(text):
    """`text` without its comment lines."""
    return "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("#"))


def stage_text(stage):
    command = json.loads((ROOT / "ci.json").read_text())[stage]
    if command.startswith("bash scripts/"):
        return (ROOT / command.split(" ", 1)[1]).read_text()
    return command


def run_main(script, stubs, cwd=ROOT):
    """`main` of a stage script with `stubs` (shell functions) defined first."""
    return subprocess.run(
        ["bash", "-c", f'source "$1"; {stubs}\nmain', "probe", str(SCRIPTS / script)],
        capture_output=True,
        text=True,
        cwd=cwd,
        env={**os.environ, "PATH": os.environ["PATH"]},
    )


class NothingDroppedTests(unittest.TestCase):
    def test_every_check_of_the_old_ci_workflow_runs_in_a_gating_stage(self):
        for stage, commands in MOVED.items():
            text = stage_text(stage)
            for command in commands:
                self.assertIn(command, text, f"{stage} lost: {command}")

    def test_the_duplicate_ci_workflow_is_gone(self):
        self.assertFalse((WORKFLOWS / "ci.yml").exists())

    def test_fuzz_and_windows_build_no_longer_run_on_pull_requests(self):
        # The design's non-goal: these workflows stop running on pull requests
        # (single-ci-design.md); fuzzing keeps its daily schedule.
        for name in ("fuzz.yml", "windows-build.yml"):
            on = (WORKFLOWS / name).read_text().split("\non:\n", 1)[1].split("\n\n", 1)[0]
            self.assertNotIn("pull_request", on, name)
        fuzz = (WORKFLOWS / "fuzz.yml").read_text().split("\non:\n", 1)[1]
        self.assertIn("schedule:", fuzz.split("\n\n", 1)[0])

    def test_regression_no_longer_compiles_the_graph_accuracy_gate(self):
        # It runs inside `unit`; a second run compiled the dependency tree again.
        regression = commands_of(stage_text("regression"))
        self.assertNotIn("graph_accuracy", regression)
        self.assertNotIn("cargo test", regression)


class RegressionStageTests(unittest.TestCase):
    STUBS = """
    calls=()
    python3() {
        printf 'python3 %s\\n' "$*"
        case "$*" in *moved_fn_bodies/mutated*) return 1 ;; esac
        return "${PY_EXIT:-0}"
    }
    shellcheck() { printf 'shellcheck %s\\n' "$*"; return "${SC_EXIT:-0}"; }
    cargo() { printf 'cargo %s\\n' "$*"; }
    """

    def test_every_check_runs_and_formatting_is_last(self):
        result = run_main("ci_regression.sh", self.STUBS)
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        self.assertEqual(lines[-1], "cargo fmt --all --check")
        self.assertTrue(any(line.startswith("shellcheck ") for line in lines))
        self.assertIn("python3 scripts/sync_portable_skills.py --check", lines)
        self.assertNotIn("cargo test", result.stdout)

    def test_a_failing_check_stops_the_stage(self):
        result = run_main("ci_regression.sh", self.STUBS + "SC_EXIT=3\n")
        self.assertEqual(result.returncode, 3)
        self.assertNotIn("cargo fmt", result.stdout)

    def test_a_mutated_copy_that_passes_the_move_proof_fails_the_stage(self):
        stubs = self.STUBS.replace(
            "*moved_fn_bodies/mutated*) return 1", "*moved_fn_bodies/mutated*) return 0"
        )
        result = run_main("ci_regression.sh", stubs)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("must exit 1", result.stderr)

    def test_a_reintroduced_proof_gate_fails_the_stage(self):
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "scripts").mkdir()
            (Path(directory) / "scripts" / "gate.sh").write_text("")
            result = run_main("ci_regression.sh", self.STUBS, cwd=directory)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("must stay removed", result.stderr)
        self.assertNotIn("python3", result.stdout)


class E2eStageTests(unittest.TestCase):
    STUBS = """
    sudo() { printf 'sudo %s\\n' "$*"; }
    cargo() {
        printf 'cargo %s L=%s Z=%s\\n' "$*" "${LBUG_BUILD_FROM_SOURCE:-}" \\
            "${ZSTD_SYS_USE_PKG_CONFIG:-}"
        case "$1" in "${CARGO_FAILS:-none}") return 9 ;; esac
    }
    python3() { printf 'python3 %s\\n' "$*"; }
    bash() { printf 'bash %s\\n' "$*"; }
    """

    def test_one_release_build_then_everything_that_reads_it(self):
        result = run_main("ci_e2e.sh", self.STUBS)
        self.assertEqual(result.returncode, 0, result.stderr)
        cargo = [line for line in result.stdout.splitlines() if line.startswith("cargo ")]
        self.assertEqual(
            cargo,
            [
                "cargo build --release --locked --bin ai-architect-mcp-codebase L=1 Z=1",
                "cargo clippy --release --locked --workspace --all-targets -- -D warnings "
                "L=1 Z=1",
                "cargo test --release --locked --doc L=1 Z=1",
            ],
        )
        lines = result.stdout.splitlines()
        build = lines.index(cargo[0])
        smoke = lines.index(
            "python3 scripts/smoke_binary.py target/release/ai-architect-mcp-codebase"
        )
        validators = next(i for i, l in enumerate(lines) if l.startswith("bash scripts/run-codex"))
        self.assertLess(build, smoke)
        self.assertLess(smoke, validators)
        self.assertLess(validators, lines.index(cargo[1]))

    def test_a_failed_build_runs_nothing_after_it(self):
        result = run_main("ci_e2e.sh", self.STUBS + "CARGO_FAILS=build\n")
        self.assertEqual(result.returncode, 9)
        self.assertNotIn("python3", result.stdout)
        self.assertNotIn("clippy", result.stdout)

    def test_a_clippy_warning_fails_the_stage(self):
        result = run_main("ci_e2e.sh", self.STUBS + "CARGO_FAILS=clippy\n")
        self.assertEqual(result.returncode, 9)
        self.assertNotIn("--doc", result.stdout)


class CodexValidatorFetchTests(unittest.TestCase):
    def run_validators(self, body):
        """The script with `curl` replaced by a stub that writes `body`."""
        with tempfile.TemporaryDirectory() as directory:
            stub = Path(directory) / "curl"
            stub.write_text(
                "#!/usr/bin/env bash\n"
                'while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done\n'
                f'printf %s {body!r} > "$out"\n'
            )
            stub.chmod(0o755)
            return subprocess.run(
                ["bash", str(SCRIPTS / "run-codex-validators.sh"), "plugin", "skill"],
                capture_output=True,
                text=True,
                env={**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"},
            )

    def test_a_body_that_differs_from_its_pin_is_never_executed(self):
        result = self.run_validators("import sys; print('EXECUTED'); sys.exit(0)")
        self.assertEqual(result.returncode, 1)
        self.assertIn("validator body changed", result.stderr)
        self.assertNotIn("EXECUTED", result.stdout)

    def test_the_fetch_needs_no_github_token(self):
        text = commands_of((SCRIPTS / "run-codex-validators.sh").read_text())
        self.assertNotRegex(text, r"\bgh (api|auth)\b")
        self.assertNotIn("GH_TOKEN", text)
        self.assertIn("--proto '=https'", text)


if __name__ == "__main__":
    unittest.main()

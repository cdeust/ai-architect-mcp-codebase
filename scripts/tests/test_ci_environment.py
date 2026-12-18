"""Exercise environment setup without compiling Rust or claiming native OS proof."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "ci_environment.sh"


class EnvironmentTests(unittest.TestCase):
    def run_shell(self, command, *arguments):
        environment = os.environ.copy()
        environment.pop("LBUG_BUILD_FROM_SOURCE", None)
        environment.pop("ZSTD_SYS_USE_PKG_CONFIG", None)
        return subprocess.run(
            [
                "bash",
                "-c",
                'source "$1"; shift; ' + command,
                "test",
                str(SCRIPT),
                *arguments,
            ],
            capture_output=True,
            text=True,
            env=environment,
        )

    def test_windows_copies_both_names_and_preserves_flags(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "OpenSSL libraries"
            source.mkdir()
            (source / "libssl.lib").write_bytes(b"ssl-import-library")
            (source / "libcrypto.lib").write_bytes(b"crypto-import-library")
            result = self.run_shell(
                'cygpath() { printf "%s" "$2"; }; '
                'export RUSTFLAGS="--cfg existing"; '
                'prepare_windows_openssl "$1/shim" "$1/missing" "$1/OpenSSL libraries"; '
                'printf "%s" "$RUSTFLAGS"',
                directory,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(f"--cfg existing -L native={directory}/shim", result.stdout)
            aliases = (
                ("ssl", "ssl"),
                ("ssl", "libssl"),
                ("crypto", "crypto"),
                ("crypto", "libcrypto"),
            )
            for name, alias in aliases:
                expected = (source / f"lib{name}.lib").read_bytes()
                self.assertEqual(
                    (root / "shim" / f"{alias}.lib").read_bytes(), expected
                )

    def test_missing_windows_libraries_fail_before_cargo(self):
        with tempfile.TemporaryDirectory() as directory:
            result = self.run_shell(
                'prepare_windows_openssl "$1/shim" "$1/missing"; echo UNREACHABLE',
                directory,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("no libssl.lib/libcrypto.lib", result.stderr)
            self.assertNotIn("UNREACHABLE", result.stdout)

    def test_linux_builds_lbug_from_source_for_the_exact_cargo_probe(self):
        # The cargo stub is a separate process, not a shell function: only an
        # exported variable reaches it, so a dropped `export` fails this test.
        with tempfile.TemporaryDirectory() as directory:
            stub = Path(directory) / "cargo"
            stub.write_text(
                '#!/usr/bin/env bash\nprintf "L=%s Z=%s\\n%s\\n" '
                '"${LBUG_BUILD_FROM_SOURCE:-}" "${ZSTD_SYS_USE_PKG_CONFIG:-}" "$*"\n'
            )
            stub.chmod(0o755)
            result = self.run_shell(
                'PATH="$1:$PATH"; CI_OS=linux; CI_WORK=/unused; '
                'sudo() { printf "%s\\n" "$*"; }; '
                'python3() { printf "python3 %s\\n" "$*"; }; main',
                directory,
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            [
                "apt-get update -qq",
                "apt-get install -y --no-install-recommends libzstd-dev pkg-config cmake",
                "L=1 Z=1",
                "run --release --locked --bin ai-architect-mcp-codebase -- install --dry-run",
                "python3 scripts/smoke_binary.py target/release/ai-architect-mcp-codebase",
            ],
        )

    def test_windows_starts_the_exe_it_built(self):
        result = self.run_shell(
            "CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; "
            'cargo() { :; }; python3() { printf "%s\\n" "$*"; }; main'
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            ["scripts/smoke_binary.py target/release/ai-architect-mcp-codebase.exe"],
        )

    def test_a_binary_that_does_not_start_fails_the_probe(self):
        result = self.run_shell(
            'CI_OS=macos; CI_WORK=/unused; cargo() { :; }; python3() { return 7; }; main'
        )
        self.assertEqual(result.returncode, 7)

    def test_linux_apt_failure_stops_before_cargo(self):
        result = self.run_shell(
            "CI_OS=linux; CI_WORK=/unused; "
            # update succeeds, install fails: an `|| true` on the install line
            # would let cargo run and fail this test.
            'sudo() { [ "$2" = install ] && return 100; :; }; '
            "cargo() { echo UNREACHABLE; }; main"
        )
        self.assertEqual(result.returncode, 100)
        self.assertNotIn("UNREACHABLE", result.stdout)

    def test_macos_preserves_the_cargo_failure(self):
        result = self.run_shell(
            "CI_OS=macos; CI_WORK=/unused; "
            'cargo() { test -z "${LBUG_BUILD_FROM_SOURCE:-}${ZSTD_SYS_USE_PKG_CONFIG:-}"; return 42; }; main'
        )
        self.assertEqual(result.returncode, 42)

    def test_unknown_platform_never_runs_cargo(self):
        result = self.run_shell(
            "CI_OS=unknown; CI_WORK=/unused; cargo() { echo UNREACHABLE; }; main"
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("UNREACHABLE", result.stdout)


class UnitCommandTests(unittest.TestCase):
    """The `unit` command of ci.json, with every tool it calls stubbed: the
    suite runs once, its log feeds the README test-count claim, and the same
    instrumented run gives both the Cobertura floor and the JSON coverage the
    README coverage claim is held to (ADR-0057)."""

    def run_unit(self, inherited_incremental, coverage_exit=0, claims_exit=0):
        environment = os.environ.copy()
        environment["CARGO_INCREMENTAL"] = inherited_incremental
        environment["COVERAGE_EXIT"] = str(coverage_exit)
        environment["CLAIMS_EXIT"] = str(claims_exit)
        command = json.loads((SCRIPT.parents[1] / "ci.json").read_text())["unit"]
        # Probe the actual adapter's environment and failure propagation without
        # installing packages or compiling the workspace in a Python unit test.
        probes = """
        sudo() { :; }
        rustup() { :; }
        cargo() {
            printf '%s:%s\\n' "$CARGO_INCREMENTAL" "$*"
            if [ "$1 $2" = "llvm-cov --workspace" ]; then
                echo "test result: ok. 3 passed; 0 failed"
                return "$COVERAGE_EXIT"
            fi
        }
        python3() { printf 'python3:%s\\n' "$*"; return "$CLAIMS_EXIT"; }
        """
        with tempfile.TemporaryDirectory() as directory:
            result = subprocess.run(
                ["bash", "-eo", "pipefail", "-c", probes + command],
                capture_output=True,
                text=True,
                env=environment,
                cwd=directory,
            )
            log = Path(directory) / "test-output.log"
            result.log = log.read_text() if log.exists() else None
        return result

    def test_one_suite_run_feeds_the_floor_and_both_readme_claims(self):
        result = self.run_unit("1")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = [
            line for line in result.stdout.splitlines() if not line.startswith("test result")
        ]
        self.assertTrue(calls[0].startswith("0:install cargo-llvm-cov "), calls)
        self.assertEqual(
            calls[1:],
            [
                "0:llvm-cov --workspace --locked --no-report",
                "0:llvm-cov report --cobertura --output-path coverage.xml",
                "0:llvm-cov report --json --output-path coverage.json",
                "python3:scripts/check_doc_claims.py --test-log test-output.log "
                "--coverage-json coverage.json",
            ],
        )
        self.assertIn("test result: ok. 3 passed", result.log)

    def test_coverage_failure_is_not_hidden_by_the_adapter(self):
        result = self.run_unit("0", coverage_exit=42)
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertNotIn("llvm-cov report", result.stdout)
        self.assertNotIn("python3:", result.stdout)

    def test_a_stale_readme_claim_fails_unit(self):
        result = self.run_unit("0", claims_exit=1)
        self.assertEqual(result.returncode, 1, result.stderr)


if __name__ == "__main__":
    unittest.main()

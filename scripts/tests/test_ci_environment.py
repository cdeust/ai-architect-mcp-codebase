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
            'cargo() { printf "cargo %s\\n" "$*"; }; '
            'python3() { printf "%s\\n" "$*"; }; '
            'probe_windows_compiler_http() { printf "jhipster %s\\n" "$*"; }; main'
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            [
                "cargo test --release --locked --test repo_path_identity --test artifact_bootstrap",
                "cargo test --release --locked --bin ai-architect-mcp-codebase repo_path_form",
                "cargo run --release --locked --bin ai-architect-mcp-codebase -- install --dry-run",
                "scripts/smoke_binary.py target/release/ai-architect-mcp-codebase.exe",
                "scripts/portable_warm_index.py --binary target/release/ai-architect-mcp-codebase.exe --scratch /unused --require-windows",
                "jhipster target/release/ai-architect-mcp-codebase.exe /unused",
            ],
        )

    def test_windows_rust_compatibility_failure_stops_before_mcp_witnesses(self):
        result = self.run_shell(
            'CI_OS=windows; CI_WORK=/unused; '
            'prepare_windows_openssl() { export RUSTFLAGS="-L native=/unused/shim"; }; '
            'cargo() { '
            '[ "$RUSTFLAGS" = "-L native=/unused/shim" ] || return 65; '
            '[ "$1" = test ] && return 76; echo UNEXPECTED; }; '
            'python3() { printf "%s\\n" "$*"; }; '
            'probe_windows_compiler_http() { echo UNEXPECTED; }; main'
        )
        self.assertEqual(result.returncode, 76)
        self.assertEqual(result.stdout, "")

    def test_windows_handler_compatibility_failure_stops_before_build_and_probes(self):
        result = self.run_shell(
            'CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; '
            'cargo() { '
            '[ "$1" = test ] || { echo UNEXPECTED; return 65; }; '
            '[ "$*" != "test --release --locked --bin ai-architect-mcp-codebase repo_path_form" ] '
            '|| return 77; }; '
            'python3() { echo UNEXPECTED; }; '
            'probe_windows_compiler_http() { echo UNEXPECTED; }; main'
        )
        self.assertEqual(result.returncode, 77)
        self.assertEqual(result.stdout, "")

    def test_windows_warm_probe_failure_stops_before_fetching_jhipster(self):
        result = self.run_shell(
            "CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; "
            'cargo() { :; }; '
            'python3() { [ "$1" != scripts/portable_warm_index.py ] || return 74; }; '
            'probe_windows_compiler_http() { echo UNEXPECTED; }; main'
        )
        self.assertEqual(result.returncode, 74)
        self.assertNotIn("UNEXPECTED", result.stdout)

    def test_windows_compiler_http_failure_fails_the_probe(self):
        result = self.run_shell(
            "CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; "
            'cargo() { :; }; python3() { :; }; '
            'probe_windows_compiler_http() { return 73; }; main'
        )
        self.assertEqual(result.returncode, 73)

    def test_windows_compiler_http_fetches_only_the_pinned_checkout(self):
        with tempfile.TemporaryDirectory() as directory:
            result = self.run_shell(
                'git() { printf "git %s\\n" "$*"; }; '
                'python3() { printf "python3 %s\\n" "$*"; }; '
                'probe_windows_compiler_http "/target example.exe" "$1"',
                directory,
            )
        snapshot = "cd6f935f6733d51b7051d1f50d418263ebc0dcd2"
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        self.assertEqual(len(lines), 4, result.stdout)
        self.assertIn(f"https://github.com/jhipster/jhipster-sample-app.git {snapshot}", lines[1])
        self.assertIn(f"-c core.autocrlf=false -c core.longpaths=true checkout -q --detach {snapshot}", lines[2])
        self.assertIn("scripts/smoke_jhipster_http.py --require-windows /target example.exe", lines[3])

    def test_windows_text_attributes_preserve_compiler_offsets(self):
        # #638. A clean checkout can differ from the blob under native CRLF.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def git(*args):
                return subprocess.check_output(
                    ["git", "-C", directory, *args], text=True,
                ).strip()

            git("init", "-q")
            git("config", "core.autocrlf", "false")
            git("config", "core.eol", "lf")
            (root / ".gitattributes").write_bytes(b"*.ts text\n*.java text\n*.cmd text eol=crlf\n")
            names = ("client.ts", "handler.java", "build.cmd")
            for name in names:
                data = b"first\r\nsecond\r\n" if name.endswith(".cmd") else b"first\nsecond\n"
                (root / name).write_bytes(data)
            git("add", ".gitattributes", *names)
            commit = git("-c", "user.name=fixture", "-c", "user.email=test@example.org",
                         "commit-tree", git("write-tree"), "-m", "text attributes")
            git("read-tree", "--empty")
            for name in (".gitattributes", *names):
                (root / name).unlink()
            git("config", "core.eol", "crlf")
            result = self.run_shell('checkout_compiler_sources "$1" "$2"', directory, commit)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(git("status", "--porcelain"), "")
            for name in names[:2]:
                self.assertEqual((root / name).read_bytes(), b"first\nsecond\n")
            self.assertEqual((root / "build.cmd").read_bytes(), b"first\r\nsecond\r\n")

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

    # Every call, in order. A cargo call shows CARGO_INCREMENTAL and the two
    # lbug/zstd build variables before the colon.
    TRACE = [
        "sudo apt-get update -qq",
        "sudo apt-get install -y --no-install-recommends libzstd-dev pkg-config cmake",
        "rustup component add llvm-tools-preview",
        "0 1 1:install cargo-llvm-cov --locked --version ^0.8",
        # `--no-report` turns off cargo-llvm-cov's own clean, and the cache
        # restores target/: without this, an earlier run's profraw data and
        # test binaries are counted with this run's (ci.yml run 101848229453:
        # 89.83 % against 91.20 % on a Cargo.lock-only change).
        "0 1 1:llvm-cov clean --workspace --locked",
        "0 1 1:llvm-cov --workspace --locked --no-report",
        "0 1 1:llvm-cov report --cobertura --output-path coverage.xml",
        "0 1 1:llvm-cov report --json --output-path coverage.json",
        "python3 scripts/check_doc_claims.py --test-log test-output.log "
        "--coverage-json coverage.json",
    ]

    def run_unit(self, inherited_incremental="1", fail_on=""):
        environment = os.environ.copy()
        environment["CARGO_INCREMENTAL"] = inherited_incremental
        environment["FAIL_ON"] = fail_on
        command = json.loads((SCRIPT.parents[1] / "ci.json").read_text())["unit"]
        # Probe the actual adapter's environment and failure propagation without
        # installing packages or compiling the workspace in a Python unit test.
        # The call equal to FAIL_ON exits 2.
        probes = """
        record() {
            printf '%s\\n' "$1"
            if [ "$1" = "$FAIL_ON" ]; then return 2; fi
        }
        sudo() { record "sudo $*"; }
        rustup() { record "rustup $*"; }
        cargo() {
            record "$CARGO_INCREMENTAL ${LBUG_BUILD_FROM_SOURCE:-} ${ZSTD_SYS_USE_PKG_CONFIG:-}:$*" || return
            if [ "$1 $2" = "llvm-cov --workspace" ]; then
                echo "test result: ok. 3 passed; 0 failed"
            fi
        }
        python3() { record "python3 $*"; }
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
        result.calls = [
            line for line in result.stdout.splitlines() if not line.startswith("test result")
        ]
        return result

    def test_one_clean_suite_run_feeds_the_floor_and_both_readme_claims(self):
        result = self.run_unit("1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.calls, self.TRACE)
        self.assertIn("test result: ok. 3 passed", result.log)

    def test_every_failing_call_stops_unit_where_it_fails(self):
        for index, call in enumerate(self.TRACE):
            with self.subTest(call=call):
                result = self.run_unit("0", fail_on=call)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(result.calls, self.TRACE[: index + 1])


if __name__ == "__main__":
    unittest.main()

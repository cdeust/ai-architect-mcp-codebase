"""Exercise environment setup without compiling Rust or claiming native OS proof."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "ci_environment.sh"
# A stand-in for python3. What starts a command that asks starts it here too, and says so; the rest is the test's.
PYTHON = (
    'python3() { if [ "${*:1:3}" = "-I scripts/ci_start.py scripts/ci_silence.py" ]; then '
    'shift 3; printf "asks: "; "$@"; else program "$@"; fi; }; program() { :; }; '
)


class EnvironmentTests(unittest.TestCase):
    def run_shell(self, command, *arguments):
        environment = os.environ.copy()
        environment.pop("ZSTD_SYS_USE_PKG_CONFIG", None)
        return subprocess.run(
            [
                "bash",
                "-c",
                'source "$1"; shift; ' + PYTHON + command,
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

    def test_linux_links_the_system_zstd_for_the_exact_cargo_probe(self):
        # The cargo stub is a separate process, not a shell function: only an
        # exported variable reaches it, so a dropped `export` fails this test.
        with tempfile.TemporaryDirectory() as directory:
            stub = Path(directory) / "cargo"
            stub.write_text(
                '#!/usr/bin/env bash\nprintf "Z=%s\\n%s\\n" '
                '"${ZSTD_SYS_USE_PKG_CONFIG:-}" "$*"\n'
            )
            stub.chmod(0o755)
            result = self.run_shell(
                'PATH="$1:$PATH"; CI_OS=linux; CI_WORK=/unused; '
                'sudo() { printf "%s\\n" "$*"; }; '
                'program() { printf "python3 %s\\n" "$*"; }; main',
                directory,
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            [
                "asks: sh -c apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config",
                "asks: Z=1",
                "fetch --locked",
                "Z=1",
                "run --release --locked --bin ai-architect-mcp-codebase -- install --dry-run",
                "python3 scripts/smoke_binary.py target/release/ai-architect-mcp-codebase",
            ],
        )

    def test_windows_starts_the_exe_it_built(self):
        result = self.run_shell(
            "CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; "
            'cargo() { printf "cargo %s\\n" "$*"; }; '
            'program() { printf "%s\\n" "$*"; }; '
            'probe_windows_compiler_http() { printf "jhipster %s\\n" "$*"; }; main'
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            [
                "asks: cargo fetch --locked",
                "cargo test --release --locked --test repo_path_identity --test artifact_bootstrap",
                "cargo test --release --locked --lib repo_path_form",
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
            '[ "$1" = fetch ] && return 0; '
            '[ "$1" = test ] && return 76; echo UNEXPECTED; }; '
            'program() { printf "%s\\n" "$*"; }; '
            'probe_windows_compiler_http() { echo UNEXPECTED; }; main'
        )
        self.assertEqual(result.returncode, 76)
        self.assertEqual(result.stdout, "asks: ")

    def test_windows_handler_compatibility_failure_stops_before_build_and_probes(self):
        result = self.run_shell(
            'CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; '
            'cargo() { '
            '[ "$1" = fetch ] && return 0; '
            '[ "$1" = test ] || { echo UNEXPECTED; return 65; }; '
            '[ "$*" != "test --release --locked --lib repo_path_form" ] '
            '|| return 77; }; '
            'program() { echo UNEXPECTED; }; '
            'probe_windows_compiler_http() { echo UNEXPECTED; }; main'
        )
        self.assertEqual(result.returncode, 77)
        self.assertEqual(result.stdout, "asks: ")

    def test_windows_warm_probe_failure_stops_before_fetching_jhipster(self):
        result = self.run_shell(
            "CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; "
            'cargo() { :; }; '
            'program() { [ "$1" != scripts/portable_warm_index.py ] || return 74; }; '
            'probe_windows_compiler_http() { echo UNEXPECTED; }; main'
        )
        self.assertEqual(result.returncode, 74)
        self.assertNotIn("UNEXPECTED", result.stdout)

    def test_windows_compiler_http_failure_fails_the_probe(self):
        result = self.run_shell(
            "CI_OS=windows; CI_WORK=/unused; prepare_windows_openssl() { :; }; "
            'cargo() { :; }; '
            'probe_windows_compiler_http() { return 73; }; main'
        )
        self.assertEqual(result.returncode, 73)

    def test_windows_compiler_http_fetches_only_the_pinned_checkout(self):
        with tempfile.TemporaryDirectory() as directory:
            result = self.run_shell(
                'git() { printf "git %s\\n" "$*"; }; '
                'program() { printf "python3 %s\\n" "$*"; }; '
                'probe_windows_compiler_http "/target example.exe" "$1"',
                directory,
            )
        snapshot = "cd6f935f6733d51b7051d1f50d418263ebc0dcd2"
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        self.assertEqual(len(lines), 4, result.stdout)
        self.assertEqual(lines[1][:9], "asks: git")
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
            'CI_OS=macos; CI_WORK=/unused; cargo() { :; }; program() { return 7; }; main'
        )
        self.assertEqual(result.returncode, 7)

    def test_linux_apt_failure_stops_before_cargo(self):
        result = self.run_shell(
            "CI_OS=linux; CI_WORK=/unused; "
            # An `|| true` after it would let cargo run and fail this test.
            'sudo() { return 100; }; '
            "cargo() { echo UNREACHABLE; }; main"
        )
        self.assertEqual(result.returncode, 100)
        self.assertNotIn("UNREACHABLE", result.stdout)

    def test_macos_preserves_the_cargo_failure(self):
        result = self.run_shell(
            "CI_OS=macos; CI_WORK=/unused; "
            'cargo() { test -z "${ZSTD_SYS_USE_PKG_CONFIG:-}"; return 42; }; main'
        )
        self.assertEqual(result.returncode, 42)

    def test_unknown_platform_never_runs_cargo(self):
        result = self.run_shell(
            "CI_OS=unknown; CI_WORK=/unused; cargo() { echo UNREACHABLE; }; main"
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("UNREACHABLE", result.stdout)


if __name__ == "__main__":
    unittest.main()

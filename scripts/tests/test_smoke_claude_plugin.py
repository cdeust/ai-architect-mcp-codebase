"""Installation checks bind the exact binary release to its actual tool catalog."""

import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "smoke", Path(__file__).resolve().parents[1] / "smoke_claude_plugin.py"
)
smoke = importlib.util.module_from_spec(SPEC)
with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
    SPEC.loader.exec_module(smoke)
    import check_distribution_identity as identity


class DistributionIdentityTests(unittest.TestCase):
    """The shipped Bash entrypoint retains the distribution trust boundaries."""

    def check_with_manifest(self, path, value):
        original = identity.load
        with patch.object(
            identity,
            "load",
            side_effect=lambda name: value if name == path else original(name),
        ):
            identity.main()

    def test_shipped_manifest_and_release_pins_pass_full_identity_check(self):
        identity.main()

    def test_launcher_rejects_alternate_commands_paths_and_extra_arguments(self):
        launcher = "${CLAUDE_PLUGIN_ROOT}/bin/launch-plugin.sh"
        configurations = (
            {"command": launcher, "args": []},
            {"command": "sh", "args": [launcher]},
            {"command": "bash", "args": []},
            {"command": "bash", "args": [launcher, "--profile", "core"]},
            {"command": "bash", "args": ["${CLAUDE_PLUGIN_ROOT}/bin/other.sh"]},
            {"command": "bash", "args": ["-c", launcher]},
        )
        for configuration in configurations:
            with (
                self.subTest(configuration=configuration),
                self.assertRaisesRegex(
                    SystemExit, "Claude MCP launcher contract drifted"
                ),
            ):
                self.check_with_manifest(
                    ".mcp.json", {"mcpServers": {"ai-architect": configuration}}
                )

    def test_launcher_rejects_additional_configuration_fields(self):
        manifest = identity.load(".mcp.json")
        manifest["mcpServers"]["ai-architect"]["env"] = {"AP_PROFILE": "core"}
        with self.assertRaisesRegex(SystemExit, "configuration keys"):
            self.check_with_manifest(".mcp.json", manifest)

    def test_repository_trust_anchor_remains_required(self):
        manifest = identity.load(".claude-plugin/plugin.json")
        manifest["repository"] = "https://github.com/untrusted/package"
        with self.assertRaisesRegex(SystemExit, "repository trust anchor drifted"):
            self.check_with_manifest(".claude-plugin/plugin.json", manifest)

    def test_release_package_version_remains_bound_to_plugin(self):
        manifest = identity.load("server.json")
        manifest["packages"][0]["version"] = "0.0.0"
        with self.assertRaisesRegex(SystemExit, "public version declarations drifted"):
            self.check_with_manifest("server.json", manifest)


class SmokeTests(unittest.TestCase):
    def test_source_catalog_is_local_and_never_downloads(self):
        with patch.object(smoke, "urlopen", side_effect=AssertionError("network")):
            names = smoke.expected_tools(smoke.ROOT, "0.14.0", installed=False)
        self.assertIn("check_doc_claims", names)
        self.assertEqual(len(names), len(set(names)))

    def test_installed_catalog_uses_exact_release_not_head(self):
        source = (
            b'const FULL_TOOL_NAMES: [&str; 2] = ["health_check", "released_tool"];'
        )
        with patch.object(smoke, "urlopen", return_value=io.BytesIO(source)) as fetch:
            names = smoke.expected_tools(smoke.ROOT, "0.14.0", installed=True)
        self.assertEqual(names, {"health_check", "released_tool"})
        self.assertEqual(
            fetch.call_args.args,
            (
                "https://raw.githubusercontent.com/cdeust/ai-architect-mcp-codebase/v0.14.0/src/tool_profile.rs",
            ),
        )

    def test_release_catalog_network_failure_is_not_a_fallback(self):
        with patch.object(smoke, "urlopen", side_effect=OSError("offline")):
            with self.assertRaisesRegex(SystemExit, "release catalog.*offline"):
                smoke.expected_tools(smoke.ROOT, "0.14.0", installed=True)

    def test_bad_versions_never_reach_network(self):
        for version in (
            "../main",
            "0.14",
            "v0.14.0",
            "0.14.0/evil",
            "0.14.0-01",
            "0.14.0-rc..1",
            "0.14.0+",
            "01.14.0",
        ):
            with (
                self.subTest(version=version),
                patch.object(smoke, "urlopen") as fetch,
                self.assertRaisesRegex(SystemExit, "version"),
            ):
                smoke.expected_tools(smoke.ROOT, version, installed=True)
            fetch.assert_not_called()

    def test_catalog_requires_the_declared_unique_names(self):
        for source in (
            "not a catalog",
            'const FULL_TOOL_NAMES: [&str; 2] = ["a"];',
            'const FULL_TOOL_NAMES: [&str; 2] = ["a", "a"];',
        ):
            with (
                self.subTest(source=source),
                patch.object(
                    smoke, "urlopen", return_value=io.BytesIO(source.encode())
                ),
                self.assertRaises(SystemExit),
            ):
                smoke.expected_tools(smoke.ROOT, "0.14.0", installed=True)

    def test_same_count_wrong_tool_and_duplicates_fail(self):
        for names in (["health_check", "wrong"], ["health_check", "health_check"]):
            with (
                self.subTest(names=names),
                self.assertRaisesRegex(SystemExit, "tool surface"),
            ):
                smoke.check_tools(
                    [{"name": n} for n in names], {"health_check", "expected"}
                )
        smoke.check_tools(
            [{"name": "expected"}, {"name": "health_check"}],
            {"health_check", "expected"},
        )

    def test_windows_launches_shell_script_through_bash_without_shell_true(self):
        server = {
            "command": "bash",
            "args": ["${CLAUDE_PLUGIN_ROOT}/bin/launch-plugin.sh", "space argument"],
        }
        with patch.object(
            smoke.shutil, "which", return_value="C:/Program Files/Git/bin/bash.exe"
        ):
            command = smoke.launcher_command(
                server, Path("/plugin with spaces"), windows=True
            )
        self.assertEqual(
            command,
            [
                "C:/Program Files/Git/bin/bash.exe",
                "/plugin with spaces/bin/launch-plugin.sh",
                "space argument",
            ],
        )

    def test_missing_bash_fails_and_posix_preserves_manifest_command(self):
        server = {
            "command": "bash",
            "args": ["${CLAUDE_PLUGIN_ROOT}/bin/launch-plugin.sh"],
        }
        with (
            patch.object(smoke.shutil, "which", return_value=None),
            self.assertRaisesRegex(SystemExit, "Bash"),
        ):
            smoke.launcher_command(server, Path("/plugin"), windows=True)
        self.assertEqual(
            smoke.launcher_command(server, Path("/plugin"), windows=False),
            ["bash", "/plugin/bin/launch-plugin.sh"],
        )

    def test_health_requires_status_and_catalog_count(self):
        good = {
            "result": {
                "content": [{"text": json.dumps({"status": "ok", "tools_count": 2})}]
            }
        }
        smoke.check_health(good, 2)
        for result in (
            {"error": {"message": "failed"}},
            {"result": {"isError": True}},
            {"result": {"content": [{"text": '{"status":"bad","tools_count":2}'}]}},
            good,
        ):
            with self.subTest(result=result), self.assertRaises(SystemExit):
                smoke.check_health(result, 3)


class SourceCheckoutBuild(unittest.TestCase):
    def fixture(self, base):
        plugin, project = base / "plugin with spaces", base / "project"
        for path, cl in ((plugin, "/DNOMINMAX"), (project, "/DWRONG_PROJECT")):
            (path / ".cargo").mkdir(parents=True)
            (path / ".cargo/config.toml").write_text(f'[env]\nCL = "{cl}"\n')
        for name in ("bin", ".claude-plugin", "src"):
            (plugin / name).mkdir()
        for name in (".git", "Cargo.lock"):
            (plugin / name).touch()
        for name in (
            "Cargo.toml",
            "bin/ensure-binary.sh",
            "bin/launch-plugin.sh",
            ".claude-plugin/plugin.json",
        ):
            shutil.copy2(smoke.ROOT / name, plugin / name)
        tools = base / "tools"
        tools.mkdir()
        (tools / "uname").write_text("#!/bin/sh\necho MINGW64_NT-10.0\n")
        (tools / "cargo").write_text(
            "#!/bin/sh\nset -eu\n"
            'test "$*" = "build --release --quiet"\n'
            "grep -Fq /DNOMINMAX .cargo/config.toml\n"
            'printf "%s\\n" "$PWD" >> "$BUILD_LOG"\n'
            "mkdir -p target/release\n"
            'printf "#!/bin/sh\\npwd\\n" > target/release/ai-architect-mcp-codebase.exe\n'
            "chmod +x target/release/ai-architect-mcp-codebase.exe\n"
        )
        for tool in tools.iterdir():
            tool.chmod(0o755)
        return (
            plugin,
            project,
            {
                **os.environ,
                "CLAUDE_PLUGIN_ROOT": str(plugin),
                "AI_ARCHITECT_SOURCE_CHECKOUT": "1",
                "PATH": f"{tools}{os.pathsep}{os.environ['PATH']}",
                "BUILD_LOG": str(base / "builds"),
            },
        )

    def test_build_uses_checkout_config_and_server_keeps_callers_directory(self):
        with tempfile.TemporaryDirectory() as directory:
            plugin, project, env = self.fixture(Path(directory).resolve())
            command = ["bash", str(plugin / "bin/launch-plugin.sh")]
            for builds in (1, 1, 2):
                if builds == 2:
                    # Only the config is newer than the existing binary.
                    binary = plugin / "target/release/ai-architect-mcp-codebase.exe"
                    for name in ("src", "Cargo.lock", "Cargo.toml"):
                        os.utime(plugin / name, (0, 0))
                    os.utime(binary, (0, 0))
                result = subprocess.run(
                    command, cwd=project, env=env, capture_output=True, text=True
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(Path(result.stdout.strip()).resolve(), project)
                lines = Path(env["BUILD_LOG"]).read_text().splitlines()
                self.assertEqual(
                    [Path(cwd).resolve() for cwd in lines], [plugin] * builds
                )

    def test_live_mount_does_not_build_in_the_marketplace_cache(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory).resolve()
            cache, checkout, env = self.fixture(base)
            (cache / ".git").unlink()
            (checkout / ".git").touch()
            binary = checkout / "built binary.exe"
            binary.write_text("#!/bin/sh\npwd\n")
            binary.chmod(0o755)
            os.utime(binary, (0, 0))
            link = cache / "target/release/ai-architect-mcp-codebase.exe"
            link.parent.mkdir(parents=True)
            link.symlink_to(binary)
            cmd = ["bash", str(cache / "bin/launch-plugin.sh")]
            for state in ("executable", "non-executable", "missing"):
                with self.subTest(state=state):
                    if state == "non-executable":
                        binary.chmod(0o644)
                    elif state == "missing":
                        binary.unlink()
                    result = subprocess.run(
                        cmd, cwd=checkout, env=env, capture_output=True, text=True
                    )
                    self.assertIn("live-mounted dev symlink", result.stderr)
                    self.assertFalse(Path(env["BUILD_LOG"]).exists())
                    if state == "executable":
                        self.assertEqual(result.returncode, 0, result.stderr)
                        self.assertEqual(
                            Path(result.stdout.strip()).resolve(), checkout
                        )
                    else:
                        self.assertEqual(result.returncode, 1, result.stderr)
                        self.assertIn("missing or not executable", result.stderr)
                        self.assertEqual(result.stdout, "")


if __name__ == "__main__":
    unittest.main()

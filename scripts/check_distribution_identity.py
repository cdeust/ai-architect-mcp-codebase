#!/usr/bin/env python3
"""Fail when public distribution manifests drift from the canonical identity."""

from __future__ import annotations

import json
import re
import tomllib
from pathlib import Path

from bootstrap_pins import PINS, digest

ROOT = Path(__file__).resolve().parent.parent
CANONICAL = "ai-architect-mcp-codebase"
EXPECTED_REPOSITORY = "https://github.com/cdeust/ai-architect-mcp-codebase"
# Deliberately duplicated from the contract: this is a revocation freeze, not
# another derived source. Any history addition requires an explicit gate edit.
REVOKED_PREFIXES = [
    "mcp__plugin_automatised-pipeline_ai-architect__",
    "mcp__plugin_automatised-pipeline_automatised-pipeline__",
    "mcp__plugin_ai-architect-codebase_ai-architect__",
]


def load(path: str) -> dict:
    return json.loads((ROOT / path).read_text(encoding="utf-8"))


def require(condition: bool, message: str) -> None:
    if not condition:
        raise SystemExit(message)


def check_public_identity() -> tuple[dict, str, int]:
    """Post: the public names, contract and MCP launcher agree; returns the plugin manifest,
    the derived tool prefix and the number of name declarations checked."""
    contract = load("mcp-contract.json")
    claude_plugin = load(".claude-plugin/plugin.json")
    claude_marketplace = load(".claude-plugin/marketplace.json")
    plugin_name = claude_plugin["name"]
    marketplace_name = claude_marketplace["name"]
    mcp_servers = load(".mcp.json")["mcpServers"]
    server_keys = list(mcp_servers)
    require(len(server_keys) == 1, f"expected one Claude MCP server key, got {server_keys}")
    server_key = server_keys[0]
    server_config = mcp_servers[server_key]
    require(
        set(server_config) == {"command", "args"},
        f"unexpected Claude MCP server configuration keys: {sorted(server_config)}",
    )
    # Source: .mcp.json, commit 265a62e: Bash runs the shipped launcher on
    # Windows as well as POSIX; the script itself receives no arguments.
    require(
        server_config["command"] == "bash"
        and server_config["args"] == ["${CLAUDE_PLUGIN_ROOT}/bin/launch-plugin.sh"],
        "Claude MCP launcher contract drifted",
    )
    derived_prefix = f"mcp__plugin_{plugin_name}_{server_key}__"

    assertions = {
        "manifest.json": load("manifest.json")["name"],
        ".claude-plugin/plugin.json": plugin_name,
        ".claude-plugin/marketplace.json plugin": claude_marketplace["plugins"][0]["name"],
        ".agents/plugins/marketplace.json": load(".agents/plugins/marketplace.json")["plugins"][0]["name"],
        "Codex plugin.json": load("plugins/ai-architect-mcp-codebase/.codex-plugin/plugin.json")["name"],
        "gemini-extension.json": load("gemini-extension.json")["name"],
    }
    wrong = {where: value for where, value in assertions.items() if value != CANONICAL}
    require(not wrong, f"non-canonical public identities: {wrong}")
    require(marketplace_name == f"{CANONICAL}-marketplace", "wrong Claude marketplace name")
    require(contract["schema_version"] == 1, "unsupported MCP contract schema")
    require(claude_plugin["repository"] == EXPECTED_REPOSITORY, "Claude plugin repository trust anchor drifted")
    require(contract["distribution"] == CANONICAL, "contract distribution drifted")
    require(contract["claude_plugin"] == plugin_name, "contract plugin drifted")
    require(contract["claude_marketplace"] == marketplace_name, "contract marketplace drifted")
    require(contract["mcp_server"] == server_key, "contract server key drifted")
    require(contract["claude_tool_prefix"] == derived_prefix, "contract tool prefix drifted")
    require(contract["revoked_claude_tool_prefixes"] == REVOKED_PREFIXES, "revoked prefixes drifted")
    require(derived_prefix not in REVOKED_PREFIXES, "canonical prefix is marked revoked")
    return claude_plugin, derived_prefix, len(assertions)


def check_versions(claude_plugin: dict) -> None:
    """Post: Cargo, the plugin and every public manifest carry one stable version, and the
    bootstrap's release pin names it."""
    claude_marketplace = load(".claude-plugin/marketplace.json")
    cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    require(f'name = "{CANONICAL}"' in cargo, "Cargo package identity drifted")
    cargo_version = re.search(r'^\[package\][\s\S]*?^version\s*=\s*"([^"]+)"', cargo, re.MULTILINE)
    require(cargo_version is not None, "Cargo package version missing")
    plugin_version = claude_plugin["version"]
    require(re.fullmatch(r"\d+\.\d+\.\d+", plugin_version) is not None, "plugin version is not stable SemVer")
    require(plugin_version == cargo_version.group(1), "Claude plugin and Cargo versions differ")
    version_assertions = {
        "manifest.json": load("manifest.json")["version"],
        ".claude-plugin/marketplace.json metadata": claude_marketplace["metadata"]["version"],
        ".claude-plugin/marketplace.json plugin": claude_marketplace["plugins"][0]["version"],
        "Codex plugin.json": load("plugins/ai-architect-mcp-codebase/.codex-plugin/plugin.json")["version"],
        "gemini-extension.json": load("gemini-extension.json")["version"],
        "server.json": load("server.json")["version"],
        "server.json package": load("server.json")["packages"][0]["version"],
    }
    wrong_versions = {where: value for where, value in version_assertions.items() if value != plugin_version}
    require(not wrong_versions, f"public version declarations drifted: {wrong_versions}")
    bootstrap = (ROOT / "bin/ensure-binary.sh").read_text(encoding="utf-8")
    expected = re.search(r'^EXPECTED_VERSION="([^"]+)"$', bootstrap, re.MULTILINE)
    require(expected is not None and expected.group(1) == plugin_version, "bootstrap release pin drifted")


def check_pins() -> None:
    """Post: each bootstrap digest pin equals the digest of what it pins."""
    bootstrap = (ROOT / "bin/ensure-binary.sh").read_text(encoding="utf-8")
    for path, variable, scope in PINS:
        pinned = re.search(rf'^{variable}="([0-9a-f]{{64}})"$', bootstrap, re.MULTILINE)
        try:
            actual = digest(ROOT, path, scope)
        except ValueError as refused:
            raise SystemExit(f"bootstrap pin {variable} has nothing to pin: {refused}") from None
        require(
            pinned is not None and pinned.group(1) == actual,
            f"bootstrap pin {variable} drifted from {path} ({scope})",
        )


def check_native_engine_pin() -> None:
    """Post: the native release selected by Cargo equals its locked Rust crate."""
    config = tomllib.loads((ROOT / ".cargo/config.toml").read_text(encoding="utf-8"))
    pinned = config.get("env", {}).get("LBUG_VERSION")
    for path in ("Cargo.lock", "fuzz/Cargo.lock"):
        lock = tomllib.loads((ROOT / path).read_text(encoding="utf-8"))
        versions = [entry["version"] for entry in lock["package"] if entry["name"] == "lbug"]
        require(len(versions) == 1, f"{path} must identify one lbug version")
        require(
            pinned == versions[0],
            f"LBUG_VERSION must pin {path} lbug {versions[0]}, got {pinned!r}",
        )


def main() -> None:
    claude_plugin, derived_prefix, declared = check_public_identity()
    check_versions(claude_plugin)
    check_pins()
    check_native_engine_pin()
    print(f"DISTRIBUTION IDENTITY OK: {CANONICAL} across {declared + 2} declarations; Claude prefix {derived_prefix}")


if __name__ == "__main__":
    main()

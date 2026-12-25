#!/usr/bin/env python3
"""Marketplace pin-staleness gate. CANONICAL COPY: cdeust/Cortex.

Exit codes: 0 nothing stale (a NOTICE says that the registry waits for the release of
this version), 1 a failure, 2 error. What nobody could verify is a failure too: the
MCP registry, and the version and the commit of a plugin of another repository. SILENCE
is the last line when all that failed did so for want of an answer.

source: ADR-0714"""

from __future__ import annotations

import json
import sys
from pathlib import Path

# source: ADR-0714
_scripts_dir = str(Path(__file__).resolve().parent)
if _scripts_dir not in sys.path:
    sys.path.insert(0, _scripts_dir)

from ci_no_answer import SILENCE  # noqa: E402
from marketplace_pins_github import (  # noqa: E402
    REPOSITORY,
    check_github_pin,
    check_pin_sha,
)
from marketplace_pins_github import UNANSWERED as PIN_UNANSWERED  # noqa: E402
from marketplace_pins_manifests import check_root_manifests  # noqa: E402
from marketplace_pins_registry import (  # noqa: E402
    check_registry_surface,
    check_registry_version,
    check_server_json_schema,
)
from marketplace_pins_registry import UNANSWERED as REGISTRY_UNANSWERED  # noqa: E402
from marketplace_pins_self import FROZEN_PINS, check_self_pin  # noqa: E402
from marketplace_pins_semver import (  # noqa: E402
    compare_versions,
    latest_local_tag,
    parse_semver,
    tags_between,
)

__all__ = [
    "FROZEN_PINS",
    "check_github_pin",
    "check_pin_sha",
    "check_root_manifests",
    "check_registry_surface",
    "check_registry_version",
    "check_server_json_schema",
    "check_self_pin",
    "compare_versions",
    "latest_local_tag",
    "main",
    "parse_semver",
    "tags_between",
]

# How the failures begin for which the same run can pass later.
UNANSWERED = (PIN_UNANSWERED, REGISTRY_UNANSWERED)

MARKETPLACE = Path(__file__).resolve().parent.parent / ".claude-plugin/marketplace.json"


# source: ADR-0714
KNOWN_TYPED_SOURCES = frozenset({"npm", "url", "git-subdir"})


def _check_github_source_pin(name: str, pin: str, source: dict) -> list[str]:
    """The `source.get("source") == "github"` branch of `_check_plugin_pin`,
    split out to keep the caller under the §4.2 method-size cap.
    """
    repo, sha = source.get("repo"), source.get("sha")
    if not isinstance(repo, str) or not REPOSITORY.fullmatch(repo):
        return [
            f"UNRECOGNIZED_SOURCE: {name}: source {source!r} names no repository of "
            f"GitHub as owner/name"
        ]
    # A pin may name an exact commit as well as a version, or alone. Both are
    # delivery-gating and they fail independently: #351's sha was
    # unreachable while its version was perfectly current.
    said = [check_github_pin(name, repo, pin)] if pin else []
    if sha:
        said.append(check_pin_sha(name, repo, str(sha)))
    return [failure for failure in said if failure]


def _check_plugin_pin(name: str, pin, source, root: Path):
    """One marketplace entry -> (failures, primary_pin_or_None).

    `primary_pin` is non-None only for the entry whose local source is the
    repo root itself ("./") — the one whose version the root manifests
    (server.json/manifest.json) and the public registry are checked against.
    """
    pin = "" if pin is None else pin
    if pin == "" and not (isinstance(source, dict) and source.get("sha")):
        # Nothing is pinned: what is installed has the version of its own manifest.
        return [], None
    if not isinstance(pin, str):
        return [f"PIN_NOT_TEXT: {name}: the version {pin!r} is no text"], None
    if isinstance(source, str):
        primary = pin if source.strip("/") in ("", ".") else None
        return check_self_pin(name, source, pin, root), primary
    if not isinstance(source, dict):
        failure = (
            f"UNRECOGNIZED_SOURCE: {name}: source {source!r} is neither a local-"
            f"path string nor a source object"
        )
        return [failure], None
    source_type = source.get("source")
    if source_type == "github":
        return _check_github_source_pin(name, pin, source), None
    if source_type in KNOWN_TYPED_SOURCES:
        failure = (
            f"UNVERIFIED_SOURCE_TYPE: {name}: source type {source_type!r} "
            f"is schema-legal but this gate has no checker for it — add "
            f"one (see marketplace_pins_github.py for the github-source "
            f"pattern) before relying on this pin's currency"
        )
        return [failure], None
    failure = (
        f"UNRECOGNIZED_SOURCE: {name}: source {source!r} does not match "
        f"any known marketplace source shape (github/npm/url/git-subdir/"
        f"local-path)"
    )
    return [failure], None


def _report(failures: list[str], notices: list[str]) -> int:
    for line in notices:
        print(line)
    for line in failures:
        print(line)
    if failures:
        print(
            f"\n{len(failures)} failure(s). A release is shipped once each place that "
            f"names its version has it: .claude-plugin/marketplace.json, server.json, "
            f"manifest.json and the MCP registry."
        )
        if all(line.startswith(UNANSWERED) for line in failures):
            print(SILENCE)
        return 1
    if notices:
        print("No stale pin found. Each NOTICE says what waits.")
    else:
        print("All marketplace pins current.")
    return 0


def main() -> int:
    if not MARKETPLACE.is_file():
        print(f"ERROR: {MARKETPLACE} not found", file=sys.stderr)
        return 2
    root = MARKETPLACE.parent.parent
    data = json.loads(MARKETPLACE.read_text())
    failures: list[str] = []
    notices: list[str] = []
    primary_pin = ""
    for plugin in data.get("plugins", []):
        name, source = plugin.get("name", "?"), plugin.get("source")
        said, primary = _check_plugin_pin(name, plugin.get("version"), source, root)
        failures.extend(said)
        if primary:
            primary_pin = primary
    if primary_pin:
        failures.extend(check_root_manifests(root, primary_pin))
        said, notices = check_registry_surface(root, primary_pin)
        failures.extend(said)
    else:
        failures.append(
            "OWN_PIN_MISSING: no entry of marketplace.json gives this repository "
            "('./') a version, so server.json, manifest.json and the MCP registry "
            "are compared with nothing"
        )
    return _report(failures, notices)


if __name__ == "__main__":
    sys.exit(main())

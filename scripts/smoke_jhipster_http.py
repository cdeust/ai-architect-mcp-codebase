#!/usr/bin/env python3
"""Check the supplied HTTP view against a pinned JHipster checkout.

On a Windows runner, use --require-windows and the executable just built for
the ordinary smoke. The facts are frozen compiler outputs, not a local build
of the Angular or Spring application. Each read starts a fresh MCP process.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

SNAPSHOT = "cd6f935f6733d51b7051d1f50d418263ebc0dcd2"
TREE = "331e792eb5c0cfadad6115e68b8e6190f53735ac"
PROFILE = "64a64195c328c5f50ca9e78a127e5ac25465e9e701c33c5c42a42bc934aceebc"
HTTP_DECLARATION = "dc7add0264bebdd676b057fc44dd7ec5e5a10b23ed7fffc65f8dc47dc18e81f4"
SPRING_WEB = "ef4359e641b60aeeb5d3d2cdb0de7d0bad1f37a5f2e47c51b908539475d5f833"
ASSET_SHA = {
    "angular.json": "cce6ce559aa084e49331dc49d8b521085208e5b3e17d65dc87a7fbd049660316",
    "spring.jsonl": "ed9fbefa3b99f8785568ca9f0ee538e89f8dbad77f1847b762f64041165fcf06",
}
FRONTEND, BACKEND = "src/main/webapp", "src/main/java"
CLIENT = FRONTEND + "/app/entities/label/service/label.service.ts"
HANDLER = BACKEND + "/io/github/jhipster/sample/web/rest/LabelResource.java"
SOURCE_SHA = {
    CLIENT: "71c2096475d0ef975454eed3b42bb43fdd65e6e48900e895a7e69dd35ebf0b1b",
    HANDLER: "135636423e0b1ddb02b5e75373a3a47b6e7fa8a7465fe65d897b4dee261b474a",
}
EXPECTED = {
    ("GET", "/api/labels"): (
        CLIENT + "::LabelService::query::call@47:11#1770-1853",
        HANDLER + "::LabelResource::getAllLabels#61",
        47, 172, [1770, 1853], [7293, 7449],
    ),
    ("POST", "/api/labels"): (
        CLIENT + "::LabelService::create::call@34:11#1336-1383",
        HANDLER + "::LabelResource::createLabel#2",
        34, 66, [1336, 1383], [2381, 2954],
    ),
}
FIELDS = ("client_id", "handler_id", "client_line", "handler_start_line",
          "client_utf8", "handler_utf8")
OUTPUTS = ("graph", "graph.analysis_seal.json", "file_manifest.json", "meta.json")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(repo, *args):
    return subprocess.check_output(
        ["git", "-C", str(repo), "-c", "core.fsmonitor=false", *args],
        encoding="utf-8", timeout=60,
    ).strip()


def check_checkout(repo):
    require(git(repo, "rev-parse", "HEAD") == SNAPSHOT, "wrong JHipster commit")
    require(git(repo, "rev-parse", "HEAD^{tree}") == TREE, "wrong JHipster tree")
    require(not git(repo, "status", "--porcelain"), "JHipster checkout is dirty")
    for path, digest in SOURCE_SHA.items():
        require(sha(repo / path) == digest, f"source bytes differ: {path}")


def request(i, method, params):
    item = {"jsonrpc": "2.0", "method": method, "params": params}
    if i is not None:
        item["id"] = i
    return item


def session(binary, repo, state, call, *, catalog=False):
    items = [
        request(1, "initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                                 "clientInfo": {"name": "jhipster-http-ci", "version": "1"}}),
        request(None, "notifications/initialized", {}),
    ]
    if catalog:
        items.append(request(2, "tools/list", {}))
    items.append(request(3, "tools/call", call))
    home = state / "mcp-home"
    home.mkdir(exist_ok=True)
    env = dict(os.environ, HOME=str(home), USERPROFILE=str(home), XDG_CACHE_HOME=str(home))
    run = subprocess.run(
        [str(binary), "--profile", "core", "--read-only-repo", "--state-dir", str(state)],
        cwd=repo, env=env, input="\n".join(map(json.dumps, items)) + "\n",
        capture_output=True, encoding="utf-8", timeout=240, check=False,
    )
    require(run.returncode == 0, f"MCP exited {run.returncode}: {run.stderr}")
    by_id = {}
    for line in run.stdout.splitlines():
        item = json.loads(line)
        if "id" in item:
            require(item["id"] not in by_id, f"duplicate RPC id: {item['id']}")
            by_id[item["id"]] = item
    require("result" in by_id.get(1, {}), "MCP did not initialize")
    if catalog:
        tools = by_id[2]["result"]["tools"]
        query = next(tool for tool in tools if tool["name"] == "query_graph")
        require("compiler-http" in query["inputSchema"]["properties"]["graph"]["enum"],
                "compiler HTTP view is missing from the catalog")
    result = by_id[3]["result"]
    require(not result.get("isError"), f"MCP call refused: {result}")
    return result.get("structuredContent") or json.loads(result["content"][0]["text"])


def check_view(binary, repo, state, before, facts, *, stale=False):
    """A read may report supplied evidence. It may never grant approval or mutate the index."""
    result = session(binary, repo, state, {
        "name": "query_graph", "arguments": {
            "graph_path": str(state / "graph"), "graph": "compiler-http",
            "compiler_http": facts,
        },
    }, catalog=not stale)
    require({name: sha(state / name) for name in OUTPUTS} == before, "HTTP view changed index bytes")
    require(result["authority"] == "compiler_facts_supplied_routing_not_attested"
            and result["approval_binding"] == "none", "HTTP evidence authority changed")
    if stale:
        require(result["status"] == "unknown" and result["reason"] == "snapshot_or_manifest_mismatch"
                and "correlation" not in result, f"stale evidence escaped: {result}")
        return
    require(result["status"] == "ok", f"HTTP view refused: {result}")
    correlation = result["correlation"]
    require(correlation["snapshot"] == SNAPSHOT
            and correlation["manifest_sha256"] == before["file_manifest.json"],
            "HTTP view names a different index")
    matches = correlation["matches"]
    actual = {(m["verb"], m["path"]): tuple(m[key] for key in FIELDS) for m in matches}
    require(len(matches) == len(EXPECTED) and actual == EXPECTED, f"unexpected matches: {actual}")


def witness(binary, repo, fixtures, state):
    check_checkout(repo)
    docs = {}
    for name, digest in ASSET_SHA.items():
        file = fixtures / name
        require(sha(file) == digest, f"supplied fact bytes differ: {name}")
        docs[name] = file.read_bytes().decode("utf-8")
    indexed = session(binary, repo, state, {
        "name": "analyze_codebase",
        "arguments": {"path": str(repo), "output_dir": str(state), "full": True,
                      "dependency_scope": "none"},
    })
    require(indexed.get("status") == "ok", f"analysis did not finish: {indexed}")
    before = {name: sha(state / name) for name in OUTPUTS}
    require(json.loads((state / "meta.json").read_bytes())["commit_sha"] == SNAPSHOT,
            "graph records a different snapshot")
    seal = json.loads((state / "graph.analysis_seal.json").read_bytes())
    require(seal["manifest_sha256"] == before["file_manifest.json"],
            "analysis seal does not match the manifest")
    facts = {
        "snapshot": SNAPSHOT, "manifest_sha256": before["file_manifest.json"],
        "profile_sha256": PROFILE, "http_declaration_sha256": HTTP_DECLARATION,
        "spring_web_sha256": SPRING_WEB, "frontend": FRONTEND, "backend": BACKEND,
        "angular_facts_sha256": ASSET_SHA["angular.json"],
        "spring_facts_sha256": ASSET_SHA["spring.jsonl"],
        "angular_facts_json": docs["angular.json"], "spring_facts_jsonl": docs["spring.jsonl"],
    }
    check_view(binary, repo, state, before, facts)
    for field in ("snapshot", "manifest_sha256"):
        changed = ("1" if facts[field][0] == "0" else "0") + facts[field][1:]
        check_view(binary, repo, state, before, {**facts, field: changed}, stale=True)
    check_checkout(repo)
    print("JHIPSTER HTTP OK: exact GET 47->172 and POST 34->66, no extras; "
          "stale snapshot and manifest refused; sealed graph and all three sidecars unchanged")
    print(f"snapshot={SNAPSHOT} binary_sha256={sha(binary)} "
          f"manifest_sha256={before['file_manifest.json']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-windows", action="store_true")
    parser.add_argument("binary", type=Path)
    parser.add_argument("checkout", type=Path)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("scratch", type=Path)
    args = parser.parse_args()
    binary, checkout, fixtures, scratch = (
        p.resolve(strict=True) for p in (args.binary, args.checkout, args.fixtures, args.scratch)
    )
    if args.require_windows and (os.name != "nt" or sys.platform != "win32" or binary.suffix != ".exe"):
        parser.error("--require-windows requires native Windows Python and a Windows .exe")
    with tempfile.TemporaryDirectory(prefix="jhipster-http-", dir=scratch) as out:
        witness(binary, checkout, fixtures, Path(out))


if __name__ == "__main__":
    main()

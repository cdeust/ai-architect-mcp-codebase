"""Portable stdio oracle; Python 3.11+ stdlib and exact prebuilt Codebase binary."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import queue
import subprocess
import tempfile
import threading
import time

TS = "src/app/service.ts"
JAVA = "src/java/Counter.java"
JAVA_TEXT = "class Counter { int sample() { return 7; } }\n"
BASE = """function before() { return 1; }
function first() { return before(); }
function second() { return before(); }
"""
EDIT = BASE.replace("before", "afterEdit").replace("return 1", "return 200")
PHASES = ("cold", "warm", "clean")
QUERIES = {
    "epoch": "MATCH (m:GraphMarker {id:'repo_path_form'}) RETURN m.value",
    "files": "MATCH (f:File) RETURN f.id ORDER BY f.id",
    "dirs": "MATCH (a:Directory)-[:Contains_Dir_Dir]->(b:Directory) RETURN a.id,b.id ORDER BY a.id,b.id",
    "containment": "MATCH (d:Directory)-[:Contains_Dir_File]->(f:File) RETURN d.id,f.id ORDER BY d.id,f.id",
    "functions": "MATCH (f:Function) RETURN f.id ORDER BY f.id",
    "methods": "MATCH (m:Method) RETURN m.id ORDER BY m.id",
    "sites": "MATCH (c:CallSite) RETURN c.id,c.callee_name ORDER BY c.id",
    "links": "MATCH (a:Function)-[:Calls_Function_Function]->(b:Function) RETURN a.id,b.id ORDER BY a.id,b.id",
}


class Server:
    def __init__(self, binary, repo, scratch, *, profile="core"):
        home = scratch / "home"
        home.mkdir()
        env = dict(os.environ, HOME=str(home), USERPROFILE=str(home),
                   XDG_CACHE_HOME=str(home), XDG_CONFIG_HOME=str(home))
        env.pop("AP_PROFILE", None)
        self.stderr_path = scratch / "stderr.txt"
        self.stderr = self.stderr_path.open("w+", encoding="utf-8")
        try:
            self.process = subprocess.Popen(
                [str(binary), "--profile", profile, "--read-only-repo", "--state-dir", str(scratch)],
                cwd=repo, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=self.stderr, text=True, encoding="utf-8"
            )
        except BaseException:
            self.stderr.close()
            raise
        self.lines = queue.Queue()
        self.id = 0

        def receive():
            try:
                for line in self.process.stdout:
                    self.lines.put(line)
            finally:
                self.lines.put(None)

        self.reader = threading.Thread(target=receive, daemon=True)
        self.reader.start()

    def rpc(self, method, params, notify=False):
        self.id += 1
        envelope = dict(jsonrpc="2.0", method=method, params=params)
        if not notify:
            envelope["id"] = self.id
        print(json.dumps(envelope), file=self.process.stdin, flush=True)
        if notify:
            return None
        deadline = time.monotonic() + 120
        while True:
            line = self.lines.get(timeout=max(0, deadline - time.monotonic()))
            if line is None:
                raise RuntimeError(f"MCP closed before replying to {method}")
            result = json.loads(line)
            if result.get("id") != self.id:
                continue
            assert "error" not in result, result
            return result["result"]

    def call(self, name, **arguments):
        reply = self.rpc("tools/call", dict(name=name, arguments=arguments))
        assert not reply.get("isError"), reply
        return reply.get("structuredContent") or json.loads(reply["content"][0]["text"])

    def close(self):
        try:
            self.process.stdin.close()
            try:
                return self.process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
                raise
        finally:
            self.reader.join(timeout=3)
            self.process.stdout.close()
            self.stderr.close()


def read_rows(server, output):
    return {key: server.call("query_graph", graph_path=str(output / "graph"),
                             query=query, format="tabular")["rows"]
            for key, query in QUERIES.items()}


def validate_graph(rows, names, callee):
    assert rows["epoch"] == [["2"]], rows["epoch"]
    assert rows["files"] == [[name] for name in sorted(names)], rows["files"]
    assert rows["dirs"] == [["src", "src/app"], ["src", "src/java"]], rows["dirs"]
    assert rows["containment"] == [["src/app", TS], ["src/java", JAVA]], rows["containment"]
    assert rows["functions"] == [[TS + "::" + name] for name in sorted([callee, "first", "second"])], rows["functions"]
    assert rows["methods"] == [[JAVA + "::Counter::sample#1"]], rows["methods"]
    expected = [[TS + "::" + caller, TS + "::" + callee] for caller in ["first", "second"]]
    assert rows["links"] == expected, rows["links"]
    text = BASE if callee == "before" else EDIT
    call = callee + "()"
    locations = []
    for line, caller in enumerate(["first", "second"], start=2):
        start = text.index("return " + call, text.index("function " + caller)) + len("return ")
        column = start - text.rfind("\n", 0, start) - 1
        locations.append([f"{TS}::{caller}::call@{line}:{column}#{start}-{start + len(call)}", callee])
    assert rows["sites"] == locations, rows["sites"]
    assert all("\\" not in field for table in rows.values() for row in table for field in row)


def write_fixture(scratch):
    source = scratch / "repo"
    keep = {f"Keep{i}.java": f"class Keep{i} {{}}\n" for i in range(6)}
    sources = {TS: BASE, JAVA: JAVA_TEXT, **keep}
    for path, body in sources.items():
        dest = source / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(body.encode("ascii"))
    return source, sources


def run(binary, scratch):
    source, sources = write_fixture(scratch)

    server = Server(binary, source, scratch)
    measurements, snapshots, manifests = {}, {}, {}
    try:
        version = server.rpc("initialize", dict(protocolVersion="2024-11-05", capabilities={},
                             clientInfo=dict(name="portable-warm-index-witness", version="1")))["serverInfo"]
        server.rpc("notifications/initialized", {}, notify=True)
        for phase in PHASES:
            if phase == "warm":
                (source / TS).write_bytes(EDIT.encode("ascii"))
            output = scratch / ("update" if phase != "clean" else "full-oracle")
            started = time.monotonic()
            result = server.call("analyze_codebase", path=str(source), output_dir=str(output),
                                 full=phase != "warm", dependency_scope="none", lsp=False)
            wall_ms = int((time.monotonic() - started) * 1000)
            index = result["index"]
            measurements[phase] = {"index": index, "server_total_elapsed_ms": result["total_elapsed_ms"],
                                   "observed_wall_ms": wall_ms}
            assert index["mode"] == ("incremental" if phase == "warm" else "full"), index
            if phase == "warm":
                assert {k: index[k] for k in ("changed", "added", "deleted", "renamed", "unchanged", "files_reparsed")} == {
                    "changed": 1, "added": 0, "deleted": 0, "renamed": 0, "unchanged": 7, "files_reparsed": 1}, index
            else:
                assert index["files_indexed"] == len(sources), index
            manifest = json.loads((output / "file_manifest.json").read_text(encoding="utf-8"))
            manifests[phase] = {rel: (entry["size"], entry["content_hash"]) for rel, entry in manifest["files"].items()}
            assert sorted(manifests[phase]) == sorted(sources), manifests[phase]
            snapshots[phase] = read_rows(server, output)
            validate_graph(snapshots[phase], sources, "before" if phase == "cold" else "afterEdit")
        assert snapshots["warm"] == snapshots["clean"], "warm and clean IDs or links diverged"
        assert manifests["warm"] == manifests["clean"], "warm and clean file digests diverged"
        assert [f for f in sources if manifests["warm"][f] != manifests["cold"][f]] == [TS]
        assert all("before" not in field for table in snapshots["warm"].values() for row in table for field in row)
        assert all((source / f).read_bytes() == (EDIT if f == TS else body).encode("ascii") for f, body in sources.items())
    except Exception:
        print(json.dumps({"measurements_so_far": measurements}, indent=2), flush=True)
        raise
    finally:
        status = server.close()
        if status != 0:
            raise RuntimeError(f"MCP exit status {status}")
    with binary.open("rb") as stream:
        binary_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    return dict(result="pass", platform=platform.system(), machine=platform.machine(),
                binary_sha256=binary_sha, server=version, technologies=["TypeScript", "Java"],
                measurements=measurements, checked_queries=list(QUERIES),
                warm_rows=snapshots["warm"], stale_nodes=0, expected_links=2,
                proof_scope="portable source indexing and local static call links; no Angular/Spring runtime")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path, help="existing project-owned output directory")
    parser.add_argument("--require-windows", action="store_true", help="reject a non-Windows host before stdio")
    args = parser.parse_args()
    if not __debug__:
        parser.error("this witness requires Python assertions; run without -O or PYTHONOPTIMIZE")
    if args.require_windows and platform.system() != "Windows":
        parser.error("--require-windows needs a native Windows Python host")
    binary, parent = args.binary.resolve(strict=True), args.scratch.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="codebase-warm-", dir=parent) as tmp:
        result = run(binary, Path(tmp))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()

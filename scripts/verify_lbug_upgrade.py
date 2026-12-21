"""Replay a cold 0.23.1 -> 0.24.0 migration on a disposable Codebase graph."""
import argparse
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import shutil
import tempfile

from portable_warm_index import Server, TS, read_rows, validate_graph, write_fixture


# Same static and runtime-only cases as src/temporal_runtime_tests.rs.
CALLER = TS + "::first"
STATIC = TS + "::before"
RUNTIME = TS + "::second"


@contextmanager
def session(binary, repo, state):
    server = Server(binary, repo, state, profile="full")
    try:
        server.rpc("initialize", dict(protocolVersion="2024-11-05", capabilities={},
                   clientInfo=dict(name="cold-graph-upgrade", version="1")))
        server.rpc("notifications/initialized", {}, notify=True)
        yield server
    finally:
        status = server.close()
        if status != 0:
            raise RuntimeError(f"MCP exit status {status}")


def ingest(server, graph, callee, count):
    result = server.call("ingest_traces", graph_path=str(graph),
                         traces=[dict(caller=CALLER, callee=callee, count=count)])
    assert result["status"] == "ok" and result["unresolved_names"] == 0, result
    assert result["matched"] + result["unmatched_created"] == 1, result


def verify(server, output, sources, count):
    validate_graph(read_rows(server, output), sources, "before")
    for table, callee, expected in [("Calls", STATIC, 5), ("OBSERVED_CALLS", RUNTIME, count)]:
        query = (f"MATCH (a:Function)-[r:{table}_Function_Function]->(b:Function) "
                 f"WHERE a.id = '{CALLER}' AND b.id = '{callee}' RETURN r.observed_count")
        result = server.call("query_graph", graph_path=str(output / "graph"),
                             format="tabular", query=query)
        assert result["rows"] == [[str(expected)]], result


def copy_index(original, state):
    state.mkdir()
    return Path(shutil.copytree(original, state / "output"))


def run(old, new, scratch):
    source, sources = write_fixture(scratch)
    seed = scratch / "seed"
    seed.mkdir()
    output = seed / "output"
    with session(old, source, seed) as server:
        server.call("analyze_codebase", path=str(source), output_dir=str(output),
                    full=True, dependency_scope="none", lsp=False)
        ingest(server, output / "graph", STATIC, 5)
        ingest(server, output / "graph", RUNTIME, 3)
        verify(server, output, sources, 3)

    # All handles are closed before copying the entire output, including sidecars.
    backup = copy_index(output, scratch / "backup")
    candidate = copy_index(backup, scratch / "candidate")
    with session(new, source, candidate.parent) as server:
        verify(server, candidate, sources, 3)
        ingest(server, candidate / "graph", RUNTIME, 1)
    reopened = copy_index(candidate, scratch / "reopened")
    with session(new, source, reopened.parent) as server:
        verify(server, reopened, sources, 4)

    # The upstream headers in src/include/storage/storage_version_info.h
    # identify version 55 for v0.24.0 and 53 for v0.23.1. No generic failure counts.
    reverse = copy_index(candidate, scratch / "reverse")
    with session(old, source, reverse.parent) as server:
        reply = server.rpc("tools/call", dict(name="query_graph", arguments=dict(
            graph_path=str(reverse / "graph"), query="MATCH (f:File) RETURN f.id")))
        assert reply.get("isError") is True, reply
        error = json.loads(reply["content"][0]["text"])
        assert error["status"] == "error" and error["reason"] == "query_failed", error
        assert "Database file version: 55, Current build storage version: 53" in error["message"], error
    restored = copy_index(backup, scratch / "restored")
    with session(old, source, restored.parent) as server:
        verify(server, restored, sources, 3)
    return {"upgrade": "passed", "reverse": "refused", "restore": "passed"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--old", required=True, type=Path)
    parser.add_argument("--new", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    args = parser.parse_args()
    if not __debug__:
        parser.error("this witness requires Python assertions")
    old, new = args.old.resolve(strict=True), args.new.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="migration-", dir=args.scratch.resolve(strict=True)) as tmp:
        result = run(old, new, Path(tmp))
    for label, binary in (("old", old), ("new", new)):
        with binary.open("rb") as stream:
            result[label] = hashlib.file_digest(stream, "sha256").hexdigest()
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()

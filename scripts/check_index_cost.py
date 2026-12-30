#!/usr/bin/env python3
"""Re-measure the published cost of indexing django and hold docs/evaluation.md to it.

usage: check_index_cost.py <path to the built release binary> [--corpus DIR]

Issue #448 asked for "a timing and size table for a real repository ...
published in the README and checked in CI against a fixed repository". The
table (docs/evaluation.md, "Indexing cost on a real repository") was
measured by hand once and nothing re-ran it. This script re-runs the default
row (`full_ast` false) by the procedure that the page describes: one
MCP stdio session, `initialize`, one `tools/call` of `index_codebase` with
`"full": true`, `"full_ast": false` and a fresh empty `output_dir`, on django
5.1.3 (commit `DJANGO_COMMIT`), shallow-cloned. The `full_ast` true row takes
about twelve minutes and is not re-run.

Two policies, chosen by what the quantity depends on:

  EXACT    Nodes. The count depends only on the corpus, which is pinned, and on
           the extractor, which changes only in a reviewable pull request. A
           pull request that changes it owes the page the new count, the way
           `scripts/check_doc_claims.py` holds the tool and language counts.
  CEILING  Wall time, peak RSS and graph on disk. They depend on the machine as
           well, and the CI runner is not the machine of the table. A
           measurement above `CEILING_FACTOR` times the published figure fails:
           the page then understates the cost, which is what #448 reports. A
           measurement below it passes, since a cheaper index than advertised
           misleads no one.

Nothing here reads the network except the one shallow fetch of django.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import resource
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCUMENT = "docs/evaluation.md"

DJANGO_URL = "https://github.com/django/django"
# source: `git ls-remote https://github.com/django/django 'refs/tags/5.1.3^{}'`,
# the commit docs/evaluation.md names for the table.
DJANGO_TAG = "5.1.3"
DJANGO_COMMIT = "69bf08e3a32492998871eb91ad84b3c8d8117180"

# source: the smallest gap issue #448 reports between the audited cost and the
# cost without the AST layer is peak memory, 1.7 GB against 533 MiB (3.2x);
# time and disk are 9x and 10x apart. A ceiling of 2x fails on a regression of
# that size and leaves room for a runner slower than the table's machine.
CEILING_FACTOR = 2.0

# source: 4x the 747 s of the slowest published row, so a server that never
# answers fails the step instead of holding the runner until the job limit.
INDEX_TIMEOUT_S = 3000

ROW_PATTERN = re.compile(
    r"^\|\s*`false`\s*\(default\)\s*\|\s*(?P<wall>[\d,]+)\s*s\s*\|"
    r"\s*(?P<rss>[\d,]+)\s*MiB\s*\|\s*(?P<disk>[\d,]+)\s*MiB\s*\|"
    r"\s*(?P<nodes>[\d,]+)\s*\|\s*[\d,]+\s*\|\s*$",
    re.MULTILINE,
)


@dataclass(frozen=True)
class Cost:
    """One row of the table: seconds, MiB, MiB, count."""

    wall_s: float
    rss_mib: float
    disk_mib: float
    nodes: int


def published_row(page_text: str) -> Cost:
    """Post: the page's single `full_ast` false row; exits when there is not
    exactly one, so the gate's subject cannot be deleted to dodge it."""
    rows = list(ROW_PATTERN.finditer(page_text))
    if len(rows) != 1:
        raise SystemExit(
            f"{DOCUMENT}: expected one `false` (default) row in the indexing-cost "
            f"table, found {len(rows)}"
        )
    row = rows[0]

    def number(name: str) -> int:
        return int(row.group(name).replace(",", ""))

    return Cost(number("wall"), number("rss"), number("disk"), number("nodes"))


def failures(published: Cost, measured: Cost, factor: float = CEILING_FACTOR) -> list[str]:
    """Every way `measured` contradicts `published` under the two policies."""
    found = []
    if measured.nodes != published.nodes:
        found.append(
            f"Nodes: {DOCUMENT} states {published.nodes:,}, the index produced "
            f"{measured.nodes:,}; update the table"
        )
    for label, unit, claim, value in (
        ("Wall time", "s", published.wall_s, measured.wall_s),
        ("Peak RSS", "MiB", published.rss_mib, measured.rss_mib),
        ("Graph on disk", "MiB", published.disk_mib, measured.disk_mib),
    ):
        if value > claim * factor:
            found.append(
                f"{label}: measured {value:.0f} {unit}, above {factor:g}x the "
                f"{claim:.0f} {unit} that {DOCUMENT} states"
            )
    return found


def fetch_django(destination: Path) -> Path:
    """Post: `destination` is a checkout of `DJANGO_COMMIT`. When nobody answers the clone, the job starts again
    (scripts/ci_silence.py)."""
    here = Path(__file__).resolve().parent
    asks = [sys.executable, "-I", str(here / "ci_start.py"), str(here / "ci_silence.py")]
    subprocess.run(
        [*asks, "git", "clone", "--quiet", "--depth", "1", "--branch", DJANGO_TAG, DJANGO_URL, str(destination)],
        check=True,
    )
    head = subprocess.run(
        ["git", "-C", str(destination), "rev-parse", "HEAD"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()
    if head != DJANGO_COMMIT:
        raise SystemExit(f"django {DJANGO_TAG} resolved to {head}, expected {DJANGO_COMMIT}")
    return destination


def requests(corpus: Path, output_dir: Path) -> list[dict]:
    return [
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "check-index-cost", "version": "ci"},
            },
        },
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "index_codebase",
                "arguments": {
                    "path": str(corpus),
                    "output_dir": str(output_dir),
                    "full": True,
                    "full_ast": False,
                },
            },
        },
    ]


def index_result(output: str) -> dict:
    """Post: the JSON body `index_codebase` answered with; exits on an error."""
    for line in output.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if not isinstance(message, dict) or message.get("id") != 2:
            continue
        result = message.get("result") or {}
        if "error" in message or result.get("isError"):
            raise SystemExit(f"index_codebase failed: {line}")
        for block in result.get("content", []):
            if block.get("type") == "text":
                return json.loads(block["text"])
    raise SystemExit(f"index_codebase gave no answer:\n{output[-4000:]}")


def disk_mib(path: Path) -> float:
    """The blocks `path` occupies, in MiB, as `du -sm` (docs/evaluation.md)
    counts them, without its rounding up."""
    files = [path] if path.is_file() else [f for f in path.rglob("*") if f.is_file()]
    return sum(f.stat().st_blocks * 512 for f in files) / 2**20


def maxrss_mib(ru_maxrss: int, platform: str = sys.platform) -> float:
    """Convert wait4/getrusage's resident set to MiB on Linux and macOS."""
    # Linux getrusage(2): https://man7.org/linux/man-pages/man2/getrusage.2.html
    # Darwin takes resident_size_max in bytes:
    # https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/kern_resource.c#L1790
    return ru_maxrss / (2**20 if platform == "darwin" else 2**10)


def run_server(command: list[str], payload: str, environment: dict) -> tuple[int, str, str, float]:
    """Post: (exit status, stdout, stderr, peak RSS in MiB) of `command` fed
    `payload`.

    The peak is the server's own `ru_maxrss`, read with `os.wait4` on its pid.
    RUSAGE_CHILDREN reports the largest of every child this process has
    reaped, the git clone of django included, so it cannot say which process
    peaked: Pipeline run 45261972670 (job e2e) read 1,142 MiB that way after a
    clone, where a run on an existing checkout (no clone) read 541 MiB."""
    process = subprocess.Popen(
        command,
        env=environment,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    )
    streams: dict[str, str] = {}

    def drain(name: str, stream) -> None:
        with stream:
            streams[name] = stream.read()

    readers = [
        threading.Thread(target=drain, args=("out", process.stdout)),
        threading.Thread(target=drain, args=("err", process.stderr)),
    ]
    for reader in readers:
        reader.start()
    process.stdin.write(payload)
    process.stdin.close()
    timer = threading.Timer(INDEX_TIMEOUT_S, process.kill)
    timer.start()
    try:
        _, status, usage = os.wait4(process.pid, 0)
    finally:
        timer.cancel()
    process.returncode = os.waitstatus_to_exitcode(status)
    for reader in readers:
        reader.join()
    return process.returncode, streams.get("out", ""), streams.get("err", ""), maxrss_mib(usage.ru_maxrss)


def measure(binary: Path, corpus: Path, work: Path) -> Cost:
    """Post: the cost of one fresh default index of `corpus` by `binary`."""
    output_dir = work / "out"
    output_dir.mkdir()
    environment = {**os.environ}
    environment.pop("AP_PROFILE", None)
    payload = "\n".join(map(json.dumps, requests(corpus, output_dir))) + "\n"
    started = time.monotonic()
    status, stdout, stderr, rss_mib = run_server([str(binary), "--profile", "full"], payload, environment)
    wall = time.monotonic() - started
    if status != 0:
        raise SystemExit(f"{binary} exited {status}:\n{stderr[-4000:]}")
    body = index_result(stdout)
    graph = Path(body.get("graph_path") or output_dir / "graph")
    disk = disk_mib(graph)
    clone_mib = maxrss_mib(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
    print(
        f"django {DJANGO_TAG}: {body.get('files_indexed')} files, "
        f"{body.get('node_count')} nodes, {body.get('edge_count')} edges, "
        f"{wall:.0f} s, {rss_mib:.0f} MiB peak RSS (server; largest child of "
        f"this process {clone_mib:.0f} MiB), {disk:.0f} MiB on disk"
    )
    return Cost(wall, rss_mib, disk, int(body["node_count"]))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--corpus", type=Path, help="an existing django checkout (default: shallow clone)")
    args = parser.parse_args()
    published = published_row((ROOT / DOCUMENT).read_text(encoding="utf-8"))
    work = Path(tempfile.mkdtemp(prefix="index-cost-"))
    try:
        corpus = args.corpus or fetch_django(work / "django")
        measured = measure(args.binary.resolve(), corpus.resolve(), work)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    problems = failures(published, measured)
    for problem in problems:
        print(f"FAIL {problem}", file=sys.stderr)
    if problems:
        raise SystemExit(1)
    print(f"indexing cost: the table of {DOCUMENT} holds")


if __name__ == "__main__":
    main()

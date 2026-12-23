#!/usr/bin/env python3
"""Divide the workspace's tests between runners (ADR-0061).

    unit_shards.py plan BUILD_JSON PLAN   write PLAN from `cargo test --no-run --message-format=json`
    unit_shards.py files PLAN             the programs a shard needs, one path a line
    unit_shards.py run PLAN SHARD         run the tests of one shard, or `all`
    unit_shards.py check PLAN LOG...      exit 1 unless the logs together account for every test once

The number of shards follows the number of tests, so a shard takes about as long whatever the suite becomes. Shard k of
n takes every n-th test, from the k-th on: each test is in exactly one shard, and neighbours, which tend to cost the
same, are spread. `cargo test` semantics are kept: a program runs in its package's directory, with the variables that
cargo's configuration gives it, and its tests share its process.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

CONFIGURATION = Path(__file__).resolve().parents[1] / ".cargo" / "config.toml"

# source: hosted run 51179396327 (4 CPUs): 1,866 unit tests took 108 s beside one that took 300 s and is now divided
# between the cores, and the integration programs 334 s one after the other. 2,900 tests in 440 s, so 700 take less
# than two minutes, as long as fetching the programs and starting the runner.
TESTS_PER_SHARD = 700
# source: https://docs.github.com/en/actions/reference/limits, "Job matrix": 256 jobs per workflow run. Past
# 179,200 tests the shards grow; none is left out.
SHARDS_AT_MOST = 256


def programs(build_log: str) -> list[dict]:
    """The test programs and the programs they start, as cargo reports what it built."""
    found = []
    for line in build_log.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("reason") == "compiler-artifact" and message.get("executable"):
            found.append(
                {
                    "path": os.path.relpath(message["executable"]),
                    "directory": os.path.relpath(Path(message["manifest_path"]).parent),
                    "test": message["profile"]["test"],
                }
            )
    return sorted(found, key=lambda program: program["path"])


def names(listing: str) -> list[str]:
    """The tests of `PROGRAM --list --format terse`."""
    return [line[: -len(": test")] for line in listing.splitlines() if line.endswith(": test")]


def shard_count(tests: int) -> int:
    return min(max(1, -(-tests // TESTS_PER_SHARD)), SHARDS_AT_MOST)


def plan(build_log: str, listing) -> dict:
    """`listing(program)` is what the program prints for `--list`."""
    found = programs(build_log)
    for program in found:
        program["tests"] = names(listing(program)) if program["test"] else []
    total = sum(len(program["tests"]) for program in found)
    if not total:
        raise SystemExit("the build reported no test program")
    return {"shards": shard_count(total), "total": total, "programs": found}


def share(document: dict, shard: int) -> list[tuple[dict, list[str]]]:
    """The programs of one shard (from 1 on), each with its tests."""
    start, step, share_of = shard - 1, document["shards"], []
    for program in document["programs"]:
        tests = program["tests"][start::step]
        start = (start - len(program["tests"])) % step
        if tests:
            share_of.append((program, tests))
    return share_of


def cargo_variables(configuration: str) -> dict[str, str]:
    """The `[env]` table that cargo gives to each program it starts. Without it each graph of a test reserves 8 TiB of
    addresses in place of 4 GiB, and a process has 128 TiB."""
    variables = tomllib.loads(configuration)["env"]
    tables = [name for name, value in variables.items() if not isinstance(value, str)]
    if tables:
        raise SystemExit(f"[env] of {CONFIGURATION}: only a plain text is read here, unlike {', '.join(tables)}")
    return variables


def execute(program: dict, *arguments: str, **options) -> subprocess.CompletedProcess:
    """One program as `cargo test` starts it."""
    directory = Path(program["directory"]).resolve()
    # As in cargo, a variable that is already set wins over the configuration.
    configured = cargo_variables(CONFIGURATION.read_text(encoding="utf-8"))
    environment = {**configured, **os.environ, "CARGO_MANIFEST_DIR": str(directory)}
    command = [str(Path(program["path"]).resolve()), *arguments]
    return subprocess.run(command, cwd=directory, env=environment, text=True, **options)


def listed(program: dict) -> str:
    return execute(program, "--list", "--format", "terse", stdout=subprocess.PIPE, check=True).stdout


def run(document: dict, shard: str) -> int:
    """Every program runs, whatever the one before gave; the exit says if one failed."""
    failed = []
    whole = [(program, []) for program in document["programs"] if program["tests"]]
    for program, tests in whole if shard == "all" else share(document, int(shard)):
        print(f"\n     Running {program['path']}", flush=True)
        if execute(program, *(["--exact", *tests] if tests else [])).returncode:
            failed.append(program["path"])
    if failed:
        print("failed: " + ", ".join(failed), file=sys.stderr)
    return int(bool(failed))


def accounted(log: str) -> int:
    """The tests a log gives a result for: passed, failed or ignored."""
    results = re.findall(r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", log, re.MULTILINE)
    return sum(int(count) for counts in results for count in counts)


def check(document: dict, logs: list[str]) -> int:
    seen = sum(accounted(log) for log in logs)
    if seen == document["total"]:
        print(f"{seen} tests, each in one of {len(logs)} logs")
        return 0
    print(f"the logs account for {seen} tests, the build has {document['total']}", file=sys.stderr)
    return 1


def main(argv: list[str]) -> int:
    command, *paths = argv
    if command == "plan":
        document = plan(Path(paths[0]).read_text(encoding="utf-8"), listed)
        Path(paths[1]).write_text(json.dumps(document), encoding="utf-8")
        print(f"{document['total']} tests in {document['shards']} shards")
        return 0
    document = json.loads(Path(paths[0]).read_text(encoding="utf-8"))
    if command == "files":
        print("\n".join(program["path"] for program in document["programs"]))
        return 0
    if command == "run":
        return run(document, paths[1])
    return check(document, [Path(path).read_text(encoding="utf-8", errors="replace") for path in paths[1:]])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

#!/usr/bin/env python3
"""Divide the workspace's tests between runners (ADR-0061).

    unit_shards.py plan BUILD_JSON PLAN   write PLAN from `cargo test --no-run --message-format=json`
    unit_shards.py files PLAN             the programs a shard needs, one path a line
    unit_shards.py run PLAN SHARD         run the tests of one shard, or `all`
    unit_shards.py check PLAN LOG...      exit 1 unless each shard, or `all`, has a log with a result for each test

The number of shards follows the number of tests, so a shard takes about as long whatever the suite becomes. Shard k of
n takes every n-th test, from the k-th on: each test is in exactly one shard, and neighbours, which tend to cost the
same, are spread. The plan writes the shards out, and no plan is written unless the proved table says that they are the
suite, each test once, on no more machines than GitHub starts (rattle/test_shards, ADR-0064). `cargo test` semantics are
kept: a program runs in its package's directory, with the variables that cargo's configuration gives it and the
repository's toolchain, and its tests share its process. An ignored test has no result, so the check refuses the run
(ADR-0066).
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

from ci_decisions import decide

REPOSITORY = Path(__file__).resolve().parents[1]
CONFIGURATION = REPOSITORY / ".cargo" / "config.toml"
TOOLCHAIN = REPOSITORY / "rust-toolchain.toml"

# source: hosted run 51179396327 (4 CPUs): 1,866 unit tests took 108 s beside one that took 300 s and is now divided
# between the cores, and the integration programs 334 s one after the other. 2,900 tests in 440 s, so 700 take less
# than two minutes, as long as fetching the programs and starting the runner.
TESTS_PER_SHARD = 700
# source: https://docs.github.com/en/actions/reference/limits, "Job matrix": 256 jobs per workflow run. Past
# 179,200 tests the shards grow; none is left out.
SHARDS_AT_MOST = 256


# The name of the one log when one machine runs the whole suite.
ALL = "all"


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


def divided(found: list[dict], shards: int) -> list[list[dict]]:
    """The shards, each a list of programs with the tests it runs of them."""
    shares: list[list[dict]] = []
    for start in range(shards):
        share_of = []
        for program in found:
            tests = program["tests"][start::shards]
            start = (start - len(program["tests"])) % shards
            if tests:
                share_of.append({"path": program["path"], "tests": tests})
        shares.append(share_of)
    return shares


def size(share_of: list[dict]) -> int:
    return sum(len(part["tests"]) for part in share_of)


# What is wrong with shards that are not the suite, by what the table says.
WRONG = {
    "no_shard": "there is no shard",
    "too_many_shards": f"there are more than the {SHARDS_AT_MOST} shards of one matrix",
    "some_misplaced": "a shard has a test that is not of the workspace, or that another one has",
    "left_out": "a test of the workspace is in no shard",
    "overfull": f"a shard has more than {TESTS_PER_SHARD} tests",
}


def verified(found: list[dict], shares: list[list[dict]]) -> list[list[dict]]:
    """The shards, once each test of them was looked up; or the end of the program."""
    of_the_suite = {(program["path"], test) for program in found for test in program["tests"]}
    seen: set[tuple[str, str]] = set()
    misplaced = False
    for test in ((part["path"], test) for share_of in shares for part in share_of for test in part["tests"]):
        place = decide("test_shards", "placed", listed=test in of_the_suite, placed_before=test in seen)
        misplaced = misplaced or place == "misplaced"
        seen.add(test)
    outcome = decide(
        "test_shards",
        "shares",
        no_shard=not shares,
        too_many_shards=len(shares) > SHARDS_AT_MOST,
        some_misplaced=misplaced,
        left_out=not of_the_suite <= seen,
        room_for_another=len(shares) < SHARDS_AT_MOST,
        some_overfull=any(size(share_of) > TESTS_PER_SHARD for share_of in shares),
    )
    if outcome != "whole":
        raise SystemExit(f"the shards are not the suite: {WRONG[outcome]}")
    return shares


def plan(build_log: str, listing) -> dict:
    """`listing(program)` is what the program prints for `--list`."""
    found = programs(build_log)
    for program in found:
        program["tests"] = names(listing(program)) if program["test"] else []
    total = sum(len(program["tests"]) for program in found)
    if not total:
        raise SystemExit("the build reported no test program")
    return {"shards": verified(found, divided(found, shard_count(total))), "programs": found}


def cargo_variables(configuration: str) -> dict[str, str]:
    """The `[env]` table that cargo gives to each program it starts. Without it each graph of a test reserves 8 TiB of
    addresses in place of 4 GiB, and a process has 128 TiB."""
    variables = tomllib.loads(configuration)["env"]
    tables = [name for name, value in variables.items() if not isinstance(value, str)]
    if tables:
        raise SystemExit(f"[env] of {CONFIGURATION}: only a plain text is read here, unlike {', '.join(tables)}")
    return variables


def toolchain_variables(toolchain: str) -> dict[str, str]:
    """What rustup's `cargo` gives to each program it starts. Without it the `cargo` and the `rust-analyzer` that a test
    starts are those of the directory they are started in, and a fixture is outside the repository: the machine's
    default toolchain, with another compiler and perhaps no rust-analyzer."""
    return {"RUSTUP_TOOLCHAIN": tomllib.loads(toolchain)["toolchain"]["channel"]}


def execute(program: dict, *arguments: str, **options) -> subprocess.CompletedProcess:
    """One program as `cargo test` starts it."""
    directory = Path(program["directory"]).resolve()
    # As in cargo and in rustup, a variable that is already set wins over the files.
    configured = {
        **cargo_variables(CONFIGURATION.read_text(encoding="utf-8")),
        **toolchain_variables(TOOLCHAIN.read_text(encoding="utf-8")),
    }
    environment = {**configured, **os.environ, "CARGO_MANIFEST_DIR": str(directory)}
    command = [str(Path(program["path"]).resolve()), *arguments]
    return subprocess.run(command, cwd=directory, env=environment, text=True, **options)


def listed(program: dict) -> str:
    return execute(program, "--list", "--format", "terse", stdout=subprocess.PIPE, check=True).stdout


def run(document: dict, shard: str) -> int:
    """Every program runs, whatever the one before gave; the exit says if one failed."""
    failed = []
    whole = {program["path"]: program for program in document["programs"] if program["tests"]}
    if shard == ALL:
        parts = [(program, []) for program in whole.values()]
    else:
        parts = [(whole[part["path"]], part["tests"]) for part in document["shards"][int(shard) - 1]]
    for program, tests in parts:
        print(f"\n     Running {program['path']}", flush=True)
        if execute(program, *(["--exact", *tests] if tests else [])).returncode:
            failed.append(program["path"])
    if failed:
        print("failed: " + ", ".join(failed), file=sys.stderr)
    return int(bool(failed))


def accounted(log: str) -> int:
    """The tests a log gives a result for: passed or failed. An ignored one was not run, so what it would say is not
    known."""
    results = re.findall(r"^test result: \w+\. (\d+) passed; (\d+) failed;", log, re.MULTILINE)
    return sum(int(count) for counts in results for count in counts)


def ignored(logs: dict[str, str]) -> list[str]:
    text = "\n".join(logs.values())
    return sorted(re.findall(r"^test (.+?) \.\.\. ignored", text, re.MULTILINE))


def check(document: dict, logs: dict[str, str]) -> int:
    """`logs` by the name of what ran: the number of a shard, or `all`."""
    sizes = {str(number): size(share_of) for number, share_of in enumerate(document["shards"], start=1)}
    total = sum(sizes.values())
    if set(logs) == {ALL}:
        sizes = {ALL: total}
    seen = {name: accounted(log) for name, log in logs.items()}
    results = decide(
        "test_shards",
        "logs",
        one_each=set(logs) == set(sizes),
        some_short=lambda: any(seen[name] != sizes[name] for name in sizes),
    )
    if results == "complete":
        print(f"{total} tests, each in one of {len(logs)} logs")
        return 0
    given = ", ".join(f"{name}: {seen.get(name, 'no log')} of {number}" for name, number in sizes.items())
    print(f"the logs do not account for the suite ({results}): {given}", file=sys.stderr)
    if ignored(logs):
        print("ignored, so without a result: " + ", ".join(ignored(logs)), file=sys.stderr)
    return 1


def main(argv: list[str]) -> int:
    command, *paths = argv
    if command == "plan":
        document = plan(Path(paths[0]).read_text(encoding="utf-8"), listed)
        Path(paths[1]).write_text(json.dumps(document), encoding="utf-8")
        print(f"{sum(map(size, document['shards']))} tests in {len(document['shards'])} shards")
        return 0
    document = json.loads(Path(paths[0]).read_text(encoding="utf-8"))
    if command == "files":
        print("\n".join(program["path"] for program in document["programs"]))
        return 0
    if command == "run":
        return run(document, paths[1])
    return check(document, {Path(path).stem: Path(path).read_text("utf-8", "replace") for path in paths[1:]})


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

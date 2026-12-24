"""The `unit` stage divided between runners: scripts/ci_unit.sh and unit_shards.py (ADR-0061).

What must hold whatever the size of the suite: each test runs in exactly one shard, a shard that fails turns the stage
red, and a shard whose result is missing does too. Cargo and the coverage tool are stand-ins; the test programs are
small scripts that answer `--list` and `--exact` as a Rust test program does. Nothing is compiled or fetched.
"""

import contextlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(Path(__file__).resolve().parent)]
from silence_played import put_beside  # noqa: E402
import unit_shards  # noqa: E402

# A test program: `--list` prints its tests, `--exact` runs those named, no argument runs all. BREAKS names a test that
# fails. Each run also leaves a coverage profile, as an instrumented program does.
PROGRAM = """#!/usr/bin/env python3
import os, sys
tests = {tests!r}
if "--list" in sys.argv:
    print("".join(name + ": test\\n" for name in tests)); sys.exit()
print("configured", os.environ["FROM_CARGO"], os.environ["RUSTUP_TOOLCHAIN"])
ran = sys.argv[2:] if sys.argv[1:2] == ["--exact"] else tests
assert set(ran) <= set(tests), ran
failed = [name for name in ran if name == os.environ.get("BREAKS")]
for name in ran:
    print("test", name, "...", "FAILED" if name in failed else "ok")
print("test result: %s. %d passed; %d failed; 0 ignored; 0 measured; 0 filtered out"
      % ("FAILED" if failed else "ok", len(ran) - len(failed), len(failed)))
# The number of a process says nothing between two machines: here it is the same on each, as it can be there.
open(os.environ["LLVM_PROFILE_FILE"].replace("%p", "4242").replace("%m", os.path.basename(sys.argv[0])), "w").close()
sys.exit(101 if failed else 0)
"""

# Each tool writes its call to TOOL_LOG and fails when that call is FAIL_ON.
RECORD = """#!/usr/bin/env bash
call="${0##*/} $*"
printf '%s\\n' "$call" >> "$TOOL_LOG"
if [ "$call" = "${FAIL_ON:-}" ]; then exit 2; fi
"""

CARGO = RECORD + """
case "$*" in
  "install cargo-llvm-cov"*) mkdir -p target/ci-tools/bin; echo the tool > target/ci-tools/bin/cargo-llvm-cov ;;
  "llvm-cov show-env --sh") echo "export LLVM_PROFILE_FILE='$PWD/target/${LLVM_PROFILE_FILE_NAME:-here-%p-%m.profraw}'" ;;
  "test --workspace --locked --no-run"*) cat built.json ;;
  "llvm-cov report --json"*) ls target/*.profraw | wc -l > profiles ;;
esac
"""


# The checkout of a runner has the tested commit alone, so the revision that a corpus names is not there.
GIT = RECORD + """
case "$*" in cat-file*) exit 1 ;; esac
"""
PIN = "0123456789abcdef0123456789abcdef01234567"


def tests_of(program, count):
    return [f"{program}::case_{number}" for number in range(count)]


class DivisionTests(unittest.TestCase):
    def suite(self, *sizes):
        return [
            {"path": f"p{index}", "directory": ".", "test": True, "tests": tests_of(f"p{index}", size)}
            for index, size in enumerate(sizes)
        ]

    def test_each_test_is_in_exactly_one_shard(self):
        for sizes, shards in (((1900, 900, 3, 1, 0, 1), 5), ((1, 1, 1), 3), ((10,), 1)):
            with self.subTest(sizes=sizes):
                found = self.suite(*sizes)
                shares = unit_shards.verified(found, unit_shards.divided(found, shards))
                ran = [test for share_of in shares for part in share_of for test in part["tests"]]
                self.assertEqual(sorted(ran), sorted(test for program in found for test in program["tests"]))

    def test_the_shards_have_the_same_size(self):
        found = self.suite(1900, 900, 37)
        sizes = [unit_shards.size(share_of) for share_of in unit_shards.divided(found, unit_shards.shard_count(2837))]
        self.assertLessEqual(max(sizes) - min(sizes), 1)

    def test_a_shard_does_not_grow_with_the_suite(self):
        for total in (1, 700, 701, 2_900, 29_000, 170_000):
            self.assertLessEqual(total / unit_shards.shard_count(total), unit_shards.TESTS_PER_SHARD)

    def test_past_the_limit_of_the_platform_no_test_is_left_out(self):
        total = unit_shards.SHARDS_AT_MOST * unit_shards.TESTS_PER_SHARD + 1
        shards = unit_shards.shard_count(total)
        self.assertEqual(shards, unit_shards.SHARDS_AT_MOST)
        found = self.suite(total)
        shares = unit_shards.verified(found, unit_shards.divided(found, shards))
        self.assertEqual(sum(map(unit_shards.size, shares)), total)

    def test_shards_that_are_not_the_suite_are_refused(self):
        found = self.suite(2, 1)
        first, second = {"path": "p0", "tests": ["p0::case_0", "p0::case_1"]}, {"path": "p1", "tests": ["p1::case_0"]}
        for what, shares in (
            ("no shard", []),
            ("in no shard", [[first]]),
            ("another one has", [[first], [second, {"path": "p0", "tests": ["p0::case_1"]}]]),
            ("not of the workspace", [[first], [second, {"path": "p1", "tests": ["p0::case_1"]}]]),
            ("more than the 256 shards", [[first], [second]] + [[]] * 255),
        ):
            with self.subTest(what), self.assertRaisesRegex(SystemExit, what):
                unit_shards.verified(found, shares)
        found = self.suite(unit_shards.TESTS_PER_SHARD + 1)
        with self.assertRaisesRegex(SystemExit, "more than 700 tests"):
            unit_shards.verified(found, unit_shards.divided(found, 1))

    def test_an_empty_build_is_refused(self):
        with self.assertRaises(SystemExit):
            unit_shards.plan("", lambda program: "")


class VariablesTests(unittest.TestCase):
    def test_the_bound_on_the_addresses_of_a_test_graph_is_among_them(self):
        found = unit_shards.cargo_variables(unit_shards.CONFIGURATION.read_text(encoding="utf-8"))
        self.assertIn("AP_LBUG_TEST_MAX_DB_SIZE", found)

    def test_a_form_that_is_not_read_is_refused_by_name(self):
        with self.assertRaisesRegex(SystemExit, "unlike FORCED$"):
            unit_shards.cargo_variables('[env]\nPLAIN = "1"\nFORCED = { value = "2", force = true }\n')


class StageTests(unittest.TestCase):
    """The stage as the workflow runs it: one build, the shards on other machines, one report."""

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.base = Path(self.directory.name)
        self.tools = self.base / "tools"
        self.tools.mkdir()
        self.write(self.tools / "cargo", CARGO)
        self.write(self.tools / "git", GIT)
        for name in ("sudo", "rustup"):
            self.write(self.tools / name, RECORD)
        self.builder = self.machine("builder")
        self.suite = tests_of("library", 1500) + tests_of("integration", 23)
        reported = []
        for name, tests in (("library", self.suite[:1500]), ("integration", self.suite[1500:])):
            program = self.builder / "target" / "debug" / "deps" / name
            program.parent.mkdir(parents=True, exist_ok=True)
            self.write(program, PROGRAM.format(tests=tests))
            reported.append((program, True))
        server = self.builder / "target" / "debug" / "server"
        self.write(server, "#!/bin/sh\n")
        reported.append((server, False))
        (self.builder / "built.json").write_text(
            "".join(
                json.dumps(
                    {
                        "reason": "compiler-artifact",
                        "executable": str(path),
                        "manifest_path": str(self.builder / "Cargo.toml"),
                        "profile": {"test": test},
                    }
                )
                + "\n"
                for path, test in reported
            )
        )

    @staticmethod
    def write(path, text):
        path.write_text(text)
        path.chmod(0o755)

    def machine(self, name):
        """A checkout on a machine of its own."""
        checkout = self.base / name
        (checkout / "scripts").mkdir(parents=True)
        (checkout / ".cargo").mkdir()
        (checkout / ".cargo" / "config.toml").write_text('[env]\nFROM_CARGO = "4096"\n')
        (checkout / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.2.3"\n')
        for corpus, manifest in (("live", 'path = "src"\n'), ("pinned", f'path = "src"\ngit_rev = "{PIN}"\n')):
            (checkout / "benches" / "corpora" / corpus).mkdir(parents=True)
            (checkout / "benches" / "corpora" / corpus / "corpus.toml").write_text(manifest)
        decided = ("unit_shards.py", "decisions/test_shards.tsv")
        for script in ("ci_unit.sh", "lib/pinned-corpora.sh", *decided):
            (checkout / "scripts" / script).parent.mkdir(exist_ok=True)
            shutil.copy(ROOT / "scripts" / script, checkout / "scripts" / script)
        put_beside(checkout / "scripts")
        (checkout / "scripts" / "check_doc_claims.py").write_text("import sys\nprint('claims', *sys.argv[1:])\n")
        return checkout

    def stage(self, checkout, *arguments, **variables):
        environment = {
            **os.environ,
            "PATH": f"{self.tools}:{os.environ['PATH']}",
            "TOOL_LOG": str(self.base / "tools.log"),
            "GITHUB_OUTPUT": str(self.base / "output"),
        }
        environment.pop("RUSTUP_TOOLCHAIN", None)
        environment.update(variables)
        return subprocess.run(
            ["bash", "scripts/ci_unit.sh", *arguments],
            cwd=checkout,
            env=environment,
            capture_output=True,
            text=True,
        )

    def on_shards(self, **variables):
        """Build, then each shard on its own machine; returns the results' directory and the shards' exit codes."""
        built = self.stage(self.builder, "build")
        self.assertEqual(built.returncode, 0, built.stderr)
        shards = json.loads((self.base / "output").read_text().removeprefix("shards="))
        parts, codes = self.base / "parts", []
        parts.mkdir()
        for shard in shards:
            checkout = self.machine(f"shard-{shard}")
            self.fetch(checkout)
            codes.append(self.stage(checkout, "run", str(shard), **variables).returncode)
            shutil.copy(checkout / "target" / "ci-unit" / "parts" / f"{shard}.tar.zst", parts)
        return parts, codes

    def fetch(self, checkout):
        (checkout / "target" / "ci-unit").mkdir(parents=True)
        shutil.copy(self.builder / "target" / "ci-unit" / "tests.tar.zst", checkout / "target" / "ci-unit")

    def report(self, parts):
        checkout = self.machine("reporter")
        self.fetch(checkout)
        return checkout, self.stage(checkout, CI_UNIT_PARTS=str(parts))

    def test_the_shards_together_run_every_test_once_and_the_report_reads_them_all(self):
        parts, codes = self.on_shards()
        self.assertEqual(codes, [0, 0, 0])
        checkout, result = self.report(parts)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("1523 tests, each in one of 3 logs", result.stdout)
        self.assertIn("claims --test-log test-output.log --coverage-json coverage.json", result.stdout)
        ran = [
            line.split()[1]
            for line in (checkout / "test-output.log").read_text().splitlines()
            if line.endswith("... ok")
        ]
        self.assertEqual(sorted(ran), sorted(self.suite))
        # Three shards of two programs each: every profile reached the report.
        self.assertEqual((checkout / "profiles").read_text().strip(), "6")
        # The report compiles nothing: it had the programs.
        after = (self.base / "tools.log").read_text().rsplit("llvm-tools-preview", 1)[1]
        self.assertNotIn("cargo test", after)

    def test_each_program_has_the_variables_that_cargo_and_rustup_give_unless_one_is_already_set(self):
        parts, _ = self.on_shards()
        checkout, _ = self.report(parts)
        self.assertEqual((checkout / "test-output.log").read_text().count("configured 4096 1.2.3\n"), 6)
        alone = self.stage(self.builder, FROM_CARGO="1", RUSTUP_TOOLCHAIN="nightly")
        self.assertEqual(alone.stdout.count("configured 1 nightly\n"), 2)

    def test_the_toolchain_of_the_tests_is_the_repositorys_and_has_the_language_server_they_need(self):
        text = (ROOT / "rust-toolchain.toml").read_text(encoding="utf-8")
        toolchain = tomllib.loads(text)["toolchain"]
        self.assertEqual(unit_shards.toolchain_variables(text), {"RUSTUP_TOOLCHAIN": toolchain["channel"]})
        self.assertIn("rust-analyzer", toolchain["components"])

    def test_a_failing_test_fails_its_shard_and_its_result_is_kept(self):
        parts, codes = self.on_shards(BREAKS="integration::case_7")
        self.assertEqual(sorted(codes), [0, 0, 1])
        self.assertEqual(len(list(parts.iterdir())), 3)

    def test_a_missing_shard_fails_the_report(self):
        parts, _ = self.on_shards()
        (parts / "2.tar.zst").unlink()
        _, result = self.report(parts)
        self.assertEqual(result.returncode, 1)
        self.assertIn("the logs do not account for the suite (log_missing)", result.stderr)
        self.assertIn("2: no log of 508", result.stderr)

    def test_a_shard_that_ended_before_its_last_test_fails_the_report_though_another_ran_more(self):
        document = {"shards": [[{"path": "p", "tests": ["a", "b"]}], [{"path": "p", "tests": ["c"]}]], "programs": []}
        log = "test result: ok. {} passed; 0 failed; 0 ignored; 0 measured\n"
        self.assertEqual(unit_shards.check(document, {"1": log.format(2), "2": log.format(1)}), 0)
        self.assertEqual(unit_shards.check(document, {"1": log.format(1), "2": log.format(2)}), 1)
        self.assertEqual(unit_shards.check(document, {"all": log.format(3)}), 0)
        self.assertEqual(unit_shards.check(document, {"all": log.format(2)}), 1)

    def test_an_ignored_test_has_no_result_and_the_report_names_it(self):
        document = {"shards": [[{"path": "p", "tests": ["a", "b"]}]], "programs": []}
        log = "test a ... ok\ntest b ... ignored, a reason\ntest result: ok. 1 passed; 0 failed; 1 ignored\n"
        with contextlib.redirect_stderr(io.StringIO()) as said:
            self.assertEqual(unit_shards.check(document, {"1": log}), 1)
        self.assertIn("(short): 1: 1 of 2\nignored, so without a result: b\n", said.getvalue())

    def test_one_machine_runs_everything_when_the_workflow_does_not_divide(self):
        # The run after a merge uses the workflow of the commit before it, which calls the stage once.
        result = self.stage(self.builder)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("1523 tests, each in one of 1 logs", result.stdout)
        self.assertIn("claims", result.stdout)
        self.assertEqual(self.stage(self.builder, BREAKS="library::case_3").returncode, 1)

    # Every tool the stage calls on one machine, in order. `clean` comes before the build: the cache restores target/,
    # and an earlier run's profiles would be counted with this run's (run 101848229453: 89.83 % against 91.20 % on a
    # change of Cargo.lock alone).
    CALLS = [
        "sudo sh -c apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config",
        "cargo install cargo-llvm-cov --locked --version ^0.8 --root target/ci-tools",
        "cargo fetch --locked",
        "rustup component add llvm-tools-preview",
        "cargo llvm-cov show-env --sh",
        "cargo llvm-cov clean --workspace --locked",
        "cargo test --workspace --locked --no-run --message-format=json-render-diagnostics",
        f"git cat-file -e {PIN}^{{commit}}",
        f"git -c credential.helper=!gh auth git-credential -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60 fetch --quiet --depth 1 origin {PIN}",
        "cargo llvm-cov report --cobertura --output-path coverage.xml",
        "cargo llvm-cov report --json --output-path coverage.json",
    ]

    def test_the_stage_stops_at_the_first_call_that_fails(self):
        log = self.base / "tools.log"
        self.assertEqual(self.stage(self.builder).returncode, 0)
        self.assertEqual(log.read_text().splitlines(), self.CALLS)
        for index, call in enumerate(self.CALLS):
            if call.startswith("git cat-file"):
                continue  # a question: no is the answer that has the revision fetched
            with self.subTest(call=call):
                log.unlink()
                self.assertNotEqual(self.stage(self.builder, FAIL_ON=call).returncode, 0)
                self.assertEqual(log.read_text().splitlines(), self.CALLS[: index + 1])


if __name__ == "__main__":
    unittest.main()

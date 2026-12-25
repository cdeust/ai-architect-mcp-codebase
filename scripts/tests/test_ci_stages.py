"""The `regression` and `e2e` stages of ci.json, with every tool stubbed (ADR-0057).

Every check `ci.yml` ran on a pull request now runs in a Pipeline stage, where a
red result stops the merge; `ci.yml` is gone, and fuzzing and the Windows build
no longer run on pull requests. cargo audit and cargo deny run in `regression`
too (ADR-0058). No Rust is compiled and nothing is fetched here.

Each stage is held to the exact list of calls it makes, read from a run of its
`main` with every tool replaced by a recorder, never from the script's text: a
command commented out, deleted, or given other arguments changes the list. Each
call is then made to fail once, and the stage must stop there with a non-zero
exit, so a `|| true` or a lost `set -e` on any call fails a test.
"""

from fnmatch import fnmatch
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from silence_played import ASKS, SAID, SILENCE, put_beside  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
WORKFLOWS = ROOT / ".github" / "workflows"
BINARY = "target/release/ai-architect-mcp-codebase"

# Every tool a stage calls records `<tool> <arguments>` and exits 2 when that
# line equals FAIL_ON. The environment a call depends on is shown in brackets:
# the build variables on cargo, and a PATH or plugin root set for one call.
RECORDER = """
record() {
    local line="$1"
    case "$PATH" in "$PWD/target/release:"*) line+=" [PATH=target/release]" ;; esac
    if [ "${CLAUDE_PLUGIN_ROOT:-}" = "$PWD" ]; then line+=" [CLAUDE_PLUGIN_ROOT=.]"; fi
    printf '%s\\n' "$line"
    if [ "$line" = "${FAIL_ON:-}" ]; then return 2; fi
}
sudo() { record "sudo $*"; }
shellcheck() { record "shellcheck $*"; }
bash() { record "bash $*"; }
cargo() {
    record "cargo $* [Z=${ZSTD_SYS_USE_PKG_CONFIG:-}]"
}
git() {
    case "$1" in cat-file | fetch) record "git $*" ;; *) command git "$@" ;; esac
}
python3() {
    record "python3 $*" || return
    # The move proof's mutated copy differs from the original: exit 1, unless
    # MUTATED_EXIT says otherwise.
    case "$*" in *moved_fn_bodies/mutated*) return "${MUTATED_EXIT:-1}" ;; esac
}
"""

FIXTURES = "scripts/tests/fixtures/moved_fn_bodies"
# In the order in which the shell gives them, which its locale decides.
SHELL_SCRIPTS = subprocess.run(
    ["bash", "-c", "echo bin/*.sh launch.sh scripts/*.sh scripts/lib/*.sh"], cwd=ROOT, capture_output=True, text=True
).stdout.strip()
REGRESSION = [
    *(
        f"python3 -m unittest discover -s scripts/tests -p {pattern}"
        for pattern in (
            "test_ci_review*.py",
            "test_ci_low_risk*.py",
            "test_ci_resolver_closes_issues.py",
            "test_ci_held_merge_is_not_a_failure.py",
            "test_ci_proved_together.py",
            "test_ci_judges.py",
            "test_ci_start.py",
            "test_ci_admission.py",
            "test_ci_merge_receipt.py",
            "test_ci_earlier_attempts.py",
            "test_ci_merged_commit.py",
            "test_ci_platform_selection.py",
            "test_ci_decisions.py",
            "test_ci_docs_paths_contract.py",
            "test_ci_coverage.py",
            "test_ci_release_tags.py",
            "test_no_main_comparison_guard.py",
            "test_check_index_cost.py",
            "test_check_file_lengths.py",
            "test_codebase_diagrams.py",
            "test_diagram_*.py",
            "test_ci_environment.py",
            "test_ci_stages.py",
            "test_ci_rattle.py",
            "test_proof_record.py",
            "test_rattle_workflows.py",
            "test_decision_surface.py",
            "test_rust_facts.py",
            "test_rattle_toolchain.py",
            "test_release_publication.py",
            "test_ci_job_retry*.py",
            "test_ci_job_log.py",
            "test_ci_job_cancelled.py",
            "test_ci_newer_run.py",
            "test_ci_session_failure.py",
            "test_ci_no_answer*.py",
            "test_ci_evidence_of_a_silence.py",
            "test_ci_failure_in_a_pipe.py",
            "test_ci_tested_binary.py",
            "test_ci_unit.py",
            "test_ci_build_cache.py",
            "test_proved_sources.py",
            "test_smoke_claude_plugin.py",
            "test_install_release_state.py",
            "test_check_sbom_identity.py",
            "test_verify_staged_release.py",
            "test_claude_bootstrap_platforms.py",
            "test_discovery_nudge_hooks.py",
            "test_check_marketplace_pins*.py",
            "test_marketplace_pins_workflow.py",
        )
    ),
    "python3 -m unittest scripts/tests/test_check_doc_claims.py "
    "scripts/tests/test_doc_claim_sources.py scripts/tests/test_check_moved_fn_bodies.py "
    "scripts/tests/test_bootstrap_pins.py scripts/tests/test_smoke_binary.py",
    f"python3 scripts/check_moved_fn_bodies.py dir:{FIXTURES}/before dir:{FIXTURES}/after "
    "lib.rs lib_tests.rs",
    f"python3 scripts/check_moved_fn_bodies.py dir:{FIXTURES}/before dir:{FIXTURES}/mutated "
    "lib.rs lib_tests.rs",
    "python3 scripts/sync_portable_skills.py --check",
    "python3 scripts/check_distribution_identity.py",
    "python3 scripts/test_plugin_bootstrap.py",
    "bash scripts/run-supply-chain-audit.sh",
    "python3 -I scripts/proved_sources.py --check",
    "python3 -I scripts/check_file_lengths.py",
    f"shellcheck -S warning -x {SHELL_SCRIPTS}",
    "cargo fmt --all --check [Z=]",
]

PLUGIN = "plugins/ai-architect-mcp-codebase"
CORPUS = (ROOT / "benches/corpora/rust-self/corpus.toml").read_text(encoding="utf-8")
PINNED = re.search(r'^git_rev = "([0-9a-f]{40})"$', CORPUS, re.MULTILINE)[1]
LOOK = f"git cat-file -e {PINNED}^{{commit}}"
FETCH = f"{ASKS} git -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60 fetch --quiet --depth 1 origin {PINNED}"
BENCH = "--release --locked -p bench-end-result --bin bench_end_result"
PIP = (
    'log="$(mktemp)"; python3 -m pip install --disable-pip-version-check --log "$log" PyYAML==6.0.3'
    ' || { grep "Could not fetch URL" "$log" >&2; exit 1; }'
)
E2E = [
    f"{ASKS} sudo sh -c apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config",
    f"{ASKS} cargo fetch --locked",
    "cargo build --release --locked --bin ai-architect-mcp-codebase [Z=1]",
    f"cargo build {BENCH} [Z=1]",
    f"python3 scripts/smoke_binary.py {BINARY}",
    "python3 scripts/smoke_portable_hosts.py [PATH=target/release]",
    "python3 scripts/smoke_claude_plugin.py [CLAUDE_PLUGIN_ROOT=.]",
    "python3 scripts/smoke_mcpb.py",
    f"python3 scripts/check_index_cost.py {BINARY}",
    LOOK,
    f"cargo run {BENCH} -- --all --binary {BINARY} [Z=1]",
    f"{ASKS} sh -c {PIP}",
    f"bash scripts/run-codex-validators.sh {PLUGIN} {PLUGIN}/skills/understand-codebase "
    f"{PLUGIN}/skills/impact-analysis {PLUGIN}/skills/validate-change-plan",
    "cargo clippy --release --locked --workspace --all-targets -- -D warnings [Z=1]",
    "cargo test --release --locked --doc [Z=1]",
]


def run_main(script, *arguments, cwd=ROOT, **variables):
    """`main` of a stage script, every tool recorded; returns the result and
    its list of calls."""
    environment = {**os.environ, **variables}
    result = subprocess.run(
        ["bash", "-c", f'source "$1"; {RECORDER}\nshift; main "$@"', "probe", str(SCRIPTS / script), *arguments],
        capture_output=True,
        text=True,
        cwd=cwd,
        env=environment,
    )
    return result, result.stdout.splitlines()


def triggers(workflow):
    """The `on:` block of a workflow, up to the next top-level key."""
    lines = (WORKFLOWS / workflow).read_text().splitlines()
    start = lines.index("on:") + 1
    block = []
    for line in lines[start:]:
        if line and not line[0].isspace() and not line.startswith("#"):
            break
        block.append(line)
    return "\n".join(block)


def sha(body):
    return hashlib.sha256(body.encode()).hexdigest()


class StageWiringTests(unittest.TestCase):
    def test_the_stages_run_their_scripts(self):
        stages = json.loads((ROOT / "ci.json").read_text())
        self.assertEqual(stages["regression"], "bash scripts/ci_regression.sh")
        self.assertEqual(stages["e2e"], "bash scripts/ci_e2e.sh")
        self.assertEqual(stages["environment"], "bash scripts/ci_environment.sh")

    def test_the_duplicate_ci_workflow_is_gone(self):
        self.assertFalse((WORKFLOWS / "ci.yml").exists())

    def test_fuzz_and_windows_build_no_longer_run_on_pull_requests(self):
        # The design's non-goal: these workflows stop running on pull requests
        # (single-ci-design.md); fuzzing keeps its daily schedule.
        for name in ("fuzz.yml", "windows-build.yml"):
            self.assertNotIn("pull_request", triggers(name), name)
        self.assertIn("schedule:", triggers("fuzz.yml"))


class RegressionStageTests(unittest.TestCase):
    def test_every_check_runs_once_in_order_and_formatting_is_last(self):
        result, calls = run_main("ci_regression.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, REGRESSION)

    def test_every_failing_check_stops_the_stage_where_it_fails(self):
        for index, call in enumerate(REGRESSION):
            with self.subTest(call=call):
                result, calls = run_main("ci_regression.sh", FAIL_ON=call)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(calls, REGRESSION[: index + 1])

    def test_the_mutated_copy_must_exit_exactly_one(self):
        # 0: the proof accepted a copy that drops a `#[should_panic]`; 2: the
        # proof crashed. Neither is the difference it must report.
        mutated = next(i for i, call in enumerate(REGRESSION) if "/mutated " in call)
        for code in ("0", "2"):
            with self.subTest(exit=code):
                result, calls = run_main("ci_regression.sh", MUTATED_EXIT=code)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("must exit 1", result.stderr)
                self.assertEqual(calls, REGRESSION[: mutated + 1])

    def test_every_script_test_file_runs_in_a_stage(self):
        # A test file no stage runs is the failure ADR-0057 removed: it is
        # green because nothing reads it. `contract` runs its own guard test
        # from pipeline.yml; every other file must be in this stage's calls.
        patterns, named = [], set()
        for call in REGRESSION:
            words = call.split()
            if words[:3] != ["python3", "-m", "unittest"]:
                continue
            if "discover" in words:
                patterns.append(words[words.index("-p") + 1])
            else:
                named |= {Path(word).name for word in words[3:]}
        pipeline = (WORKFLOWS / "pipeline.yml").read_text()
        named |= {*re.findall(r"run: python3 -I scripts/tests/(test_\w+\.py)", pipeline)}
        files = sorted(path.name for path in (SCRIPTS / "tests").glob("test_*.py"))
        self.assertGreater(len(files), 20)
        unrun = [f for f in files if f not in named and not any(fnmatch(f, p) for p in patterns)]
        self.assertEqual(unrun, [])

    def test_a_reintroduced_proof_gate_fails_the_stage(self):
        for name in ("gate.sh", "gate.d"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                (Path(directory) / "scripts").mkdir()
                (Path(directory) / "scripts" / name).write_text("")
                result, calls = run_main("ci_regression.sh", cwd=directory)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("must stay removed", result.stderr)
                self.assertEqual(calls, [])


class E2eStageTests(unittest.TestCase):
    def test_one_release_build_then_everything_that_reads_it(self):
        result, calls = run_main("ci_e2e.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, E2E)

    def test_every_failing_call_stops_the_stage_where_it_fails(self):
        for index, call in enumerate(E2E):
            if call == LOOK:
                continue
            with self.subTest(call=call):
                result, calls = run_main("ci_e2e.sh", FAIL_ON=call)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(calls, E2E[: index + 1])

    def test_a_pinned_corpus_that_the_checkout_lacks_is_fetched_by_its_commit(self):
        result, calls = run_main("ci_e2e.sh", FAIL_ON=LOOK)
        self.assertEqual(result.returncode, 0, result.stderr)
        looked = E2E.index(LOOK) + 1
        self.assertEqual(calls, [*E2E[:looked], FETCH, *E2E[looked:]])

    def test_the_benchmark_scores_the_binary_that_the_stage_built_on_every_corpus(self):
        # Without `--binary` the harness builds a server of its own first (benches/README.md).
        scores = f"cargo run {BENCH} -- --all --binary {BINARY} [Z=1]"
        self.assertEqual([call for call in E2E if call.startswith("cargo run ")], [scores])
        built = E2E.index("cargo build --release --locked --bin ai-architect-mcp-codebase [Z=1]")
        self.assertLess(built, E2E.index(scores))

    def test_compile_makes_the_calls_of_the_stage_that_compile_and_no_other(self):
        # What the build cache of this job holds (test_ci_build_cache.py).
        result, calls = run_main("ci_e2e.sh", "compile")
        self.assertEqual(result.returncode, 0, result.stderr)
        starts = ("cargo ", f"{ASKS} cargo ", f"{ASKS} sudo ")
        compiles = [call for call in E2E if call.startswith(starts) and not call.startswith("cargo run ")]
        self.assertEqual(calls, compiles)

    def test_an_unknown_argument_runs_nothing(self):
        result, calls = run_main("ci_e2e.sh", "smoke")
        self.assertEqual((result.returncode, calls), (2, []))


class CodexValidatorFetchTests(unittest.TestCase):
    """run-codex-validators.sh in a copy whose pins name two fake bodies, with
    `curl` replaced by a stub that serves them and records its arguments."""

    PLUGIN_BODY = "import sys; print('PLUGIN', sys.argv[1])"
    SKILL_BODY = "import sys; print('SKILL', sys.argv[1])"

    def pins(self):
        return {
            "plugin": {"url": "https://example.test/plugin", "sha256": sha(self.PLUGIN_BODY)},
            "skill": {"url": "https://example.test/skill", "sha256": sha(self.SKILL_BODY)},
        }

    def run_validators(self, served, pins):
        with tempfile.TemporaryDirectory() as directory:
            directory = Path(directory)
            (directory / "scripts").mkdir()
            script = directory / "scripts" / "run-codex-validators.sh"
            shutil.copy(SCRIPTS / "run-codex-validators.sh", script)
            (directory / "scripts" / "lib").mkdir()
            shutil.copy(SCRIPTS / "lib" / "pinned-fetch.sh", directory / "scripts" / "lib")
            put_beside(directory / "scripts")
            (directory / "scripts" / "codex-validators.json").write_text(json.dumps(pins))
            bodies = directory / "bodies"
            bodies.mkdir()
            for name, body in served.items():
                (bodies / name).write_text(body)
            stub = directory / "bin" / "curl"
            stub.parent.mkdir()
            stub.write_text(
                "#!/usr/bin/env bash\n"
                f'printf "%s\\n" "$*" >> "{directory}/curl.log"\n'
                "for last; do :; done\n"
                'while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done\n'
                f'cp "{bodies}/${{last##*/}}" "$out"\n'
            )
            stub.chmod(0o755)
            result = subprocess.run(
                ["bash", str(script), "the-plugin", "skill-a", "skill-b"],
                capture_output=True,
                text=True,
                env={**os.environ, "PATH": f"{stub.parent}:{os.environ['PATH']}"},
            )
            log = directory / "curl.log"
            result.curl = log.read_text().splitlines() if log.exists() else []
            return result

    def test_bodies_that_match_their_pins_validate_the_plugin_and_every_skill(self):
        served = {"plugin": self.PLUGIN_BODY, "skill": self.SKILL_BODY}
        result = self.run_validators(served, self.pins())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            ["PLUGIN the-plugin", "SKILL skill-a", "SKILL skill-b"],
        )
        self.assertEqual(
            [line.rsplit(" ", 1)[1] for line in result.curl],
            ["https://example.test/plugin", "https://example.test/skill"],
        )
        for line in result.curl:
            for flag in ("--fail", "--proto =https", "--proto-redir =https", "--tlsv1.2"):
                self.assertIn(flag, line)

    def test_a_body_that_differs_from_its_pin_is_never_executed(self):
        for changed in ("plugin", "skill"):
            with self.subTest(changed=changed):
                served = {"plugin": self.PLUGIN_BODY, "skill": self.SKILL_BODY}
                served[changed] = "import sys; print('EXECUTED'); sys.exit(0)"
                result = self.run_validators(served, self.pins())
                self.assertEqual(result.returncode, 1)
                self.assertIn("pinned body changed", result.stderr)
                self.assertEqual(result.stdout, "")

    def test_a_broken_pins_file_stops_before_its_fetch(self):
        served = {"plugin": self.PLUGIN_BODY, "skill": self.SKILL_BODY}
        missing_skill = self.pins()
        del missing_skill["skill"]
        empty_url = self.pins()
        empty_url["plugin"]["url"] = ""
        for pins, fetched in ((missing_skill, 1), (empty_url, 0)):
            with self.subTest(pins=pins):
                result = self.run_validators(served, pins)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")
                self.assertEqual(len(result.curl), fetched)

    def test_the_pins_name_immutable_openai_commits_and_full_digests(self):
        pins = json.loads((SCRIPTS / "codex-validators.json").read_text())
        self.assertEqual(set(pins), {"plugin", "skill"})
        repositories = {"plugin": "openai/codex", "skill": "openai/skills"}
        for name, pin in pins.items():
            self.assertEqual(set(pin), {"url", "sha256"})
            prefix = f"https://raw.githubusercontent.com/{repositories[name]}/"
            self.assertTrue(pin["url"].startswith(prefix), pin["url"])
            commit = pin["url"][len(prefix) :].split("/", 1)[0]
            self.assertRegex(commit, r"^[0-9a-f]{40}$")
            self.assertRegex(pin["sha256"], r"^[0-9a-f]{64}$")

    def test_the_fetch_needs_no_github_token(self):
        text = (SCRIPTS / "run-codex-validators.sh").read_text()
        code = "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("#"))
        self.assertNotRegex(code, r"\bgh (api|auth)\b")
        self.assertNotIn("GH_TOKEN", code)
        self.assertNotIn("GITHUB_TOKEN", code)



# A stand-in for cargo-audit or cargo-deny, shipped in a fake release archive. It
# records its arguments and exits 2 when its line is FAIL_ON. Given the fixture
# tree, it names the fixture's advisory as the real tool does: only from a whole
# tree (the vulnerable lock; for cargo-deny also a package manifest and a
# target), cargo-audit on stdout and cargo-deny on stderr. FIXTURE_TOOL and
# FIXTURE make one tool misbehave there instead. Every call must come with a
# CARGO_HOME other than the job's, whose index holds nothing from the job's
# (`stale`), and whose crate archives and sources are the job's directories.
FAKE_TOOL = """#!/usr/bin/env bash
tool="$(basename "$0")"
line="$tool $*"
printf '%s\\n' "$line" >> "$TOOL_LOG"
if [ -z "${CARGO_HOME:-}" ] || [ "$CARGO_HOME" = "$JOB_HOME" ] \\
  || [ -e "$CARGO_HOME/registry/index/stale" ] \\
  || [ ! -d "$CARGO_HOME/registry/cache" ] || [ ! -d "$CARGO_HOME/registry/src" ] \\
  || [ "$(cd "$CARGO_HOME/registry/cache" && pwd -P)" != "$(cd "$JOB_HOME/registry/cache" && pwd -P)" ] \\
  || [ "$(cd "$CARGO_HOME/registry/src" && pwd -P)" != "$(cd "$JOB_HOME/registry/src" && pwd -P)" ]; then
  echo "error: CARGO_HOME is not this run's, over the job's crates" >&2; exit 3
fi
case "$*" in
  *fixture*)
    if [ "$tool" = cargo-audit ]; then
      lock="$3"; out=1
    else
      dir="$(dirname "$2")"; lock="$dir/Cargo.lock"; out=2
      if ! grep -qx '\\[package\\]' "$2" || [ ! -f "$dir/src/lib.rs" ]; then
        echo "error: the manifest names no package with a target" >&2; exit 1
      fi
    fi
    if [ -z "${NOMINAL_FIXTURE:-}" ] \
      && { ! grep -q 'name = "smallvec"' "$lock" || ! grep -q 'version = "1.6.0"' "$lock"; }; then
      echo "error: $lock is not a lock file" >&2; exit 1
    fi
    mode=reports
    if [ "${FIXTURE_TOOL:-}" = "$tool" ]; then mode="$FIXTURE"; fi
    case "$mode" in
      reports) echo "error[vulnerability]: RUSTSEC-2021-0003" >&$out; exit 1 ;;
      silent) exit 0 ;;
      warns) echo "warning: RUSTSEC-2021-0003" >&$out; exit 0 ;;
      crashes) echo "error: failed to fetch the advisory database" >&$out; exit 1 ;;
      unanswered) echo "  [7] Could not connect to server (Failed to connect to github.com port 443)" >&2; exit 1 ;;
    esac ;;
esac
if [ -n "${NOMINAL_FIXTURE:-}" ] && [ "$tool" = cargo-audit ] && [ ! -f "$3" ]; then
  echo "error: expected one existing lock path" >&2; exit 1
fi
if [ "$line" = "${FAIL_ON:-}" ]; then exit 2; fi
"""

# A second member of each archive, at the path the other tool takes in the
# script's bin/: extracting a whole archive would put it there.
IMPOSTOR = """#!/usr/bin/env bash
printf 'IMPOSTOR %s\\n' "$*" >> "$TOOL_LOG"
"""

LOCKS = ("Cargo.lock", "fuzz/Cargo.lock")


def tree_calls(*locks):
    """The two calls the script makes on each committed lock."""
    calls = []
    for lock in locks:
        manifest = f"{lock.rpartition('/')[0] or '.'}/Cargo.toml"
        calls += [
            f"cargo-audit audit --file {lock}",
            f"cargo-deny --manifest-path {manifest} --locked --all-features --workspace"
            " --config deny.toml check -D index-failure -D index-cache-load-failure",
        ]
    return calls


AUDIT = [
    "cargo-deny --manifest-path <fixture>/Cargo.toml check advisories",
    "cargo-audit audit --file <fixture>/Cargo.lock",
    *tree_calls(*LOCKS),
]


def fake_archive(member, other):
    """A gzipped tar holding FAKE_TOOL at `member`, as the release archive does,
    and IMPOSTOR at `bin/<other>`."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for path, text in ((member, FAKE_TOOL), (f"bin/{other}", IMPOSTOR)):
            body = text.encode()
            entry = tarfile.TarInfo(path)
            entry.size, entry.mode = len(body), 0o755
            archive.addfile(entry, io.BytesIO(body))
    return buffer.getvalue()


class SupplyChainAuditTests(unittest.TestCase):
    """run-supply-chain-audit.sh in a copy whose pins name two fake release
    archives, with `curl` serving them and `uname` naming the system."""

    MEMBERS = {"cargo-audit": "audit-dir/cargo-audit", "cargo-deny": "deny-dir/cargo-deny"}

    def run_audit(
        self,
        served=None,
        pins=None,
        system=("Linux", "x86_64"),
        locks=LOCKS,
        start=".",
        extra_files=(),
        home_from="CARGO_HOME",
        job_crates=True,
        nominal_fixture=False,
        **variables,
    ):
        others = {"cargo-audit": "cargo-deny", "cargo-deny": "cargo-audit"}
        archives = {
            name: fake_archive(member, others[name]) for name, member in self.MEMBERS.items()
        }
        if pins is None:
            pins = {
                name: {
                    "url": f"https://example.test/{name}.tar.gz",
                    "sha256": hashlib.sha256(body).hexdigest(),
                    "member": self.MEMBERS[name],
                }
                for name, body in archives.items()
            }
        archives.update(served or {})
        with tempfile.TemporaryDirectory() as directory:
            directory = Path(directory)
            scripts = directory / "scripts"
            (scripts / "lib").mkdir(parents=True)
            shutil.copy(SCRIPTS / "run-supply-chain-audit.sh", scripts)
            shutil.copy(SCRIPTS / "lib" / "pinned-fetch.sh", scripts / "lib")
            put_beside(scripts)
            fixture = scripts / "tests" / "fixtures" / "supply_chain"
            if nominal_fixture:
                # The path tests need only a neutral, dependency-free stand-in.
                # The fake scanners emit the expected diagnostic themselves.
                fixture.mkdir(parents=True)
                (fixture / "manifest.toml").write_text(
                    '[package]\nname = "audit-probe"\nversion = "0.0.0"\n'
                )
                (fixture / "vulnerable.lock").touch()
            else:
                shutil.copytree(SCRIPTS / "tests" / "fixtures" / "supply_chain", fixture)
            (scripts / "supply-chain-tools.json").write_text(json.dumps(pins))
            served_dir = directory / "served"
            served_dir.mkdir()
            for name, body in archives.items():
                (served_dir / f"{name}.tar.gz").write_bytes(body)
            stubs = directory / "stubs"
            stubs.mkdir()
            (stubs / "curl").write_text(
                "#!/usr/bin/env bash\n"
                f'printf "%s\\n" "$*" >> "{directory}/curl.log"\n'
                'if [ -n "${CURL_SAYS:-}" ]; then printf "%s\\n" "$CURL_SAYS" >&2; exit 1; fi\n'
                "for last; do :; done\n"
                'while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done\n'
                f'cp "{served_dir}/${{last##*/}}" "$out"\n'
            )
            (stubs / "uname").write_text(
                "#!/usr/bin/env bash\n"
                f'case "$1" in -s) echo {system[0]} ;; -m) echo {system[1]} ;; esac\n'
            )
            # Git itself, except `ls-files` when LS_FILES_FAILS is set.
            (stubs / "git").write_text(
                "#!/usr/bin/env bash\n"
                'if [ "$1" = ls-files ] && [ -n "${LS_FILES_FAILS:-}" ]; then\n'
                '  if [ "$LS_FILES_FAILS" = partial ]; then printf "Cargo.lock\\000"; fi\n'
                '  echo "fatal: cannot list the index" >&2; exit 128\n'
                "fi\n"
                f'exec {shutil.which("git")} "$@"\n'
            )
            for stub in stubs.iterdir():
                stub.chmod(0o755)
            # The committed locks, as `git ls-files` lists them.
            subprocess.run(["git", "init", "-q"], cwd=directory, check=True)
            if nominal_fixture:
                subprocess.run(
                    ["git", "config", "core.quotePath", "true"], cwd=directory, check=True
                )
            for lock in locks:
                (directory / lock).parent.mkdir(parents=True, exist_ok=True)
                (directory / lock).write_text("")
            if locks:
                subprocess.run(["git", "add", "--", *locks], cwd=directory, check=True)
            for extra in extra_files:
                (directory / extra).parent.mkdir(parents=True, exist_ok=True)
                (directory / extra).write_text("")
            temporary = directory / "tmp"
            temporary.mkdir()
            log = directory / "tools.log"
            # The job's CARGO_HOME, named by CARGO_HOME or by its default under
            # HOME: a cached index entry, a crate archive and its sources, or
            # nothing on a fresh runner.
            user = directory / "user"
            job_home = user / ".cargo" if home_from == "HOME" else directory / "job-home"
            kept = [
                job_home / "registry" / "index" / "stale",
                job_home / "registry" / "cache" / "kept.crate",
                job_home / "registry" / "src" / "kept" / "lib.rs",
            ] if job_crates else []
            for path in kept:
                path.parent.mkdir(parents=True)
                path.write_text("")
            environment = {
                **os.environ,
                "HOME": str(user),
                "CARGO_HOME": str(job_home),
                "JOB_HOME": str(job_home),
                **variables,
                "PATH": f"{stubs}:{os.environ['PATH']}",
                "TOOL_LOG": str(log),
                "TMPDIR": str(temporary),
                "NOMINAL_FIXTURE": "1" if nominal_fixture else "",
            }
            if home_from == "HOME":
                del environment["CARGO_HOME"]
            elif home_from == "relative":
                environment["CARGO_HOME"] = os.path.relpath(job_home, directory / start)
            result = subprocess.run(
                ["bash", os.path.relpath(scripts / "run-supply-chain-audit.sh", directory / start)],
                capture_output=True,
                text=True,
                cwd=directory / start,
                env=environment,
            )
            result.job_home_kept = all(path.exists() for path in kept)
            result.leftover = sorted(path.name for path in temporary.iterdir())
            calls = log.read_text().splitlines() if log.exists() else []
            result.scratch_in_tmpdir = any(f" {temporary}/" in call for call in calls)
            result.calls = [re.sub(r"/\S*/fixture/", "<fixture>/", call) for call in calls]
            curl_log = directory / "curl.log"
            result.curl = curl_log.read_text().splitlines() if curl_log.exists() else []
            return result

    def test_the_tools_must_see_the_fixture_then_check_this_tree(self):
        result = self.run_audit()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.calls, AUDIT)
        # The scratch directory holding the binaries and the fixture is made
        # under TMPDIR, and removed.
        self.assertTrue(result.scratch_in_tmpdir, result.calls)
        self.assertEqual(result.leftover, [])
        self.assertTrue(result.job_home_kept)
        self.assertEqual(
            [line.rsplit(" ", 1)[1] for line in result.curl],
            ["https://example.test/cargo-audit.tar.gz", "https://example.test/cargo-deny.tar.gz"],
        )
        for line in result.curl:
            for flag in ("--fail", "--proto =https", "--proto-redir =https", "--tlsv1.2"):
                self.assertIn(flag, line)

    def test_every_blocking_check_stops_the_run_where_it_fails(self):
        for index, call in enumerate(AUDIT[2:], start=2):
            with self.subTest(call=call):
                result = self.run_audit(FAIL_ON=call)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(result.calls, AUDIT[: index + 1])

    def test_every_committed_lock_is_checked(self):
        locks = ("Cargo.lock", "benchmarks/extra/Cargo.lock", "fuzz/Cargo.lock")
        result = self.run_audit(locks=locks)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.calls, AUDIT[:2] + tree_calls(*locks))

    def test_every_tool_reads_an_index_fetched_in_this_run(self):
        # The fake tools refuse the job's CARGO_HOME, or one without the job's
        # crates; the job's own is left as it was, links removed. A fresh
        # runner's has no crates yet.
        for home_from, job_crates in (("CARGO_HOME", True), ("HOME", True), ("CARGO_HOME", False)):
            with self.subTest(job_home_from=home_from, job_crates=job_crates):
                result = self.run_audit(home_from=home_from, job_crates=job_crates)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.calls, AUDIT)
                self.assertTrue(result.job_home_kept)

    def test_a_run_from_a_subdirectory_checks_the_same_trees(self):
        result = self.run_audit(start="fuzz")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.calls, AUDIT)

    def test_a_relative_cargo_home_is_resolved_from_the_invocation_directory(self):
        result = self.run_audit(start="fuzz", home_from="relative", nominal_fixture=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.calls, AUDIT)
        self.assertTrue(result.job_home_kept)

    def test_git_quoted_lock_paths_arrive_as_one_literal_argument(self):
        locks = ("Cargo.lock", "benchmarks/café example/Cargo.lock", "fuzz/Cargo.lock")
        result = self.run_audit(locks=locks, nominal_fixture=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.calls, AUDIT[:2] + tree_calls(*locks))

    def test_locks_that_cannot_be_listed_stop_before_any_check(self):
        result = self.run_audit(LS_FILES_FAILS="1", nominal_fixture=True)
        self.assertEqual(result.returncode, 128)
        self.assertIn("cannot list the index", result.stderr)
        self.assertEqual(result.calls, AUDIT[:2])

    def test_partial_git_lock_list_is_not_audited_after_failure(self):
        result = self.run_audit(LS_FILES_FAILS="partial", nominal_fixture=True)
        self.assertEqual(result.returncode, 128)
        self.assertIn("cannot list the index", result.stderr)
        self.assertEqual(result.calls, AUDIT[:2])

    def test_no_committed_root_lock_stops_before_any_check(self):
        for locks in ((), ("fuzz/Cargo.lock",)):
            with self.subTest(locks=locks):
                result = self.run_audit(locks=locks, nominal_fixture=True)
                self.assertEqual(result.returncode, 1)
                self.assertIn("no committed Cargo.lock at the repository root", result.stderr)
                self.assertEqual(result.calls, AUDIT[:2])

    def test_exceptions_at_the_top_level_stop_before_any_check(self):
        # cargo-deny would read them for every tree, the shipped one included.
        for name in ("deny.exceptions.toml", ".deny.exceptions.toml", ".cargo/deny.exceptions.toml"):
            with self.subTest(exceptions=name):
                result = self.run_audit(extra_files=(name,))
                self.assertEqual(result.returncode, 1)
                self.assertIn(f"{name} would apply to every tree", result.stderr)
                self.assertEqual(result.calls, AUDIT[:2])

    def test_a_tree_may_keep_exceptions_beside_its_manifest(self):
        result = self.run_audit(extra_files=("fuzz/deny.exceptions.toml",))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.calls, AUDIT)

    def test_each_archive_installs_its_one_tool(self):
        # Each archive also holds a file at the other tool's place in bin/.
        result = self.run_audit()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("IMPOSTOR", "\n".join(result.calls))

    def test_a_tool_that_misses_the_fixture_advisory_stops_the_run(self):
        # Silent: the tool saw nothing. Warns: it saw the advisory and would
        # not block on it. Crashes: it failed for another reason. Each way its
        # silence on this tree would prove nothing.
        for index, tool in enumerate(("cargo-deny", "cargo-audit")):
            for mode in ("silent", "warns", "crashes"):
                with self.subTest(tool=tool, fixture=mode):
                    result = self.run_audit(FIXTURE_TOOL=tool, FIXTURE=mode)
                    self.assertEqual(result.returncode, 1)
                    self.assertIn(f"{tool} did not report RUSTSEC-2021-0003", result.stderr)
                    self.assertEqual(result.calls, AUDIT[: index + 1])

    def test_the_word_for_a_silence_is_said_of_a_download_and_of_nothing_that_was_judged(self):
        """cargo-audit writes one text for a service that refuses and for one that does not answer, so its failure is
        for a person. cargo-deny asks the same service before it.
        source: scripts/run-supply-chain-audit.sh"""
        unanswered = {"FIXTURE": "unanswered"}
        cases = (
            ("curl, no answer", {"CURL_SAYS": SAID["curl"][0]}, True, 0),
            ("curl, a refusal", {"CURL_SAYS": SAID["curl"][1]}, False, 0),
            ("cargo-deny, no answer", {"FIXTURE_TOOL": "cargo-deny", **unanswered}, True, 1),
            ("cargo-deny, a refusal", {"FIXTURE_TOOL": "cargo-deny", "FIXTURE": "crashes"}, False, 1),
            ("cargo-deny, the advisory", {"NOMINAL": ""}, False, len(AUDIT)),
            ("cargo-audit", {"FIXTURE_TOOL": "cargo-audit", **unanswered}, False, 2),
        )
        for name, variables, silent, calls in cases:
            with self.subTest(name):
                result = self.run_audit(**variables)
                self.assertEqual(result.returncode != 0, calls != len(AUDIT), result.stderr)
                self.assertEqual(SILENCE in result.stderr.splitlines(), silent, result.stderr)
                self.assertEqual(result.calls, AUDIT[:calls])

    def test_an_archive_that_differs_from_its_pin_is_never_run(self):
        for name in self.MEMBERS:
            with self.subTest(changed=name):
                result = self.run_audit(served={name: b"not the pinned archive"})
                self.assertEqual(result.returncode, 1)
                self.assertIn("pinned body changed", result.stderr)
                self.assertEqual(result.calls, [])

    def test_a_broken_pins_file_stops_before_its_fetch(self):
        result = self.run_audit(pins={"cargo-audit": {"url": "", "sha256": "", "member": ""}})
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.curl, [])
        self.assertEqual(result.calls, [])

    def test_another_system_fails_before_any_fetch(self):
        for system in (("Darwin", "arm64"), ("Linux", "aarch64")):
            with self.subTest(system=system):
                result = self.run_audit(system=system)
                self.assertEqual(result.returncode, 1)
                self.assertIn("Linux x86_64 only", result.stderr)
                self.assertEqual(result.curl, [])

    def test_the_pins_name_upstream_release_archives_and_full_digests(self):
        pins = json.loads((SCRIPTS / "supply-chain-tools.json").read_text())
        self.assertEqual(set(pins), {"cargo-audit", "cargo-deny"})
        releases = {
            "cargo-audit": "https://github.com/rustsec/rustsec/releases/download/cargo-audit%2Fv",
            "cargo-deny": "https://github.com/EmbarkStudios/cargo-deny/releases/download/",
        }
        for name, pin in pins.items():
            self.assertEqual(set(pin), {"url", "sha256", "member"})
            self.assertTrue(pin["url"].startswith(releases[name]), pin["url"])
            self.assertIn("x86_64-unknown-linux-musl", pin["url"])
            self.assertRegex(pin["sha256"], r"^[0-9a-f]{64}$")
            self.assertTrue(pin["member"].endswith(f"/{name}"), pin["member"])

    def test_the_fixture_tree_carries_the_advisory_and_no_scanner_reads_it(self):
        fixture = SCRIPTS / "tests" / "fixtures" / "supply_chain"
        lock = (fixture / "vulnerable.lock").read_text()
        self.assertIn('name = "smallvec"\nversion = "1.6.0"', lock)
        self.assertIn('smallvec = "=1.6.0"', (fixture / "manifest.toml").read_text())
        self.assertEqual(sorted(fixture.glob("Cargo.*")), [])

    def test_the_daily_workflow_runs_the_same_script_and_no_pull_request(self):
        # The pull-request run moved into `regression`; the cron stays, since an
        # advisory lands against code that has not changed.
        on = triggers("supply-chain-audit.yml")
        self.assertNotIn("pull_request", on)
        self.assertNotIn("push:", on)
        self.assertIn("schedule:", on)
        workflow = (WORKFLOWS / "supply-chain-audit.yml").read_text()
        self.assertIn("bash scripts/run-supply-chain-audit.sh", workflow)
        self.assertNotIn("cargo install", workflow)

if __name__ == "__main__":
    unittest.main()

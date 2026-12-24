"""A step that asks a service with a command of its own: what it writes on its job when nobody answered, and when it was
refused (scripts/ci_silence.py, ADR-0061 point 8).

Each step and each script is played as a workflow starts it, with stand-ins that refuse a call that they do not know.
Each of its calls fails once. A command that only asks says the word for a silence and nothing for a refusal. One that
builds or judges says nothing, whatever it writes. The next attempt does all of it again.
"""

import base64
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

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(Path(__file__).resolve().parent)]
import check_index_cost  # noqa: E402
from silence_played import BASH, PROGRAM, SAID, Played, failing, put_beside, step_of  # noqa: E402
from test_ci_stages import ASKS, E2E, FETCH, LOOK  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
PIPELINES = ("pipeline", "pipeline-post-merge")
COMMIT = "a" * 40
ASK = "asks: "
APT = f"{ASK}sudo sh -c apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config"
FROM_MAIN = (
    "-c credential.helper= -c credential.helper=!gh auth git-credential -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60"
    " fetch --quiet --no-tags --unshallow origin refs/heads/main"
)


def shell(text):
    """How GitHub starts a step of bash in these workflows.
    source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idstepsshell"""
    return [BASH, "--noprofile", "--norc", "-eo", "pipefail", "-c", text]


def curled(*arguments, out, url):
    return f"{ASK}curl {' '.join(arguments)} --output {out} {url}"


class Plays(unittest.TestCase):
    def setUp(self):
        self.place = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.played = Played(self.place)

    def holds(self, command, calls, does=None, **how):
        """`calls`: each call of the command in order, `asks: ` before the ones that only ask. `does`: what a call does
        that is not nothing. One that ends with a code of its own is a question, and no is an answer to it."""
        does, plain = does or {}, [call.removeprefix(ASK) for call in calls]
        good = {call: does.get(call, "") for call in plain}
        code, said, made, why = self.played.run(command, good, **how)
        self.assertEqual((code, said, made), (0, False, plain), why)
        for index, call in enumerate(plain):
            asks, words = calls[index] != call, SAID.get(call.split()[0], SAID["git"])
            if good[call].startswith("exit "):
                continue
            for text, silent in zip(words, (asks, False)):
                with self.subTest(call, says=text):
                    code, said, made, why = self.played.run(command, good | {call: failing(text)}, **how)
                    self.assertEqual((code != 0, said, made), (True, silent, plain[: index + 1]), why)
                    if asks:
                        self.assertIn(text, why)


class StepsThatAsk(Plays):
    def setUp(self):
        super().setUp()
        # The checkout of the job, of which only what the calls name is read.
        for name in ("scripts", "benches"):
            (self.place / name).symlink_to(ROOT / name)

    def test_the_stage_of_the_release_build(self):
        calls = [call.partition(" [")[0].replace(f"{ASKS} ", ASK) for call in E2E]
        calls.insert(calls.index(LOOK) + 1, FETCH.replace(f"{ASKS} ", ASK))
        self.holds([BASH, "scripts/ci_e2e.sh"], calls, {LOOK: "exit 1"})

    def test_the_tools_of_the_stage_of_the_tests(self):
        calls = [
            APT,
            f"{ASK}cargo install cargo-llvm-cov --locked --version ^0.8 --root target/ci-tools",
            f"{ASK}cargo fetch --locked",
            f"{ASK}rustup component add llvm-tools-preview",
            "cargo llvm-cov show-env --sh",
        ]
        self.holds(shell("source scripts/ci_unit.sh; tools; coverage all"), calls)

    def test_the_stage_on_each_system(self):
        smoke = "python3 scripts/smoke_binary.py target/release/ai-architect-mcp-codebase"
        run = "cargo run --release --locked --bin ai-architect-mcp-codebase -- install --dry-run"
        for system, first in (("linux", [APT]), ("macos", [])):
            calls = [*first, f"{ASK}cargo fetch --locked", run, smoke]
            self.holds([BASH, "scripts/ci_environment.sh"], calls, CI_OS=system, CI_WORK=str(self.place))
        pinned = re.search(r"readonly_sha=([0-9a-f]{40})\n", (ROOT / "scripts/ci_environment.sh").read_text())[1]
        there = "https://github.com/jhipster/jhipster-sample-app.git"
        as_it_is = "-c core.eol=lf -c core.autocrlf=false -c core.longpaths=true"
        calls = [
            "mktemp -d <place>/jhipster.XXXXXX",
            "git -C <place>/work init -q",
            f"{ASK}git -C <place>/work -c credential.helper= fetch -q --no-tags --depth=1 {there} {pinned}",
            f"git -C <place>/work {as_it_is} checkout -q --detach {pinned}",
            "python3 scripts/smoke_jhipster_http.py --require-windows the.exe <place>/work"
            " scripts/fixtures/jhipster-http <place>",
        ]
        command = shell(f"source scripts/ci_environment.sh; probe_windows_compiler_http the.exe {self.place}")
        self.holds(command, calls, {calls[0]: f"echo {self.place}/work"})

    def test_the_crates_of_every_lock(self):
        locks = "git ls-files -- Cargo.lock */Cargo.lock"
        calls = [
            locks,
            f"{ASK}cargo fetch --locked --manifest-path ./Cargo.toml",
            f"{ASK}cargo fetch --locked --manifest-path fuzz/Cargo.toml",
        ]
        does = {locks: "printf 'Cargo.lock\\nfuzz/Cargo.lock\\n'"}
        self.holds([BASH, "scripts/ci_cache.sh", "regression"], calls, does)

    def test_the_corpora_of_the_benchmark(self):
        """In a step of its own of each job that has a checkout of one commit alone."""
        run = "source scripts/lib/pinned-corpora.sh && pinned_corpora"
        for job in ("unit-suite", "e2e"):
            steps = yaml.safe_load((WORKFLOWS / "pipeline.yml").read_text())["jobs"][job]["steps"]
            self.assertIn(run, [step.get("run") for step in steps])
        self.holds(shell(run), [LOOK, FETCH.replace(f"{ASKS} ", ASK)], {LOOK: "exit 1"})

    def test_the_merge_that_the_run_after_it_tests(self):
        take = f"git checkout --quiet --detach {COMMIT}"
        self.holds([BASH, "scripts/ci_merged_commit.sh"], [f"{ASK}git {FROM_MAIN}", take], MERGE=COMMIT)

    def test_the_merge_that_is_proved_with_the_program_of_main(self):
        (self.place / "scripts").unlink()
        (self.place / "main").mkdir()
        (self.place / "main/scripts").symlink_to(ROOT / "scripts")
        run = step_of("workflows/rattle-proof.yml", "proof", "Take the merge to judge from the history of main")
        calls = [f"{ASK}git -C judged {FROM_MAIN}", f"git -C judged checkout --quiet --detach {COMMIT}"]
        self.holds(shell(run), calls, MERGE=COMMIT)

    def test_a_pinned_file(self):
        pins = json.loads((ROOT / "scripts/codex-validators.json").read_text())
        pin = pins["plugin"]
        options = ["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https"]
        call = curled(*options, "--tlsv1.2", "--retry", "3", out="<place>/body", url=pin["url"])
        fetch = f'source scripts/lib/pinned-fetch.sh; pinned_fetch "{pin["url"]}" "$SHA256" "{self.place}/body"'
        does = {call.removeprefix(ASK): f"echo body > {self.place}/body"}
        self.holds(shell(fetch), [call], does, SHA256=hashlib.sha256(b"body\n").hexdigest())
        # A body that is not the pinned one is no silence.
        code, said, _, why = self.played.run(shell(fetch), does, SHA256="0" * 64)
        self.assertEqual((code, said), (1, False))
        self.assertIn("pinned body changed", why)

    def test_the_corpus_of_the_cost_of_an_index(self):
        there = f"{self.place}/django"
        clone = f"--quiet --depth 1 --branch {check_index_cost.DJANGO_TAG} {check_index_cost.DJANGO_URL} <place>/django"
        head = "git -C <place>/django rev-parse HEAD"
        program = "import check_index_cost, pathlib, sys; check_index_cost.fetch_django(pathlib.Path(sys.argv[1]))"
        does = {head: f"echo {check_index_cost.DJANGO_COMMIT}"}
        command = [sys.executable, "-c", program, there]
        self.holds(command, [f"{ASK}git clone {clone}", head], does, cwd=ROOT / "scripts")

    def test_the_claude_cli_of_the_stages_that_install_the_plugin(self):
        for name in PIPELINES:
            for job in ("environment", "install"):
                run = step_of(f"workflows/{name}.yml", job, "Install the Claude Code CLI")
                calls = [f"{ASK}npm ci --prefix <place>/.github/claude-cli"]
                self.holds(shell(run), calls, GITHUB_WORKSPACE=str(self.place))

    def test_the_isolation_of_the_programs_that_a_session_starts(self):
        run = step_of("workflows/claude.yml", "claude", "Install subprocess isolation")
        # Whether this machine has the file does not matter to the calls that ask.
        run = run.replace("/proc/sys/kernel/apparmor_restrict_unprivileged_userns", "scripts/ci_start.py")
        calls = [
            f"{ASK}sudo sh -c apt-get update && apt-get install --no-install-recommends -y bubblewrap socat",
            "sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0",
            "bwrap --version",
        ]
        self.holds(shell(run), calls)
        (self.place / "ubuntu.sources").write_text("a source\n")
        only = "-o Dir::Etc::sourcelist=<place>/ubuntu.sources -o Dir::Etc::sourceparts=/dev/null"
        calls[:1] = [
            f"{ASK}sudo apt-get {only} update --error-on=any",
            f"{ASK}sudo apt-get {only} install -y --no-install-recommends bubblewrap socat",
        ]
        calls.append("bwrap --unshare-user --unshare-pid --ro-bind / / --proc /proc true")
        for file, job in (("claude-review", "review"), ("claude-security-review", "security-review")):
            run = step_of(f"workflows/{file}.yml", job, "bubblewrap")
            run = run.replace("/etc/apt/sources.list.d/ubuntu.sources", f"{self.place}/ubuntu.sources")
            self.holds(shell(run), calls)

    def test_the_search_of_the_fuzzer(self):
        for name, call in (
            ("Install Linux build deps", APT),
            ("Install cargo-fuzz", f"{ASK}cargo install cargo-fuzz --locked"),
            ("Fetch the crates", f"{ASK}cargo +nightly fetch --locked --manifest-path fuzz/Cargo.toml"),
        ):
            self.holds(shell(step_of("workflows/fuzz.yml", "fuzz", name)), [call])

    def test_the_build_for_windows(self):
        build = "cargo build --locked --release --bin ai-architect-mcp-codebase --target x86_64-pc-windows-msvc"
        run = step_of("workflows/windows-build.yml", "windows-build", "Build")
        self.holds(shell(run), [f"{ASK}cargo fetch --locked", build])

    def test_the_copies_of_the_other_repository(self):
        run = step_of("workflows/marketplace-pins.yml", "canonical-drift", "Diff against canonical")
        run = run.replace("/tmp/canonical-", f"{self.place}/canonical-")
        files = re.findall(r"\b(?:check_)?marketplace_pins\w*\.py\b", run)
        self.assertGreater(len(files), 1)
        raw = "https://raw.githubusercontent.com/cdeust/Cortex/main/scripts"
        calls = [f"{ASK}curl -fsSL {raw}/{name} -o <place>/canonical-{name}" for name in files]
        gives = "cp {0}/scripts/{1} {0}/canonical-{1}"
        does = {call.removeprefix(ASK): gives.format(self.place, name) for call, name in zip(calls, files)}
        self.holds(shell(run), calls, does)
        # One that differs is for a person to look at, and so is each after it.
        does[calls[0].removeprefix(ASK)] = f"echo another > {self.place}/canonical-{files[0]}"
        code, said, made, _ = self.played.run(shell(run), does)
        self.assertEqual((code, said, len(made)), (1, False, len(files)))

    def test_the_bootstrap_of_the_compiler(self):
        source = json.loads((ROOT / "scripts/rattle-tools.json").read_text())["rattle"]["source"]
        leg = "actions/rattle-leg/action.yml"
        calls = [
            "git init --quiet upstream",
            f"{ASK}git -C upstream fetch --quiet --depth 1 {source} {COMMIT}",
            f"git -C upstream checkout --quiet --detach {COMMIT}",
        ]
        self.holds(shell(step_of(leg, None, "Check out Rattle at the admitted commit")), calls, COMMIT=COMMIT)
        (self.place / "upstream/antt").mkdir(parents=True)
        calls = [
            f"{ASK}rustup target add x86_64-unknown-linux-musl",
            f"{ASK}cargo fetch --locked",
            "timeout --kill-after=60 315m bash scripts/rattle_bootstrap.sh <place>/upstream",
        ]
        self.holds(shell(step_of(leg, None, "build")), calls, PREVIOUS="")

    def test_the_admission_of_the_compiler(self):
        compare = f"gh api repos/anthropics/rattle/compare/{COMMIT}...main --jq .status"
        tags = "gh api repos/o/r/git/matching-refs/tags/rattle-toolchain-aaaaaaaa --jq length"
        command = [BASH, "scripts/admit_rattle_toolchain.sh", COMMIT]
        does = {compare: "echo ahead", tags: "echo 0"}
        self.holds(command, [f"{ASK}{compare}", f"{ASK}{tags}"], does, GITHUB_REPOSITORY="o/r")


# Every other step or script that asks waits for a person, and says nothing on its job. For the first two see ADR-0061,
# point 8. The third is started by a person, and the last is the launcher that a user of the plugin has.
WAIT = {"workflows/release.yml", "scripts/publish-mcp-registry.sh", "bin/ensure-binary.sh"}


class EveryStepThatAsks(unittest.TestCase):
    """The texts of the workflows, of the actions and of the scripts for the shell, whole: a new command that asks is
    found here before its first silence."""

    COMMANDS = re.compile(
        r"(?<![\w./-])(?:gh (?:api|release|attestation|pr|run|workflow|issue)\b|apt-get(?= )"
        r"""|curl(?= ["'$-])|npm (?:ci|install)\b"""
        r"|rustup (?:component|target|toolchain|update)\b|cargo (?:\+\w+ )?(?:install|fetch)\b|pip install\b"
        r"|docker (?:pull|run|build)\b|mcp-publisher publish\b"
        r"""|git (?:-\S+ (?:'[^']*' |"[^"]*" |[^\s'"]\S* )?)*(?:fetch|clone|push|ls-remote|pull|submodule)\b)"""
    )
    # What the shell takes for one command: a quote is a part of it, whatever it holds.
    ONE = re.compile(r"""(?:'[^']*'|"[^"]*"|[^'"&|;])+""")
    STARTED = re.compile(r'ci_start\.py"? \S+ci_silence\.py|"\$\{(?:asks|ASKS)\[@\]\}"')

    def test_each_is_started_by_the_program_that_judges_it(self):
        found, texts = {}, {}
        for path in [*WORKFLOWS.glob("*.yml"), *ROOT.glob(".github/actions/*/action.yml")]:
            held = yaml.safe_load(path.read_text())
            parts = held["jobs"].values() if "jobs" in held else [held["runs"]]
            text = "\n".join(step.get("run", "") for part in parts for step in part.get("steps", ()))
            texts[path.relative_to(ROOT / ".github").as_posix()] = text
        for path in [path for folder in ("scripts", "scripts/lib", "bin") for path in ROOT.glob(f"{folder}/*.sh")]:
            texts[path.relative_to(ROOT).as_posix()] = path.read_text()
        for name, text in texts.items():
            lines = [line.strip() for line in re.sub(r"\\\n\s*", "", text).splitlines()]
            asking = [line for line in lines if self.COMMANDS.search(line) and not line.startswith(("#", "echo "))]
            commands = [one for line in asking for one in self.ONE.findall(line) if self.COMMANDS.search(one)]
            if asking:
                found[name] = [one for one in commands if not self.STARTED.search(one)]
            if "asks[@]" in text.lower():
                starts = re.findall(r"(?i)^\s*(?:readonly )?asks=\((.*)\)$", text, re.MULTILINE)
                self.assertTrue(starts, name)
                for start in starts:
                    self.assertRegex(start, r"^python3 -I \S+/ci_start\.py\"? \S+/ci_silence\.py\"?(?: gh api)?$", name)
        self.assertEqual({name for name, lines in found.items() if lines}, WAIT)
        # What the search has to reach: a step, an action, a script and a library.
        reached = {"workflows/pipeline.yml", "actions/rattle-leg/action.yml", "scripts/ci_unit.sh"}
        self.assertLessEqual(reached | {"scripts/lib/pinned-fetch.sh"}, set(found))


class TheJobThatTags(Plays):
    """It has the key that writes tags, so it checks out no script. The job before it gives it the program."""

    STEP = "Fetch the tested commit into a bare repository"

    def given(self, name, checkout=ROOT):
        """What the job that admits the commit hands over, from this checkout."""
        output = self.place / "handed"
        output.write_text("another=output\n")
        run = step_of(f"workflows/{name}.yml", "admission", "silence")
        env = {**os.environ, "GITHUB_OUTPUT": str(output)}
        subprocess.run(shell(run), cwd=checkout, env=env, check=True, capture_output=True)
        # To the runner, one more line would be another output, or none at all.
        [_, line] = output.read_text().splitlines()
        self.assertEqual(line[:8], "program=")
        return line[8:]

    def test_it_is_given_the_program_by_value(self):
        for name in PIPELINES:
            jobs = yaml.safe_load((WORKFLOWS / f"{name}.yml").read_text())["jobs"]
            self.assertEqual(jobs["admission"]["outputs"], {"silence": "${{ steps.silence.outputs.program }}"})
            [step] = [step for step in jobs["tag"]["steps"] if step.get("name") == self.STEP]
            self.assertEqual(step["env"]["PROGRAM"], "${{ needs.admission.outputs.silence }}")
            self.assertFalse([step for step in jobs["tag"]["steps"] if "checkout" in step.get("uses", "")])
            value = self.given(name)
            # source: https://github.com/torvalds/linux, include/uapi/linux/binfmts.h, MAX_ARG_STRLEN: 32 pages, the
            # longest variable that a program can be started with
            self.assertLess(len(value), 32 * os.sysconf("SC_PAGE_SIZE"))
            packed = tarfile.open(fileobj=io.BytesIO(base64.b64decode(value, validate=True)))
            files = {one.name: packed.extractfile(one).read() for one in packed}
            self.assertEqual(files, {path: (ROOT / "scripts" / path).read_bytes() for path in PROGRAM})
            # Less than that is not handed over: the job fails, and the tags wait for it.
            for missing in PROGRAM:
                with self.subTest(name, missing=missing), tempfile.TemporaryDirectory() as checkout:
                    shutil.copytree(ROOT / "scripts", Path(checkout, "scripts"), ignore=lambda *_: ["tests", missing])
                    Path(checkout, "scripts", missing).unlink(missing_ok=True)
                    with self.assertRaises(subprocess.CalledProcessError):
                        self.given(name, checkout)

    def test_a_silence_of_the_keys_or_of_the_fetch_is_said(self):
        meta = 'gh api meta --jq .ssh_keys[] | "github.com " + .'
        there = "git -C <place>/temp/release-repo"
        fetch, kind = f"{there} fetch --quiet --depth=1 origin {COMMIT}", f"{there} cat-file -t {COMMIT}"
        calls = [
            ASK + meta,
            "git init --quiet --bare <place>/temp/release-repo",
            f"{there} remote add origin git@github.com:o/r.git",
            ASK + fetch,
            kind,
        ]
        does = {meta: "echo github.com ssh-ed25519 AAAA", kind: "echo commit"}
        for name in PIPELINES:
            run = step_of(f"workflows/{name}.yml", "tag", self.STEP)
            env = {"PROGRAM": self.given(name), "TESTED_SHA": COMMIT, "SSH_KEY": "k", "GITHUB_REPOSITORY": "o/r"}
            self.holds(shell(run), calls, does, **env)


class TheTagsOfARelease(Plays):
    """The two steps of that job as one attempt, with the real git, and a server that ssh would reach."""

    TAGS = ("engine-v1.2.3", "v1.2.3")
    KEY = "<place>/temp/release-key"
    SSH = f"ssh -i {KEY}/id -o IdentitiesOnly=yes -o UserKnownHostsFile={KEY}/known_hosts -o StrictHostKeyChecking=yes"
    FETCH, LIST, PUSH, LIST_AGAIN = range(1, 5)
    # source: OpenSSH 9.6, sshconnect.c, packet.c and clientloop.c, and what GitHub writes for a key without a right
    SILENCES = (
        "ssh: connect to host github.com port 22: Connection timed out",
        "ssh: connect to host github.com port 22: Network is unreachable",
        "Connection closed by 140.82.121.4 port 22",
        "client_loop: send disconnect: Broken pipe",
    )
    REFUSALS = (
        "git@github.com: Permission denied (publickey).",
        "No ED25519 host key is known for github.com and you have requested strict checking.\n"
        "Host key verification failed.",
        "ERROR: Repository not found.",
    )

    def setUp(self):
        super().setUp()
        self.server = self.place / "server/o/r.git"
        self.git("init", "--quiet", "--bare", str(self.server))
        self.old, self.commit = (self.commit_of(message) for message in ("older", "tested"))
        # A commit of GitHub is on a branch.
        self.git("update-ref", "refs/heads/main", self.commit)
        (self.place / "says").mkdir()
        put_beside(self.place / "given")
        packed = subprocess.run(["tar", "-cz", *PROGRAM], cwd=self.place / "given", capture_output=True, check=True)
        self.program = base64.b64encode(packed.stdout).decode()

    def git(self, *arguments):
        user = ("-c", "user.name=a", "-c", "user.email=a", "-c", "init.defaultBranch=main")
        folder = () if arguments[0] == "init" else ("-C", str(self.server))
        done = subprocess.run(["git", *user, *folder, *arguments], capture_output=True, text=True, check=True)
        return done.stdout.strip()

    def commit_of(self, message):
        empty = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"  # source: git hash-object -t tree /dev/null
        self.git("hash-object", "-w", "-t", "tree", os.devnull)
        return self.git("commit-tree", "-m", message, empty)

    def tags(self):
        """The tags of the server with the commit of each."""
        rows = self.git("for-each-ref", "--format=%(refname:short) %(*objectname)", "refs/tags").splitlines()
        return dict(row.split() for row in rows)

    def answers(self, name, body):
        """What the server does with a push: a hook of git."""
        hook = self.server / "hooks" / name
        hook.write_text(f"#!/bin/sh\n{body}\n")
        hook.chmod(0o755)
        return hook

    def attempt(self, *says, between=":"):
        """The exit code of the job on a new machine, whether it says that nobody answered, how many calls of ssh it
        made, and what it wrote. `says`: a call of ssh by its number, and the text with which it fails."""
        for told in (self.place / "says").iterdir():
            told.unlink()
        for number, text in says:
            (self.place / f"says/{number}").write_text(f"{text}\n")
        fails = f"told={self.place}/says/$(grep -c ^ssh {self.played.log})"
        fails = f'{fails}; [ ! -f "$told" ] || {{ cat "$told" >&2; exit 255; }}; git'
        fetch = f"{self.SSH} -o SendEnv=GIT_PROTOCOL git@github.com git-upload-pack 'o/r.git'"
        push = f"{self.SSH} git@github.com git-receive-pack 'o/r.git'"
        known = {fetch: f"{fails} upload-pack {self.server}", push: f"{fails} receive-pack {self.server}"}
        known['gh api meta --jq .ssh_keys[] | "github.com " + .'] = "echo github.com ssh-ed25519 AAAA"
        # A step has the variables that the one before it wrote, and starts in the folder that it names.
        between = f'export "$(< "$GITHUB_ENV")"; cd "$RUNNER_TEMP/release-repo"; {between}'
        steps = [step_of("workflows/pipeline.yml", "tag", name) for name in (TheJobThatTags.STEP, "publish")]
        first, second = (f'{" ".join(shell("")[:-1])} "${name}"' for name in ("FIRST", "SECOND"))
        env = {"FIRST": steps[0], "SECOND": steps[1]}
        env |= {"PROGRAM": self.program, "TESTED_SHA": self.commit, "RELEASE_TAGS": json.dumps(self.TAGS)}
        env |= {"SSH_KEY": "k", "GITHUB_REPOSITORY": "o/r", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
        code, said, calls, why = self.played.run(shell(f"{first}; {between}; {second}"), known, **env)
        return code, said, len([call for call in calls if call.startswith("ssh ")]), why

    def summary(self):
        return (self.played.temp / "STEP_SUMMARY").read_text().splitlines()

    def published(self):
        self.assertEqual(self.tags(), dict.fromkeys(self.TAGS, self.commit))

    def test_the_two_steps_are_the_same_in_the_two_workflows(self):
        jobs = [yaml.safe_load((WORKFLOWS / f"{name}.yml").read_text())["jobs"]["tag"] for name in PIPELINES]
        self.assertEqual(jobs[0]["steps"], jobs[1]["steps"])
        [step] = [step for step in jobs[0]["steps"] if step.get("id") == "publish"]
        self.assertEqual(step["working-directory"], "${{ runner.temp }}/release-repo")

    def test_a_second_attempt_finds_what_the_first_one_did(self):
        code, said, asked, why = self.attempt()
        self.assertEqual((code, said, asked), (0, False, self.PUSH), why)
        self.assertEqual(self.summary(), [f"Published {tag} at {self.commit}" for tag in self.TAGS])
        self.published()
        before = self.git("for-each-ref")
        code, said, asked, why = self.attempt()
        self.assertEqual((code, said, asked), (0, False, self.LIST), why)
        self.assertEqual(self.summary(), [f"Existing {tag}: target preserved" for tag in self.TAGS])
        self.assertEqual(self.git("for-each-ref"), before)

    def test_a_tag_of_another_commit(self):
        """A version that did not change has the tag of an older commit, and keeps it."""
        self.git("tag", "-a", "-m", "older", self.TAGS[0], self.old)
        elsewhere = f"git fetch --quiet {self.server} {self.old}; git tag {self.TAGS[1]} {self.old}"
        # One of this machine that no server has says that what is to be tagged is not known. Nothing is pushed.
        code, said, asked, why = self.attempt(between=elsewhere)
        self.assertEqual((code, said, asked), (1, False, self.LIST), why)
        self.assertIn(f"Local unpublished tag points elsewhere: {self.TAGS[1]}", why)
        self.assertEqual(self.attempt()[:2], (0, False))
        self.assertEqual(self.tags(), {self.TAGS[0]: self.old, self.TAGS[1]: self.commit})

    def test_each_question_that_got_no_answer_is_asked_by_the_next_attempt(self):
        for number in (self.FETCH, self.LIST, self.PUSH):
            for text in self.SILENCES:
                with self.subTest(number, says=text):
                    code, said, asked, why = self.attempt((number, text))
                    after = self.LIST_AGAIN if number == self.PUSH else number
                    self.assertEqual((code != 0, said, asked, self.tags()), (True, True, after, {}), why)
                    self.assertIn(text, why)
            for text in self.REFUSALS:
                with self.subTest(number, says=text):
                    code, said, _, why = self.attempt((number, text))
                    self.assertEqual((code != 0, said, self.tags()), (True, False, {}), why)
                    self.assertIn(text, why)
        self.assertEqual(self.attempt()[0], 0)
        self.published()

    def test_a_push_that_the_server_received_and_did_not_record(self):
        # source: descope/pulumi-descope#311 and coc-plugin/coc-vscode-loader#319, and the rules of a repository:
        # https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets
        for text, silent in (
            ("Internal Server Error", True),
            ("fatal error in commit_refs", True),
            ("error: GH013: Repository rule violations found for refs/tags/v1.2.3.", False),
        ):
            with self.subTest(text):
                hook = self.answers("pre-receive", f"echo '{text}' >&2; exit 1")
                code, said, asked, why = self.attempt()
                self.assertEqual((code, said, asked, self.tags()), (1, silent, self.LIST_AGAIN, {}), why)
                self.assertIn(f"remote: {text}", why)
                hook.unlink()
        self.assertEqual(self.attempt()[0], 0)
        self.published()

    def test_a_push_that_was_recorded_and_whose_answer_was_lost(self):
        """The server ends once the tags are there, and before it says so."""
        hook = self.answers("reference-transaction", '[ "$1" != committed ] || kill -9 "$PPID"')
        code, said, asked, why = self.attempt((self.LIST_AGAIN, self.SILENCES[0]))
        self.assertEqual((code, said, asked), (1, True, self.LIST_AGAIN), why)
        self.published()
        hook.unlink()
        self.assertEqual(self.attempt()[:3], (0, False, self.LIST))
        # The same attempt sees them when the server answers it again.
        self.git("tag", "--delete", *self.TAGS)
        self.answers("reference-transaction", '[ "$1" != committed ] || kill -9 "$PPID"')
        code, said, asked, why = self.attempt()
        self.assertEqual((code, said, asked), (0, False, self.LIST_AGAIN), why)
        self.published()


if __name__ == "__main__":
    unittest.main()

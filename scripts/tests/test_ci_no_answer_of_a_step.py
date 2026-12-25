"""A step that asks a service with a command of its own: what it writes on its job when nobody answered, and when it was
refused (scripts/ci_silence.py, ADR-0061 point 8).

Each step and each script is played as a workflow starts it, with stand-ins that refuse a call that they do not know.
Each of its calls fails once. A command that only asks says the word for a silence and nothing for a refusal. One that
builds or judges says nothing, whatever it writes. The next attempt does all of it again. The job that pushes the tags
is played in test_ci_release_tags.py, and the steps of a release in test_verify_staged_release.py.
"""

import hashlib
import json
from pathlib import Path
import re
import shlex
import sys
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(Path(__file__).resolve().parent)]
import check_index_cost  # noqa: E402
from shell_read import marks_of  # noqa: E402
from silence_played import ASK, BASH, COMMIT, PIPELINES, SAID, Plays, failing, shell, step_of  # noqa: E402
from test_ci_stages import ASKS, E2E, FETCH, LOOK  # noqa: E402
from test_marketplace_pins_workflow import GATE  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
APT = f"{ASK}sudo sh -c apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config"
FROM_MAIN = (
    "-c credential.helper= -c credential.helper=!gh auth git-credential -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60"
    " fetch --quiet --no-tags --unshallow origin refs/heads/main"
)


def curled(*arguments, out, url):
    return f"{ASK}curl {' '.join(arguments)} --output {out} {url}"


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

    def test_what_pip_says_in_its_log_alone(self):
        """Beside the command it says of an index that does not answer that no version matches, as of one that has
        none."""
        [asked] = [call for call in E2E if " pip " in call]
        shown, _, logged = SAID["pip"][0].partition("\n")
        pip = "python3 -m pip install --disable-pip-version-check --log <place>/pip.log PyYAML==6.0.3"
        for log, silent in ((logged, True), ("Found link https://pypi.org/a", False)):
            does = f"printf '%s\\n' {shlex.quote(log)} > {self.place}/pip.log; {failing(shown)}"
            known = {"mktemp ": f"echo {self.place}/pip.log", pip: does}
            start = shlex.join([*shlex.split(ASKS), "sh", "-c", asked.partition(" sh -c ")[2]])
            code, said, calls, why = self.played.run(shell(start), known)
            self.assertEqual((code, said, calls), (1, silent, [*known]), why)
            self.assertIn(shown, why)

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
        """A checkout of one commit alone asks for them. The jobs of the CI have the whole history, and ask nobody."""
        run = "source scripts/lib/pinned-corpora.sh && pinned_corpora"
        self.holds(shell(run), [LOOK, FETCH.replace(f"{ASKS} ", ASK)], {LOOK: "exit 1"})
        self.assertEqual(self.played.run(shell(run), {LOOK: ""})[:3], (0, False, [LOOK]))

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

    def test_the_compiler_of_a_job_that_has_no_stage(self):
        """The version is the one of rust-toolchain.toml, but for the search of the fuzzer."""
        version = re.search(r'^channel = "(.+)"$', (ROOT / "rust-toolchain.toml").read_text(), re.MULTILINE)[1]
        install, last = f"{ASK}rustup toolchain install", "--no-self-update"
        windows = f"{version} --profile minimal --target x86_64-pc-windows-msvc"
        for file, job, name, given in (
            ("fuzz", "fuzz", "Install nightly toolchain", "nightly --profile minimal"),
            ("supply-chain-audit", "audit", "Install pinned Rust toolchain", f"{version} --profile minimal"),
            ("windows-build", "windows-build", "Install Rust toolchain (pinned)", windows),
        ):
            with self.subTest(file):
                self.holds(shell(step_of(f"workflows/{file}.yml", job, name)), [f"{install} {given} {last}"])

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
        files = re.search(r"\bfor f in (.+?); do", run, re.DOTALL)[1].replace("\\\n", " ").split()
        # The whole gate: a file of it that nobody compares could say something else in the other repository.
        self.assertCountEqual(files, GATE)
        raw = "https://raw.githubusercontent.com/cdeust/Cortex/main/scripts"
        held = {name: f"canonical-{name.rpartition('/')[2]}" for name in files}
        calls = [f"{ASK}curl -fsSL {raw}/{name} -o <place>/{there}" for name, there in held.items()]
        gives = "cp {0}/scripts/{1} {0}/{2}"
        does = {call.removeprefix(ASK): gives.format(self.place, *pair) for call, pair in zip(calls, held.items())}
        self.holds(shell(run), calls, does)
        # One that differs is for a person to look at, and so is each after it.
        does[calls[0].removeprefix(ASK)] = f"echo another > {self.place}/{held[files[0]]}"
        code, said, made, _ = self.played.run(shell(run), does)
        self.assertEqual((code, said, len(made)), (1, False, len(files)))

    def test_the_pictures_that_other_repositories_share(self):
        (self.place / "docs").symlink_to(ROOT / "docs")
        name = "Compare the shared files with those of the other repositories"
        run = shell(step_of("workflows/marketplace-pins.yml", "shared-pictures", name))
        raw, there = "https://raw.githubusercontent.com/cdeust", f"{self.place}/temp/there"
        held = {"architect-os": "three-repositories.svg", "ai-architect-mcp-spec": "paper-look.json"}
        path = "main/docs/diagrams"
        calls = [f"{ASK}curl -fsSL {raw}/{of}/{path}/{file} -o <place>/temp/there" for of, file in held.items()]
        does = {call.removeprefix(ASK): f"cp docs/diagrams/{file} {there}" for call, file in zip(calls, held.values())}
        self.holds(run, calls, does)
        # One that differs is for a person to look at, and so is the one after it.
        does[calls[0].removeprefix(ASK)] = f"echo another > {there}"
        code, said, made, _ = self.played.run(run, does)
        self.assertEqual((code, said, len(made)), (1, False, len(held)))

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
        self.holds(shell(step_of(leg, None, "build")), calls, RESUME="false")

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

    # What stands between a tool and its first word: its options, each with its value.
    OPTIONS = r"""(?:[-+]\S+ (?:'[^']*' |"[^"]*" |[^\s'"-]\S* )?)*"""
    # A tool that asks whatever it is told, but for what it says of itself, then the words that make the others ask.
    # `gh attestation verify` judges what came, and its failure is never called a silence.
    COMMANDS = re.compile(
        r"(?<![\w./-])(?:(?:curl|wget|npx|pipx|uvx|mcp-publisher) (?!--?(?:help|version)\b)"
        r"|gh (?!auth\b|attestation verify\b|help\b|-)|(?:"
        r"apt(?:-get)? %(update|install|(?:dist-|full-)?upgrade|download|source|build-dep)"
        r"|npm %(ci|clean-install|i|install|add|update|exec|audit|publish|view|search)"
        r"|(?:pnpm|yarn) %(i|install|add|update|up|dlx|audit|publish)"
        r"|pip3? %(install|download|wheel|index)|uv %(sync|lock|add|run|build|publish|pip|tool|python)"
        r"|rustup %(component|default|install|self|target|toolchain|update)"
        r"|cargo %(add|audit|binstall|fetch|generate-lockfile|info|install|publish|search|update|vendor|yank)"
        r"|go %(get|install)|(?:brew|choco|winget) %(install|update|upgrade)|cosign %(sign|verify)\S*"
        r"|docker %(build|buildx|login|pull|push|run)"
        r"|git %(clone|fetch|ls-remote|pull|push|submodule|remote update)"
        r")(?![\w-]))".replace("%(", f"{OPTIONS}(?:")
    )
    # What the shell takes for one command: a quote is a part of it, whatever it holds.
    ONE = re.compile(r"""(?:'[^']*'|"[^"]*"|[^'"&|;])+""")
    STARTED = re.compile(r'ci_start\.py"? \S+ci_silence\.py|"\$\{(?:asks|ASKS)\[@\]\}"')

    # What starts the program: its files, a function of scripts/lib that does, or an array that holds one of these.
    FILES = re.compile(r"ci_start\.py[^\n]*?ci_silence\.py|\bpinned_(?:fetch|corpora)\b(?!\()")
    HOLDS = re.compile(r"^\s*(?:readonly |local )*(\w+)=\(")
    # Where the shell goes on whatever became of the command: before `||` or `&`, before `&&` unless the list is alone
    # in a shell of its own, as a condition, and as a value that is declared in the same command.
    # source: https://pubs.opengroup.org/onlinepubs/9799919799/utilities/V3_chap02.html, `set -e`
    GOES_ON = re.compile(r"\|\||(?<![&>])&(?![&>\d])")
    ASKED_FOR_ITS_CODE = re.compile(r"(?:^|[;(&|]|\b(?:then|do|else)\b)\s*(?:if|elif|while|until|!)\s[^;]*$")
    DECLARED = re.compile(r"\b(?:local|export|readonly|declare)\s[^;]*\$\([^)]*$")

    @staticmethod
    def texts():
        """What each workflow, action and script for the shell runs, by its file."""
        texts = {}
        for path in [*WORKFLOWS.glob("*.yml"), *ROOT.glob(".github/actions/*/action.yml")]:
            held = yaml.safe_load(path.read_text())
            parts = held["jobs"].values() if "jobs" in held else [held["runs"]]
            text = "\n".join(step.get("run", "") for part in parts for step in part.get("steps", ()))
            texts[path.relative_to(ROOT / ".github").as_posix()] = text
        for path in [path for folder in ("scripts", "scripts/lib", "bin") for path in ROOT.glob(f"{folder}/*.sh")]:
            texts[path.relative_to(ROOT).as_posix()] = path.read_text()
        return texts

    def unheeded(self, text):
        """The commands that start the program and whose failure is not that of the script."""
        starts, found = [self.FILES.pattern], []
        for line in marks_of(text).splitlines():
            start = re.search("|".join(starts), line)
            if start is None:
                continue
            if array := self.HOLDS.match(line):
                starts.append(rf'"\$\{{{array[1]}\[@\]\}}"')
                continue
            before, after = line[: start.start()], line[start.end() :]
            alone = re.fullmatch(r"\s*\(.*\)", line)
            if (
                self.GOES_ON.search(after)
                or ("&&" in after and not alone)
                or self.ASKED_FOR_ITS_CODE.search(before)
                or self.DECLARED.search(before)
            ):
                found.append(line.strip())
        return found

    def test_the_step_fails_when_nobody_answered(self):
        """job-retry.yml counts the word whichever step of a job that failed wrote it. From one that went on, it would
        start the job again for what another step judged."""
        reached = set()
        for name, text in self.texts().items():
            with self.subTest(name):
                self.assertEqual(self.unheeded(text), [])
                if self.FILES.search(marks_of(text)):
                    reached.add(name)
                    if name.startswith("scripts/") and not name.startswith("scripts/lib/"):
                        self.assertRegex(text, r"(?m)^set -euo pipefail$")
                    self.assertNotRegex(text, r"set \+\w*e")
        self.assertGreater(len(reached), 20)
        for path in [*WORKFLOWS.glob("*.yml"), *ROOT.glob(".github/actions/*/action.yml")]:
            held = yaml.safe_load(path.read_text())
            for part in held["jobs"].values() if "jobs" in held else [held["runs"]]:
                for one in (part, *part.get("steps", ())):
                    self.assertNotIn("continue-on-error", one, path.name)

    def test_a_step_that_goes_on_is_known_however_it_is_written(self):
        asks = "python3 -I scripts/ci_start.py scripts/ci_silence.py"
        held = 'asks=(python3 "$h/ci_start.py" "$h/ci_silence.py")\n'
        for text in (
            f"{asks} curl a || true",
            f"# It's one.\n{asks} curl a || true",
            f"{asks} \\\n  curl a \\\n  || echo none",
            f"{asks} curl a && {asks} curl b",
            f"{asks} curl a &",
            f"if {asks} curl a; then echo b; fi",
            f"until {asks} curl a; do sleep 1; done",
            f"true; ! {asks} curl a",
            'pinned_fetch "$url" "$sha" file || exit 0',
            f'local a="$({asks} curl a)"',
            f'{held}"${{asks[@]}}" curl a || true',
            f'{held}apt=("${{asks[@]}}" sudo apt-get)\n"${{apt[@]}}" update || true',
            f'{held}export A="$("${{asks[@]}}" gh api a)"',
        ):
            with self.subTest(text):
                self.assertEqual(len(self.unheeded(text)), 1)
        for text in (
            f"{asks} curl a",
            f"{asks} curl a > file 2>&1",
            f"[ -e a ] || {asks} curl a",
            f"({asks} curl a && {asks} curl b)",
            f"{asks} sh -c 'a || b && c &'",
            f'{asks} gh api "a || b"',
            f"# It's one.\n{asks} curl a # || it's none",
            f'a="$({asks} gh api a | sort)"',
            f"if [ -e a ]; then {asks} curl a; fi",
            f"# {asks} curl a || true",
        ):
            with self.subTest(text):
                self.assertEqual(self.unheeded(text), [])

    def test_each_is_started_by_the_program_that_judges_it(self):
        found, texts = {}, self.texts()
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
        # What the texts have to hold: a step, an action, a script and a library that ask.
        reached = {"workflows/pipeline.yml", "actions/rattle-leg/action.yml", "scripts/ci_unit.sh"}
        self.assertLessEqual(reached | {"scripts/lib/pinned-fetch.sh"}, set(found))

    def test_an_action_of_somebody_else_is_one_that_the_decision_names(self):
        """Nothing here reads what it writes. A session of Claude has its program (scripts/ci_session_failure.py)."""
        found = set()
        for path in [*WORKFLOWS.glob("*.yml"), *ROOT.glob(".github/actions/*/action.yml")]:
            if path.relative_to(ROOT / ".github").as_posix() not in WAIT:
                found |= set(re.findall(r"^[ -]*uses: ([\w-]+/[\w-]+)", path.read_text(), re.MULTILINE))
        named = {"github/codeql-action", "ossf/scorecard-action"}
        others = {name for name in found if not name.startswith("actions/")}
        self.assertEqual(others - named, {"anthropics/claude-code-action"})
        decision = (ROOT / "docs/adr/ADR-0061-size-decides-the-work.md").read_text()
        self.assertEqual([name for name in named if f"`{name}`" not in decision or name not in others], [])

    def test_a_command_that_asks_is_known_however_it_is_written(self):
        for command in """curl https://x.example
curl -fsSL "$url" -o file
STATUS="$(curl --silent https://x.example)"
wget -q https://x.example
pip install a
pip3 install a
python3 -m pip install --quiet a
python3 -m pip --disable-pip-version-check download a
pipx install a
uvx a
uv tool install a
sudo apt install -y a
sudo apt-get -qq update
sudo apt-get -o Dir::Etc::sourceparts=/dev/null install a
npx --yes a
npm --prefix folder ci
npm i a
pnpm --dir folder add a
pnpm dlx a
cargo +nightly install a
cargo --locked fetch
cargo update -p a
cargo publish --dry-run
rustup default stable
rustup --quiet toolchain install stable
gh repo clone o/r
gh api meta
gh "${words[@]}"
docker run --rm image
brew install a
git clone https://x.example/r
git -C folder -c credential.helper= -c 'credential.helper=!gh auth git-credential' fetch origin
git -C "$folder" push origin main
git remote update
mcp-publisher login github-oidc""".splitlines():
            with self.subTest(command):
                self.assertRegex(command, self.COMMANDS)

    def test_a_command_that_asks_nobody_is_not_taken_for_one(self):
        for command in """curl --version
gh --version
gh attestation verify file --repo o/r
git -c 'credential.helper=!gh auth git-credential' checkout main
git remote get-url origin
npm run install-hooks
npm test
cargo build --locked
cargo +nightly test
cargo metadata --offline
rustup show
apt-cache policy a
apt=("${asks[@]}" sudo)
docker inspect image
bash scripts/curl-like.sh
./bin/npx a
sha256sum curl.tar.gz""".splitlines():
            with self.subTest(command):
                self.assertNotRegex(command, self.COMMANDS)


if __name__ == "__main__":
    unittest.main()

"""Execute bootstrap shell branches with disposable archives, no network or Rust.

OS detection and provenance CLI responses are fixtures; this is not native Windows
execution. The installed release is exercised separately by the CI smoke (the
pipeline's `install` job, on macOS, Linux and Windows runners).
"""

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

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from ci_pipeline_run import RUNNERS  # noqa: E402


def require(condition, message):
    """An `assert` that `python -O` does not strip."""
    if not condition:
        raise AssertionError(message)


def make_archive(base, name, target, checksum_ok):
    assets = base / "assets"
    assets.mkdir()
    payload = b'#!/usr/bin/env bash\nprintf "fixture-binary:%s\\n" "$*"\n'
    asset = assets / f"ai-architect-mcp-codebase-{target}.tar.gz"
    with tarfile.open(asset, "w:gz") as archive:
        entry = tarfile.TarInfo(name)
        entry.size = len(payload)
        archive.addfile(entry, io.BytesIO(payload))
    digest = hashlib.sha256(asset.read_bytes()).hexdigest() if checksum_ok else "0" * 64
    Path(str(asset) + ".sha256").write_text(f"{digest}  {asset.name}\n")
    Path(str(asset) + ".sigstore.json").write_text("{}")
    return assets, asset, payload


def make_tools(base, system, machine):
    tools = base / "tools"
    tools.mkdir()
    (tools / "uname").write_text(
        f'#!/bin/sh\ncase "$1" in -s) echo "{system}";; -m) echo "{machine}";; esac\n'
    )
    (tools / "curl").write_text(f"""#!{sys.executable}
import os, pathlib, shutil, sys
args = sys.argv[1:]
i = args.index('-o')
url = args[i-1]
with open(os.environ['DOWNLOAD_LOG'], 'a') as out: out.write(url + '\\n')
shutil.copyfile(pathlib.Path(os.environ['FIXTURE_ASSETS']) / url.rsplit('/',1)[1], args[i+1])
""")
    (tools / "gh").write_text("""#!/bin/sh
case "$*" in *--help*) echo --source-ref; exit 0;; esac
printf '%s\n' "$*" >> "$PROVENANCE_LOG"
exit "$PROVENANCE_STATUS"
""")
    for tool in tools.iterdir():
        tool.chmod(0o755)
    return tools


class BootstrapHarness(unittest.TestCase):
    """The bootstrap exercise, shared by the test classes; it holds no tests."""

    def exercise(
        self,
        system,
        machine,
        target,
        *,
        checksum_ok=True,
        provenance_ok=True,
        windows_checkout=False,
        manifest_edit=None,
    ):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            plugin = base / "plugin"
            (plugin / "bin").mkdir(parents=True)
            (plugin / ".claude-plugin").mkdir()
            for name in (
                "Cargo.toml",
                "bin/ensure-binary.sh",
                "bin/launch-plugin.sh",
                ".claude-plugin/plugin.json",
            ):
                shutil.copy2(ROOT / name, plugin / name)
            if windows_checkout:
                subprocess.run(
                    [
                        "git",
                        "-C",
                        str(ROOT),
                        "-c",
                        "core.autocrlf=true",
                        "checkout-index",
                        "--force",
                        f"--prefix={plugin.as_posix()}/",
                        "--",
                        "Cargo.toml",
                        ".claude-plugin/plugin.json",
                        "bin/ensure-binary.sh",
                        "bin/launch-plugin.sh",
                    ],
                    check=True,
                    capture_output=True,
                )
            if manifest_edit:
                manifest = plugin / manifest_edit
                manifest.write_bytes(
                    manifest.read_bytes().replace(b"0.17.0", b"0.17.1")
                )
            windows = system.startswith(("MINGW", "MSYS", "CYGWIN"))
            name = "ai-architect-mcp-codebase" + (".exe" if windows else "")
            assets, asset, payload = make_archive(base, name, target, checksum_ok)
            tools = make_tools(base, system, machine)
            environment = {
                **os.environ,
                "CLAUDE_PLUGIN_ROOT": str(plugin),
                "AI_ARCHITECT_SOURCE_CHECKOUT": "0",
                "PATH": f"{tools}{os.pathsep}{os.environ['PATH']}",
                "FIXTURE_ASSETS": str(assets),
                "DOWNLOAD_LOG": str(base / "downloads"),
                "PROVENANCE_LOG": str(base / "provenance"),
                "PROVENANCE_STATUS": "0" if provenance_ok else "1",
            }
            command = [
                "bash",
                str(plugin / "bin/launch-plugin.sh"),
                "argument with spaces",
            ]
            result = subprocess.run(
                command, env=environment, capture_output=True, text=True
            )
            if (
                target == "unsupported"
                or not checksum_ok
                or not provenance_ok
                or manifest_edit
            ):
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse((plugin / "target/release" / name).exists())
                return result.stderr
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "fixture-binary:argument with spaces\n")
            self.assertEqual((plugin / "target/release" / name).read_bytes(), payload)
            self.check_verified_cache(base, asset, command, environment)
            return result.stderr

    def check_verified_cache(self, base, asset, command, environment):
        log = (base / "downloads").read_text()
        self.assertIn(f"v0.17.0/{asset.name}", log)
        proof = (base / "provenance").read_text()
        self.assertIn("--source-ref refs/tags/v0.17.0", proof)
        self.assertIn(
            "--signer-workflow cdeust/ai-architect-mcp-codebase/.github/workflows/release.yml",
            proof,
        )
        self.assertIn("--repo cdeust/ai-architect-mcp-codebase", proof)
        cached = subprocess.run(
            command, env=environment, capture_output=True, text=True
        )
        self.assertEqual(cached.returncode, 0, cached.stderr)
        self.assertEqual(
            (base / "downloads").read_text(),
            log,
            "verified cache unexpectedly redownloaded",
        )


class BootstrapPlatforms(BootstrapHarness):
    def test_existing_macos_and_linux_and_windows_shell_mappings(self):
        cases = [
            ("Darwin", "arm64", "macos-aarch64"),
            ("Linux", "x86_64", "linux-x86_64"),
            ("Linux", "aarch64", "linux-aarch64"),
            ("MINGW64_NT-10.0", "x86_64", "windows-x86_64"),
            ("MSYS_NT-10.0", "x86_64", "windows-x86_64"),
            ("CYGWIN_NT-10.0", "x86_64", "windows-x86_64"),
        ]
        for system, machine, target in cases:
            with self.subTest(system=system, machine=machine):
                self.exercise(system, machine, target)

    def test_windows_checkout_preserves_reviewed_release_identity(self):
        # PR461: checkout with CRLF defaults changed pinned manifest bytes.
        self.exercise(
            "MINGW64_NT-10.0", "x86_64", "windows-x86_64", windows_checkout=True
        )

    def test_windows_checkout_still_rejects_modified_release_identity(self):
        for manifest, message in (
            (".claude-plugin/plugin.json", "plugin manifest does not match"),
            ("Cargo.toml", "Cargo package table does not match"),
        ):
            with self.subTest(manifest=manifest):
                self.assertIn(
                    message,
                    self.exercise(
                        "MINGW64_NT-10.0",
                        "x86_64",
                        "windows-x86_64",
                        windows_checkout=True,
                        manifest_edit=manifest,
                    ),
                )

    def test_windows_checksum_and_provenance_remain_required(self):
        self.assertIn(
            "checksum verification failed",
            self.exercise(
                "MINGW64_NT-10.0", "x86_64", "windows-x86_64", checksum_ok=False
            ),
        )
        self.assertIn(
            "provenance verification failed",
            self.exercise(
                "MINGW64_NT-10.0", "x86_64", "windows-x86_64", provenance_ok=False
            ),
        )

    def test_unsupported_windows_architecture_does_not_install(self):
        self.assertIn(
            "unsupported plugin platform",
            self.exercise("MINGW64_NT-10.0", "aarch64", "unsupported"),
        )


# Issue #449: what each platform the table of docs/install.md installs means to `uname`.
INSTALLED_UNAME = {
    "macOS arm64": ("Darwin", "arm64"),
    "Linux x86_64": ("Linux", "x86_64"),
    "Linux aarch64": ("Linux", "aarch64"),
    "Windows x86_64": ("MINGW64_NT-10.0", "x86_64"),
}

# Issue #449: the `uname` pair the launcher matches on each runner label of
# the `install` job. Inferred, not measured: `install` passed in run
# 42697366993 on images macos-26-arm64, ubuntu-26.04 and windows-2025-vs2026,
# and the launcher installs on these four platforms only. Git Bash reports
# `MINGW64_NT-10.0-<build>`; the launcher matches its `MINGW*` prefix.
RUNNER_UNAME = {
    "macos-latest": ("Darwin", "arm64"),
    "ubuntu-latest": ("Linux", "x86_64"),
    "windows-latest": ("MINGW64_NT-10.0", "x86_64"),
}

# Issue #449: what each name in the "refuses" row of that table means to `uname`.
REFUSED_UNAME = {
    "macOS x86_64 (Intel)": [("Darwin", "x86_64")],
    "Windows arm64": [
        ("MINGW64_NT-10.0", "aarch64"),
        ("MSYS_NT-10.0", "aarch64"),
        ("CYGWIN_NT-10.0", "aarch64"),
    ],
    # Samples, each one architecture away from an installed row: a catch-all
    # such as `Linux-*)` in the launcher fails here.
    "any other": [
        ("FreeBSD", "amd64"),
        ("Linux", "riscv64"),
        ("Linux", "armv7l"),
        ("Darwin", "i386"),
    ],
}


def platform_rows():
    page = (ROOT / "docs/install.md").read_text()
    start = page.index("<!-- platforms:begin -->")
    end = page.index("<!-- platforms:end -->")
    lines = [line for line in page[start:end].splitlines() if line.startswith("|")]
    return [[cell.strip() for cell in line.strip("|").split("|")] for line in lines[2:]]


def release_runners():
    """`{target_tag: runner}` of the `build:` job's matrix in `release.yml`."""
    release = (ROOT / ".github/workflows/release.yml").read_text()
    job = re.search(r"^  build:\n(.*?)(?=^  [^\s#]|\Z)", release, re.M | re.S)
    require(job, "release.yml has no top-level `build:` job")
    tags = re.findall(r"^\s*-\s*target_tag:\s*([a-z0-9_-]+)", job.group(1), re.M)
    pairs = re.findall(
        r"^\s*-\s*target_tag:\s*([a-z0-9_-]+)\n"
        r"(?:\s+[a-z_]+:.*\n)*?"
        r"\s+runner:\s*([a-z0-9.-]+)",
        job.group(1),
        re.M,
    )
    require(
        len(pairs) == len(tags), "a `target_tag:` entry has no readable `runner:`"
    )
    require(len(set(tags)) == len(tags), "a `target_tag:` is listed twice")
    require(
        re.search(r"^    runs-on: \$\{\{ matrix\.runner \}\}$", job.group(1), re.M),
        "the `build` job does not run on `matrix.runner`",
    )
    # source: release.yml's own comment on #176 — with `continue-on-error`,
    # v0.8.3 shipped green with its windows asset missing.
    require(
        not re.search(r"^\s+continue-on-error:", job.group(1), re.M),
        "a `build` leg may fail without failing the release",
    )
    return dict(pairs)


def install_job_runners():
    """The systems the pipeline's `install` job runs on, in matrix order, for a
    change that is not documentation only. The job takes its `os` matrix from the
    `contract` job, where scripts/ci_platforms.py selects it from `RUNNERS`."""
    pipeline = (ROOT / ".github/workflows/pipeline.yml").read_text()
    job = re.search(r"^  install:\n(.*?)(?=^  [^\s#]|\Z)", pipeline, re.M | re.S)
    require(job, "pipeline.yml has no top-level `install:` job")
    body = job.group(1)
    selected = r"^\s+os: \$\{\{ fromJSON\(needs\.contract\.outputs\.platforms\) \}\}$"
    require(
        re.search(selected, body, re.M),
        "the `install` job does not take its `os` matrix from the `contract` job",
    )
    require(
        not re.search(r"^\s+(include|exclude):", body, re.M),
        "`include:`/`exclude:` matrix entries are not read",
    )
    require(
        re.search(r"^    runs-on: \$\{\{ matrix\.os \}\}$", body, re.M),
        "the `install` job does not run on `matrix.os`",
    )
    require("run: python3 -I scripts/ci_start.py scripts/ci_platforms.py " in pipeline, "the `contract` job selects no platforms")
    require(len(set(RUNNERS)) == len(RUNNERS), "an `install` runner is listed twice")
    return RUNNERS


class RegistrationCommands(unittest.TestCase):
    """`claude mcp add` and `gemini mcp add` serve one folder or one project unless they are told `--scope user`."""

    ADDS = re.compile(r"^(?:claude|gemini) mcp add .*$", re.M)

    def test_each_one_that_a_page_gives_serves_every_folder(self):
        pages = [ROOT / "README.md", *sorted((ROOT / "docs").glob("*.md"))]
        found = [line for page in pages for line in self.ADDS.findall(page.read_text(encoding="utf-8"))]
        self.assertEqual({line.split()[0] for line in found}, {"claude", "gemini"})
        self.assertEqual([line for line in found if "--scope user " not in line.split(" -- ")[0]], [])

    @staticmethod
    def from_the_registry(text):
        """Each `cargo install` of this project that asks crates.io for it, whatever its options and their order."""
        commands = re.findall(r"cargo\s+install\b\s*([^\n`\"&|;]*)", text.replace("\\\n", " "))
        return [
            each.strip()
            for each in commands
            if any(word.startswith("ai-architect-mcp") for word in each.split())
            and not re.search(r"(?:^|\s)--(?:path|git)[\s=]", each)
        ]

    def test_an_installation_from_the_registry_is_told_from_one_of_the_sources(self):
        name = "ai-architect-mcp-codebase"
        for options in ("", "--locked ", "--version 0.17.0 --locked ", "--locked \\\n  ", "\n"):
            self.assertEqual(len(self.from_the_registry(f"Run `cargo install {options}{name}`.")), 1, options)
        for tail in (f"{name} --locked", f"{name}@0.17.0"):
            self.assertEqual(len(self.from_the_registry(f"cargo install {tail}\n")), 1, tail)
        sources = ("--path .", f"--path=. {name}", f"--locked --git https://github.com/cdeust/{name} {name}")
        for right in (*sources, f"cargo-fuzz --locked\n{name} install"):
            self.assertEqual(self.from_the_registry(f"cargo install {right}\n"), [], right)

    def test_nothing_sends_a_reader_to_a_package_that_is_not_there(self):
        """crates.io has no package of this name, so `cargo install` of it fails."""
        files = [
            *ROOT.glob("*.md"), *(ROOT / "docs").glob("*.md"), *ROOT.glob("*.json"),
            *ROOT.glob(".claude-plugin/*.json"), *ROOT.glob("plugins/*/.codex-plugin/*.json"),
        ]
        named = [path.name for path in files if self.from_the_registry(path.read_text(encoding="utf-8"))]
        self.assertEqual([name for name in named if name != "CHANGELOG.md"], [])
        extension = json.loads((ROOT / "gemini-extension.json").read_text(encoding="utf-8"))
        link = "https://github.com/cdeust/ai-architect-mcp-codebase/blob/main/docs/install.md#install-the-binary"
        self.assertTrue(extension["description"].endswith(f"first: {link}"), extension["description"])
        self.assertIn("\n## Install the binary\n", (ROOT / "docs/install.md").read_text(encoding="utf-8"))


class PastedChecks(unittest.TestCase):
    """The blocks that check a release by hand, run as the pages have them, with stubs in place of the programs.

    A reader pastes one in an open shell, which goes on after a command that failed and has to stay open.
    """

    TAG = "v98.76.54"
    STUB = """#!/bin/sh
echo "$(pwd)|$(basename "$0") $*" >> "$CALLS"
case "$(basename "$0") $1 $2" in
  "gh release view") step=tag; [ "$FAILS" = tag ] || echo "$TAG";;
  "gh release download") step=download;;
  "gh attestation verify") step=attestation;;
  shasum*|sha256sum*) step=digest;;
  mktemp*) step=folder; [ "$FAILS" = folder ] || { mkdir "$HOME/new"; echo "$HOME/new"; };;
  *) step=unpack;;
esac
[ "$FAILS" != "$step" ]
"""
    # The block that docs/install.md had: each step runs whatever became of the one before it.
    UNCHAINED = """name=ai-architect-mcp-codebase-macos-aarch64.tar.gz
gh release download --repo cdeust/ai-architect-mcp-codebase --pattern "$name*"
shasum -a 256 -c "$name.sha256"
gh attestation verify "$name" --repo cdeust/ai-architect-mcp-codebase --bundle "$name.sigstore.json"
tar -xzf "$name"
"""

    @staticmethod
    def blocks(page):
        text = (ROOT / page).read_text(encoding="utf-8")
        return [each for each in re.findall(r"^```bash\n(.*?)^```$", text, re.M | re.S) if "gh attestation verify" in each]

    def paste(self, block, fails=""):
        """The status of the block, its calls as (folder, command), and what it says, in a shell that then goes on."""
        with tempfile.TemporaryDirectory() as made:
            home = Path(made).resolve()
            (home / "stubs").mkdir()
            for name in ("gh", "shasum", "sha256sum", "tar", "mktemp"):
                (home / "stubs" / name).write_text(self.STUB)
                (home / "stubs" / name).chmod(0o755)
            env = {"PATH": f"{home / 'stubs'}:/usr/bin:/bin", "HOME": str(home), "CALLS": str(home / "calls")}
            script = f'{block}\necho "still open: $?"\n'
            done = subprocess.run(
                ["bash", "--noprofile", "--norc"], input=script, cwd=home, text=True, capture_output=True,
                env={**env, "FAILS": fails, "TAG": self.TAG}, timeout=30,
            )
            *said, last = done.stdout.splitlines()
            self.assertRegex(last, r"^still open: \d+$", done.stderr)
            calls = (home / "calls").read_text().splitlines()
        return int(last.split()[-1]), [tuple(call.replace(str(home), "~").split("|", 1)) for call in calls], said

    def test_a_step_that_fails_stops_the_block_of_the_installation(self):
        archive, bundle = self.blocks("docs/install.md")
        for block in (archive, bundle):
            for step in ("folder", "tag", "download", "digest", "attestation"):
                with self.subTest(step=step, block=block.splitlines()[1]):
                    status, calls, said = self.paste(block, step)
                    self.assertNotEqual(status, 0)
                    self.assertEqual([call for _, call in calls if call.startswith("tar ")], [])
                    self.assertNotIn("Every check succeeded", " ".join(said))
        self.assertNotEqual(self.paste(archive, "unpack")[0], 0)

    def test_every_check_is_of_the_release_that_was_downloaded_in_a_new_folder(self):
        archive, bundle = self.blocks("docs/install.md")
        for block, unpacked in ((archive, 1), (bundle, 0)):
            with self.subTest(block=block.splitlines()[1]):
                name = re.search(r"^name=(\S+)$", block, re.M)[1]
                status, calls, said = self.paste(block)
                self.assertEqual((status, len([each for each in said if "Every check succeeded" in each])), (0, 1))
                self.assertEqual([call for _, call in calls if call.startswith("tar ")], [f"tar -xzf {name}"] * unpacked)
                [(_, got)] = [each for each in calls if each[1].startswith("gh release download ")]
                [(_, proof)] = [each for each in calls if each[1].startswith("gh attestation verify ")]
                self.assertIn(f"gh release download {self.TAG} --repo cdeust/ai-architect-mcp-codebase ", got)
                self.assertIn(f"gh attestation verify {name} --repo cdeust/ai-architect-mcp-codebase ", proof)
                self.assertIn(f"--source-ref refs/tags/{self.TAG} ", f"{proof} ")
                self.assertIn(f"--bundle {name}.sigstore.json ", f"{proof} ")
                self.assertIn(
                    "--signer-workflow cdeust/ai-architect-mcp-codebase/.github/workflows/release.yml ", proof
                )
                # Where the reader stood, an archive of another day can have the same name.
                self.assertEqual({folder for folder, call in calls if not call.startswith("mktemp ")}, {"~/new"})

    def test_a_check_that_fails_gives_the_block_of_the_security_page_its_status(self):
        [block] = self.blocks("SECURITY.md")
        status, calls, _ = self.paste(block)
        self.assertEqual(status, 0)
        self.assertRegex(calls[0][1], r"^gh attestation verify (\S+) .*--bundle \1\.sigstore\.json$")
        for step in ("attestation", "digest"):
            self.assertNotEqual(self.paste(block, step)[0], 0, step)

    def test_no_block_for_powershell_is_chained(self):
        """Windows PowerShell 5.1 has no `&&`. Only the blocks that check a release have it: they are for Git Bash."""
        for page in ("README.md", "docs/install.md"):
            text = (ROOT / page).read_text(encoding="utf-8")
            chained = [each for each in re.findall(r"^```\w*\n(.*?)^```$", text, re.M | re.S) if "&&" in each]
            self.assertEqual(chained, self.blocks(page), page)

    def test_a_sequence_that_is_not_chained_is_seen(self):
        for step in ("download", "digest", "attestation"):
            status, calls, _ = self.paste(self.UNCHAINED, step)
            self.assertEqual((status, calls[-1][1].split()[0]), (0, "tar"), step)


class ReadmeInstallation(unittest.TestCase):
    """What README.md repeats of the installation, for a reader who opens no other page."""

    PAGE = (ROOT / "README.md").read_text(encoding="utf-8")
    # The words of README.md for the platforms of docs/install.md that the launcher installs.
    SAID = {
        "macOS (Apple silicon)": {"macOS arm64"},
        "Linux": {"Linux x86_64", "Linux aarch64"},
        "Windows (x64, with Git Bash)": {"Windows x86_64"},
    }

    def needs(self):
        """The version of GitHub CLI and the platforms that the README asks for."""
        found = re.findall(r"^You need Claude Code and \[GitHub CLI\]\(\S+\) (\S+) or newer, on (.+)\.$", self.PAGE, re.M)
        self.assertEqual(len(found), 1, "README.md says once what an installation needs")
        return found[0]

    def test_the_platforms_are_those_that_the_launcher_installs(self):
        *others, last = self.SAID
        self.assertEqual(self.needs()[1], f"{', '.join(others)} or {last}")
        installed = {row[0].split(" (", 1)[0] for row in platform_rows() if row[2] == "installs"}
        self.assertEqual(set().union(*self.SAID.values()), installed)

    def test_the_version_of_github_cli_is_the_one_that_the_launcher_asks_for(self):
        launcher = (ROOT / "bin/ensure-binary.sh").read_text(encoding="utf-8")
        self.assertEqual(set(re.findall(r"GitHub CLI (\S+)\+ is required", launcher)), {self.needs()[0]})

    def test_the_commands_name_the_marketplace_and_its_plugin(self):
        market = json.loads((ROOT / ".claude-plugin/marketplace.json").read_text(encoding="utf-8"))
        [plugin] = [each["name"] for each in market["plugins"] if each["source"] == "./"]
        [slug] = re.findall(r'^EXPECTED_REPO="(\S+)"$', (ROOT / "bin/ensure-binary.sh").read_text(encoding="utf-8"), re.M)
        commands = f"claude plugin marketplace add {slug}\nclaude plugin install {plugin}@{market['name']}"
        self.assertEqual(re.findall(r"^```bash\n(.*?)\n```$", self.PAGE, re.M | re.S), [commands])


class PlatformTable(BootstrapHarness):
    """Issue #449: the supported-platforms table of docs/install.md states what the
    launcher installs or refuses, what `release.yml` builds, and which runners
    of the pipeline's `install` job start the published asset (`ci.json`)."""

    def test_release_assets_match_the_launcher_and_the_release_matrix(self):
        listed = {
            row[1].strip("`") for row in platform_rows() if row[2] == "installs"
        }
        launcher = (ROOT / "bin/ensure-binary.sh").read_text()
        accepted = set(
            re.findall(r'^[^#\n]*release_target="([a-z0-9_-]+)"', launcher, re.M)
        )
        built = set(release_runners())
        self.assertEqual(listed, accepted)
        self.assertEqual(listed, built)

    def test_every_refused_platform_is_refused_by_the_launcher(self):
        names = [
            name.strip()
            for row in platform_rows()
            if row[2] == "refuses"
            for name in row[0].split(",")
        ]
        self.assertTrue(names, "the table names no refused platform")
        for row in platform_rows():
            self.assertIn(row[2], {"installs", "refuses"}, row)
            if row[2] == "refuses":
                self.assertEqual(row[1], "none", "a refused platform has no asset")
                self.assertEqual(row[3], "no", "a refused platform is not started")
        for name in names:
            with self.subTest(name=name):
                self.assertIn(name, REFUSED_UNAME, "no uname pair for this row")
                for system, machine in REFUSED_UNAME[name]:
                    self.assertIn(
                        "unsupported plugin platform",
                        self.exercise(system, machine, "unsupported"),
                    )

    def test_each_installed_row_is_its_own_asset_and_runner(self):
        """Row by row, not as sets. A row is started by the `install` runner
        whose `uname` picks that row's asset, not by the runner that builds it."""
        built_on = release_runners()
        started_by = {}
        for label in install_job_runners():
            self.assertIn(label, RUNNER_UNAME, f"no uname pair for runner {label}")
            started_by.setdefault(RUNNER_UNAME[label], []).append(label)
        seen_platforms, seen_assets = set(), set()
        for row in platform_rows():
            if row[2] != "installs":
                continue
            # The name before any parenthetical: a wording edit is not a new row.
            platform = row[0].split(" (", 1)[0]
            asset, ci = row[1].strip("`"), row[3]
            with self.subTest(platform=platform):
                self.assertNotIn(platform, seen_platforms, "platform listed twice")
                self.assertNotIn(asset, seen_assets, "asset listed twice")
                seen_platforms.add(platform)
                seen_assets.add(asset)
                self.assertIn(platform, INSTALLED_UNAME, "no uname pair for this row")
                pair = INSTALLED_UNAME[platform]
                # Popped first, so a failure below does not also fail the
                # unmatched-runner check after the loop.
                labels = started_by.pop(pair, [])
                self.exercise(*pair, asset)
                self.assertIn(asset, built_on, "asset not built by release.yml")
                if labels:
                    expected = ", ".join(f"yes, on `{label}`" for label in labels)
                    self.assertEqual(ci, expected)
                else:
                    self.assertEqual(
                        ci,
                        f"**no**: built on `{built_on[asset]}` and started there "
                        "by `release.yml` before it is packaged",
                    )
        self.assertFalse(
            started_by, f"install runners that start no listed platform: {started_by}"
        )

    def test_ci_starts_the_release_binary_it_builds(self):
        """Issue #449: the Pipeline's `e2e` stage starts the binary it has just
        built (ADR-0057; this was the `cargo build --release` job of `ci.yml`)."""
        e2e = (ROOT / "scripts/ci_e2e.sh").read_text()
        build = "cargo build --release --locked --bin ai-architect-mcp-codebase\n"
        self.assertEqual(e2e.count(build), 1)
        self.assertIn("readonly BINARY=target/release/ai-architect-mcp-codebase\n", e2e)
        smokes = e2e.split("smokes() {", 1)[1].split("\n}", 1)[0]
        self.assertIn('python3 scripts/smoke_binary.py "$BINARY"', smokes)
        main = e2e.split("main() {", 1)[1]
        self.assertLess(main.index("build"), main.index("smokes"))

    def test_every_cargo_command_that_resolves_dependencies_is_locked(self):
        """`cargo build`, `cargo test`, `cargo clippy` and the `cargo llvm-cov`
        run that compiles take `--locked` wherever CI runs them: a `Cargo.lock`
        that no longer matches `Cargo.toml` fails the job instead of being
        rewritten on the runner."""
        resolving = re.compile(
            r"\bcargo (build|test|clippy|run|llvm-cov( clean)? --workspace)\b"
            r"|\bcargo llvm-cov --locked"
        )
        sources = {
            "release.yml": ".github/workflows/release.yml",
            "windows-build.yml": ".github/workflows/windows-build.yml",
        }
        # Every stage script ci.json runs, read from ci.json so a new stage
        # script is scanned without editing this list.
        for command in json.loads((ROOT / "ci.json").read_text()).values():
            if isinstance(command, str) and command.startswith("bash scripts/"):
                path = command.split(" ", 2)[1]
                sources[Path(path).name] = path
        self.assertEqual(
            {"ci_unit.sh", "ci_regression.sh", "ci_e2e.sh", "ci_environment.sh"} - set(sources), set()
        )
        found = []
        for name, path in sources.items():
            text = (ROOT / path).read_text()
            for number, line in enumerate(text.splitlines(), 1):
                stripped = line.strip()
                if stripped.startswith(("#", "name:", "- name:")):
                    continue
                for match in resolving.finditer(stripped):
                    found.append(name)
                    rest = stripped[match.start():].split("&&", 1)[0]
                    self.assertIn("--locked", rest, f"{name}:{number}: {rest}")
        # `regression` compiles no crate; every other source does.
        self.assertEqual(sorted(set(found)), sorted(set(sources) - {"ci_regression.sh"}))
        # the two builds, the benchmark, clippy and the doctests in e2e; in unit, the clean of the
        # workspace's instrumented artifacts and the build of the suite.
        self.assertEqual(found.count("ci_e2e.sh"), 5)
        self.assertEqual(found.count("ci_unit.sh"), 2)

    def test_release_and_windows_build_start_what_they_build(self):
        """Issue #449: the row above says `release.yml` starts the binary it
        builds. Every leg of its matrix runs `scripts/smoke_binary.py` on its
        own artifact, after the build and before the packaging, with no
        condition; `windows-build.yml` starts the executable it builds."""
        name = "      - name: Start the built binary (initialize, tools/list, health_check)\n"
        release = (ROOT / ".github/workflows/release.yml").read_text()
        self.assertEqual(release.count(name), 1)
        step = release.split(name, 1)[1].split("      - name:", 1)[0]
        self.assertNotIn("if:", step, "a leg of the matrix would skip the smoke")
        self.assertIn("python3 scripts/smoke_binary.py", step)
        self.assertIn(
            "target/${{ matrix.rust_target }}/release/"
            "ai-architect-mcp-codebase${{ matrix.bin_suffix }}",
            step,
        )
        last_build = release.rindex("run: cargo build --locked --release")
        self.assertLess(last_build, release.index(name))
        self.assertLess(
            release.index(name), release.index("      - name: Package tarball + sha256")
        )
        windows = (ROOT / ".github/workflows/windows-build.yml").read_text()
        self.assertEqual(windows.count(name), 1)
        self.assertIn(
            "python3 scripts/smoke_binary.py "
            "target/x86_64-pc-windows-msvc/release/ai-architect-mcp-codebase.exe",
            windows.split(name, 1)[1],
        )

    def test_started_by_ci_means_the_installed_smoke(self):
        """"Started by CI" is the `install` command running the installed
        copy's smoke with `--installed`, as docs/install.md says."""
        install = json.loads((ROOT / "ci.json").read_text())["install"]
        self.assertIn("claude plugin install", install)
        # The installed copy (`$root`, from `claude plugin list`), last, with
        # nothing that could swallow its failure.
        self.assertTrue(
            install.endswith(
                '&& test -n "$root" '
                '&& python3 "$root/scripts/smoke_claude_plugin.py" --installed'
            ),
            install,
        )
        self.assertNotIn("||", install)


if __name__ == "__main__":
    unittest.main()

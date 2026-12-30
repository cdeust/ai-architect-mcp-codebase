# Installing and registering the server

This page has every host, the supported platforms, the automatic installer,
the Claude Code plugin's release verification, and the developer escape hatch.

An MCP host is the program that runs your assistant and starts the servers that
give it tools: Claude Code, Codex CLI or Cursor, for instance. This server is a
self-contained binary that talks over standard input and output, so any MCP host
can launch it.
The examples use the `core` profile, which registers the eight read-only
code-intelligence tools. See [Tool profiles](tools.md#tool-profiles).

## Contents

- [Supported platforms](#supported-platforms)
- [Install the binary](#install-the-binary)
- [Build from source](#build-from-source)
- [Automatic host configuration](#automatic-host-configuration)
- [Claude Code plugin](#claude-code-plugin)
- [Developer escape hatch: running a local dev build in place of the release](#developer-escape-hatch-running-a-local-dev-build-in-place-of-the-release)
- [Migrating from the Automatised Pipeline plugin](#migrating-from-the-automatised-pipeline-plugin)
- [Configuring a host by hand](#configuring-a-host-by-hand)

## Supported platforms

Installed from the marketplace, the plugin launcher (`bin/ensure-binary.sh`)
installs one release asset per platform below and refuses every other one; in
a source checkout it runs `cargo build` instead, on any platform, when the
binary is missing or older than the sources. The platform is read from
`uname -s` and `uname -m` of the shell, so an x64 Git Bash emulated on Windows
arm64 reports `x86_64` and installs `windows-x86_64`. "Started by CI" means the
pipeline's `install` job installs the published asset on that runner and runs
`initialize`, `tools/list` (the exact tool catalog) and `health_check` against
it (`scripts/smoke_claude_plugin.py
--installed`). On a commit whose version has no published release yet (a
release pull request), there is no asset to start: the job checks instead that
the launcher refuses with its release-asset error and installs nothing, and
says so in its output.

<!-- platforms:begin -->
| Platform | Release asset | Plugin launcher | Started by CI |
|---|---|---|---|
| macOS arm64 | `macos-aarch64` | installs | yes, on `macos-latest` |
| Linux x86_64 | `linux-x86_64` | installs | yes, on `ubuntu-latest` |
| Linux aarch64 | `linux-aarch64` | installs | **no**: built on `ubuntu-24.04-arm` and started there by `release.yml` before it is packaged |
| Windows x86_64 (a shell whose `uname -s` starts with `MINGW`, `MSYS` or `CYGWIN`, as Git Bash does) | `windows-x86_64` | installs | yes, on `windows-latest` |
| macOS x86_64 (Intel), Windows arm64, any other | none | refuses | no |
<!-- platforms:end -->

A source build does not go through the launcher. CI runs
the test suite from source on Linux x86_64 only; the pipeline's `environment`
job also builds from source, runs `install --dry-run` and starts the binary it
built (`scripts/smoke_binary.py`) on `ubuntu-latest`, `macos-latest` and
`windows-latest` (`scripts/ci_environment.sh`). `release.yml` starts every binary it builds, on the runner that built
it, before it is packaged (`scripts/smoke_binary.py`: `initialize`, `tools/list`,
`health_check`). A pull request
whose every changed path is under `docs/` or is `CHANGELOG.md`, with names every
system can hold, runs the `environment` and `install` jobs on `ubuntu-latest`
alone before its merge; the three systems run after it.

## Install the binary

The Claude Code [plugin](#claude-code-plugin) downloads and verifies the binary
by itself. For another host, take the archive of your platform from
[GitHub Releases](https://github.com/cdeust/ai-architect-mcp-codebase/releases),
and check it before you unpack it. You need GitHub CLI 2.68 or newer, signed in
(`gh auth login`). On macOS arm64:

```bash
repo=cdeust/ai-architect-mcp-codebase
name=ai-architect-mcp-codebase-macos-aarch64.tar.gz
folder=$(mktemp -d) && cd "$folder" &&
  tag=$(gh release view --repo "$repo" --json tagName --jq .tagName) &&
  gh release download "$tag" --repo "$repo" --pattern "$name*" &&
  shasum -a 256 -c "$name.sha256" &&
  gh attestation verify "$name" --repo "$repo" \
    --signer-workflow "$repo/.github/workflows/release.yml" \
    --source-ref "refs/tags/$tag" --bundle "$name.sigstore.json" &&
  tar -xzf "$name" && echo "Every check succeeded: $folder"
```

It works in a new, empty folder, so an archive that you downloaded before is
never taken for this one. It takes the latest release, and the attestation has
to be that of its tag. Each step runs only when the one before it succeeded. If
the last line that you see is not "Every check succeeded", something failed and
nothing is to be used: do not put a binary from that folder on your `PATH`.
Either way your shell is now in that folder: `cd -` takes it back.

The archive holds one file, `ai-architect-mcp-codebase`. On Linux, `name` ends
with `linux-x86_64.tar.gz` or `linux-aarch64.tar.gz`; without `shasum`, write
`sha256sum -c` in place of `shasum -a 256 -c`. [SECURITY.md](../SECURITY.md)
says what each check proves.

Once every check succeeded, move the binary from that folder to one of your
`PATH`. GUI hosts (Cursor, Windsurf, VS Code)
may not inherit your shell `PATH`; in their JSON configs, replace
`ai-architect-mcp-codebase` with the output of `which ai-architect-mcp-codebase`
(`Get-Command ai-architect-mcp-codebase` on Windows; use its `Source` property).

The [MCP Registry](https://registry.modelcontextprotocol.io) lists the server as
`io.github.cdeust/ai-architect-mcp-codebase`. It is not on crates.io under this
name: the package `ai-architect-mcp` there is an old version, under the
project's former name.

### The `.mcpb` bundle for Claude Desktop

Each release also has `ai-architect-mcp-codebase.mcpb`, for macOS arm64 and
Linux. The checks are the same, with GitHub CLI signed in here too
(`gh auth login`), and nothing is unpacked:

```bash
repo=cdeust/ai-architect-mcp-codebase
name=ai-architect-mcp-codebase.mcpb
folder=$(mktemp -d) && cd "$folder" &&
  tag=$(gh release view --repo "$repo" --json tagName --jq .tagName) &&
  gh release download "$tag" --repo "$repo" --pattern "$name*" &&
  shasum -a 256 -c "$name.sha256" &&
  gh attestation verify "$name" --repo "$repo" \
    --signer-workflow "$repo/.github/workflows/release.yml" \
    --source-ref "refs/tags/$tag" --bundle "$name.sigstore.json" &&
  echo "Every check succeeded: $folder/$name"
```

Open the file with Claude Desktop, which installs it as an extension, only when
the last line says that every check succeeded. `cd -` takes your shell back.

### Windows x86-64

In Git Bash, not in PowerShell, run
[the block for the archive](#install-the-binary) with `name` set to
`ai-architect-mcp-codebase-windows-x86_64.tar.gz`, and with `sha256sum -c` in
place of `shasum -a 256 -c`, which Git Bash may not have. Once every check
succeeded, and not before, move `ai-architect-mcp-codebase.exe` to a folder of
your `PATH`, or register its absolute path.

To compile it instead, [build from source](#build-from-source) in the x64 MSVC
developer PowerShell, with Rust and the engine's native build dependencies
installed. The checkout's `.cargo/config.toml` names the version of the engine
that `Cargo.lock` asks for. With lbug 0.24.0, the
[Rust wrapper](https://docs.rs/crate/lbug/0.24.0/source/build.rs#740) defines
`NOMINMAX` for its C++ shim, so no project-wide `CL` override is needed. For an
older release that locks lbug 0.23.1, set `CL` to `/DNOMINMAX` first; the
definition is also safe with the older wrapper.

## Build from source

Rust 1.95.0 is pinned by [`rust-toolchain.toml`](../rust-toolchain.toml), so
`rustup` installs and selects it for you. CI and the releases use the same
compiler. The build downloads the library that LadybugDB publishes for the
system (Linux and macOS on x86-64 and ARM, Windows on x86-64). On another
system it compiles LadybugDB's C++ core, which needs CMake and some minutes.

```bash
git clone https://github.com/cdeust/ai-architect-mcp-codebase.git
cd ai-architect-mcp-codebase
cargo build --release
```

Later builds are incremental.

To check the handshake, pipe three JSON-RPC requests into the binary:

```bash
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"health_check","arguments":{}}}' \
  | ./target/release/ai-architect-mcp-codebase
```

## Automatic host configuration

One command detects the installed hosts and writes the MCP entry for each:

```bash
ai-architect-mcp-codebase install
```

It configures six hosts when it finds them: Claude Code (`~/.claude.json`),
Codex CLI (`~/.codex/config.toml`), Gemini CLI (`~/.gemini/settings.json`),
Cursor (`~/.cursor/mcp.json`), VS Code (`Code/User/mcp.json`) and Zed
(`~/.config/zed/settings.json`).

The installer parses the existing file and adds or updates only the
`ai-architect` entry, so every other server in the file is kept. A file it
cannot parse safely is never overwritten; the installer prints the exact entry
to paste by hand instead. Zed's `settings.json` allows comments, which strict
JSON editing would destroy, so the installer never edits it in place and
prints the snippet with instructions. Codex's TOML is edited with `toml_edit`,
which keeps comments and formatting.

Flags: `--dry-run` prints the planned changes and writes nothing.
`--only <host>` and `--skip <host>` filter the host list, and `--only` forces a
host even when it was not detected. `--with-hooks` also registers the
Grep/Glob hook described below. A second run reports "no change".
`ai-architect-mcp-codebase uninstall` removes exactly the entries (and the
hook) that `install` added.

```bash
ai-architect-mcp-codebase install --dry-run                 # preview
ai-architect-mcp-codebase install --only cursor --only zed  # just these
ai-architect-mcp-codebase install --with-hooks              # add the grep-to-graph hook
ai-architect-mcp-codebase uninstall                         # remove our entries
```

Measured on the maintainer's machine in July 2026: `install` completed in
about 1.3 s, most of it process and database startup. `analyze_codebase` on
this repository's own `src/` (114 files, 16.5k nodes, 16.3k edges; index,
resolve and cluster) took about 12 s wall time, and the first
`search_codebase` returned at once. The one-time `cargo build --release` comes
before that and is not included.

### Fail-open grep-to-graph hook

`ai-architect-mcp-codebase install --with-hooks` registers a Claude Code
`PreToolUse` hook (matcher `Grep|Glob`) that runs
`ai-architect-mcp-codebase hook-augment`. Before a Grep or Glob in a project
that has an ai-architect graph, the hook injects a one-line suggestion to try
`search_codebase` or `query_graph` first. It never blocks the tool call: with
no graph, an unparseable payload or any error, it prints nothing and exits 0.
The hook is registered only when you pass `--with-hooks`. It is separate from the
code-discovery nudge that the plugin itself registers in `hooks/hooks.json`; see
[configuration.md](configuration.md#code-discovery-nudge-plugin-hooks).

## Claude Code plugin

```bash
claude plugin marketplace add cdeust/ai-architect-mcp-codebase
claude plugin install ai-architect-mcp-codebase@ai-architect-mcp-codebase-marketplace
```

The plugin's `.mcp.json` starts `bin/launch-plugin.sh` with no arguments, so
the plugin runs the `full` profile unless `AP_PROFILE=core` is set in the
environment Claude Code launches it from.

The plugin holds no binary: its first start downloads the one of its version,
and later starts use that copy. The launcher needs `bash` and `curl`; on
Windows, Git Bash has both. The server that it starts opens no connection.

Fresh marketplace installs require GitHub CLI 2.68 or newer. The bootstrap
(`bin/ensure-binary.sh`) verifies the release's attached Sigstore bundle
against the fixed
`cdeust/ai-architect-mcp-codebase/.github/workflows/release.yml` signer before
it installs any executable, and it never accepts a trust anchor supplied by a
manifest. The bundle avoids a Rekor transparency-log lookup, but `gh` can
still need the network to refresh Sigstore's TUF trust root on a cold cache.

This protects the official package, and a minimal-diff fork that changes only
metadata fails closed. It cannot make arbitrary code from a hostile fork
trustworthy, because such a fork can also replace the bootstrap itself. Check
that the marketplace slug is exactly `cdeust/ai-architect-mcp-codebase`.

## Developer escape hatch: running a local dev build in place of the release

`bin/ensure-binary.sh` pins the installed binary to a verified release digest
(see [security](security.md#release-verification)). The pin rejects any binary
the bootstrap did not download and verify itself, including one you rebuilt
from source on purpose. Set `AI_ARCHITECT_SOURCE_CHECKOUT=1` to opt out of the
pin for a local dev build. The bootstrap accepts two layouts under this flag,
and both need the explicit opt-in; the flag is never inferred from metadata.

In a plain source checkout, `$CLAUDE_PLUGIN_ROOT` itself contains `.git`,
because you registered a clone directly as the plugin root.

In a live-mount layout, the installed binary at
`target/release/ai-architect-mcp-codebase` is a symlink whose fully resolved
target lies outside `$CLAUDE_PLUGIN_ROOT`, inside its own `.git`-bearing
checkout. An example is a marketplace cache whose binary was replaced with a
symlink into a separate dev clone, so you can iterate without reinstalling the
plugin after every rebuild. This layout was added in
[#208](https://github.com/cdeust/ai-architect-mcp-codebase/pull/208). A plain
`.git`-at-root check cannot see it, because a marketplace cache has no `.git`
of its own.

The flag skips only the release-binary digest verification (`sha256sum`
against the cached or pinned digest) and, for a fresh install, the download
and Sigstore provenance check, for that one launch. The `Cargo.toml` and
`plugin.json` presence checks still run and still fail if either file is
missing. A plain source checkout still rebuilds when sources or the Cargo
configuration are newer than the binary. In the live-mount layout the bootstrap
uses the already-built executable the symlink resolves to. If it is missing or
not executable, build it in its source checkout; the cache never rebuilds it.

The flag is an explicit opt-in that the user sets, and packaged
metadata cannot trigger it. An attacker who can already write to your plugin
cache, and could replace the installed binary with a symlink to force this
path, could just as easily replace `bin/ensure-binary.sh` or
`bin/launch-plugin.sh`. The digest pin was never a defense against that
attacker. It defends the default path (flag unset), where the bootstrap is
what stands between a marketplace download and your shell. This escape hatch
leaves the default path unchanged: any digest mismatch there is still fatal.
Every accepted bypass is announced on `stderr`, even in quiet mode:

```
ai-architect-mcp-codebase: bootstrap verification skipped (source-checkout mode)
ai-architect-mcp-codebase: live-mounted dev symlink: <plugin-cache>/target/release/ai-architect-mcp-codebase -> <resolved dev path> (source checkout at <resolved .git root>)
```

If a marketplace-cache binary is
replaced by a live-mount symlink and `AI_ARCHITECT_SOURCE_CHECKOUT` is not
set, Claude Code shows only `MCP error -32000: Connection closed`. The real
cause is on stderr, which Claude Code does not surface for a failed MCP
launch. Run the launcher by hand with `CLAUDE_PLUGIN_ROOT` set to the plugin
cache directory to see it:

```bash
CLAUDE_PLUGIN_ROOT=/path/to/plugin/cache bin/launch-plugin.sh
# ai-architect-mcp-codebase: FATAL: cached binary digest mismatch; reinstall the plugin
```

An `export AI_ARCHITECT_SOURCE_CHECKOUT=1` in `~/.zshrc` alone is not enough.
`~/.zshrc` is read only by interactive shells, and the Claude Code plugin
launcher and its hooks run in non-interactive ones. Put the export in
`~/.zshenv`, or your shell's equivalent non-interactive startup file.

## Migrating from the Automatised Pipeline plugin

If the former Automatised Pipeline plugin is installed, remove it before you
install the current package:

```bash
claude plugin uninstall automatised-pipeline@automatised-pipeline-marketplace
claude plugin marketplace remove automatised-pipeline-marketplace
```

Claude MCP allowlists and permissions must also replace every prefix listed in
`revoked_claude_tool_prefixes` in the contract with
`mcp__plugin_ai-architect-mcp-codebase_ai-architect__<tool>`. The final
`ai-architect` segment is stable on purpose: it is the MCP server key, and the
plugin's distribution name is a separate field. The machine-readable source of
truth is [`mcp-contract.json`](../mcp-contract.json); consumer repositories
validate their allowlists against its derived `claude_tool_prefix` and do not
keep a spelling of their own.

Contract schema 1 requires `distribution`, `claude_plugin`,
`claude_marketplace`, `mcp_server`, `claude_tool_prefix` and
`revoked_claude_tool_prefixes`. Consumers must pin the raw contract URL to the
full commit SHA (tags can be moved), check that the prefix equals
`mcp__plugin_<claude_plugin>_<mcp_server>__`, and remove revoked prefixes from
allowlists instead of keeping them as aliases. Consumer PRs record the full
producer commit in their contract URL. The same contract ships in the crate,
the MCPB bundle and the signed release assets.

For Gemini CLI, uninstall the former extension identity before you reinstall
from the renamed repository:

```bash
gemini extensions uninstall ai-architect
gemini extensions install https://github.com/cdeust/ai-architect-mcp-codebase
```

## Configuring a host by hand

Each host below starts the binary by its name or its path, so
[install the binary](#install-the-binary) first.

### Gemini CLI

```bash
gemini mcp add --scope user -e AP_PROFILE=core ai-architect ai-architect-mcp-codebase
```

Without `--scope user`, Gemini CLI registers the server for the current project
alone.

Or [install the binary](#install-the-binary), then add the extension of this
repository (`gemini-extension.json`), which starts it from your `PATH`:

```bash
gemini extensions install https://github.com/cdeust/ai-architect-mcp-codebase
```

The extension also exposes three workflows from `skills/`:
`understand-codebase`, `impact-analysis` and `validate-change-plan`. They use
only the eight tools of the `core` profile and surface index coverage gaps
before they accept a negative graph result.

### OpenAI Codex CLI

The ChatGPT desktop app and the Codex IDE extension read the same
`~/.codex/config.toml`.

```bash
codex mcp add ai-architect -- ai-architect-mcp-codebase --profile core
```

Or in `~/.codex/config.toml`:

```toml
[mcp_servers.ai-architect]
command = "ai-architect-mcp-codebase"
args = ["--profile", "core"]
```

Or [install the binary](#install-the-binary), then add the packaged Codex
plugin and its three matching skills from this repository's marketplace:

```bash
codex plugin marketplace add cdeust/ai-architect-mcp-codebase
codex plugin add ai-architect-mcp-codebase@ai-architect-mcp-codebase
```

The Codex package lives under `plugins/ai-architect-mcp-codebase/`, with its
own `.mcp.json` fixed to `--profile core`. The root `.mcp.json` stays the Claude
plugin configuration and keeps the server's backward-compatible `full`
default.

### Cursor

`.cursor/mcp.json` (project) or `~/.cursor/mcp.json` (global):

```json
{
  "mcpServers": {
    "ai-architect": {
      "command": "ai-architect-mcp-codebase",
      "args": ["--profile", "core"]
    }
  }
}
```

### Windsurf

`~/.codeium/windsurf/mcp_config.json` takes the same `mcpServers` block as
Cursor.

### VS Code

`.vscode/mcp.json`:

```json
{
  "servers": {
    "ai-architect": {
      "type": "stdio",
      "command": "ai-architect-mcp-codebase",
      "args": ["--profile", "core"]
    }
  }
}
```

### Claude Code without the plugin

```bash
claude mcp add --scope user ai-architect -- /absolute/path/to/ai-architect-mcp-codebase --profile core
```

Without `--scope user`, Claude Code registers the server for the folder where you
type the command, and for no other.

### OpenAI Agents SDK (Python)

```python
from agents.mcp import MCPServerStdio

async with MCPServerStdio(
    name="ai-architect",
    params={"command": "ai-architect-mcp-codebase", "args": ["--profile", "core"]},
) as server:
    agent = Agent(name="Assistant", mcp_servers=[server])
```

## Upgrading an index from v0.15.0 to v0.16.0

Stop every process using the index and copy the entire output directory first.
v0.15.0 used LadybugDB 0.21.2 (format 47); v0.16.0 uses 0.24.0 (format 55).

On macOS arm64, an index of 31 Python files written by the published v0.15.0
was opened with the published v0.16.0. It answered with the same
counts of functions, relationships and files as a fresh v0.16.0 index. The next
`analyze_codebase` rebuilt the index in full. v0.15.0 then refused to open it
and named both formats, so going back needs the copy.

That check did not cover edges and counts added by `ingest_traces`. The full
rebuild reads only source files, so keep the original traces and replay them.

## Upgrading a development index from LadybugDB 0.23.1 to 0.24.0

Stop all processes using the index. Make a cold backup of the entire output
directory, including the graph, manifests, search index and sidecars. Preserve
the original runtime traces separately. Open a separate copy first.

[LadybugDB 0.24.0](https://github.com/LadybugDB/ladybug/blob/v0.24.0/src/include/storage/storage_version_info.h#L85-L97)
reads format 53 and writes format 55. After a checkpoint, the
[0.23.1 engine](https://github.com/LadybugDB/ladybug/blob/v0.23.1/src/include/storage/storage_version_info.h#L73-L84)
cannot reopen the new format. To roll back, stop the new server, restore the
whole backup into a clean directory and reopen it with the original binary.
Replay any subsequent traces from their original source. Reindexing source
alone loses runtime-only edges and observation counts.

To check this boundary without touching an existing index, supply two trusted
Codebase binaries built against the indicated versions and a private temporary
directory. The witness builds a synthetic graph, checks static and runtime-only
observations across restarts, requires the specific downgrade refusal, and
verifies that the old binary can read a restored backup.

```sh
python3 -B scripts/verify_lbug_upgrade.py --old "$BINARY_0231" --new "$BINARY_0240" --scratch "$SCRATCH"
```

This check covers the stated pair only. For the published v0.15.0, see
[the section above](#upgrading-an-index-from-v0150-to-v0160).

## Upgrading an existing LadybugDB graph from 0.22.3 to 0.23.1

Before the first 0.23.1 session, stop every server or client with the graph open
and make a cold backup of the **entire index output directory**, including
the database, its sidecar files and the index manifest. Keep that copy
untouched and verify the upgrade on a separate copy. If you have original
runtime traces, retain them too.

The upgrade test used a graph written by the development build with lbug
0.22.3 (format 49). The 0.23.1 engine reads that graph, but a checkpoint it
writes uses format 53, which 0.22.3 cannot read. The published plugin v0.15.0
used lbug 0.21.2, not 0.22.3. Direct upgrades from 0.21.2 and earlier were not
verified by that test; do not assume the same format or compatibility.

To roll back, stop the new server and restore the whole cold backup before
starting the exact version that wrote it. Switching the binary alone is not
a rollback. A fresh index from source does not reconstruct runtime-only edges
or observation counts from `ingest_traces`, and observations received since
the backup need to be replayed from their original traces. Do not mix sidecars
between the two copies.

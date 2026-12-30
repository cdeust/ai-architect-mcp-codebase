# Contributing to ai-architect-mcp-codebase

Thanks for considering a contribution. This is a Rust MCP server with
**30 tools, 2900+ tests, zero warnings, every constant sourced**. Every
change is held to that bar.

---

## What this project is

A Rust stdio JSON-RPC server (no SDK — we own the wire). Indexes
Rust / Python / TypeScript codebases via tree-sitter, persists to
LadybugDB (an embedded property-graph engine),
resolves cross-file imports + calls, detects functional communities via
Louvain + C2 repair, traces execution flows, and exposes hybrid
BM25 + sparse TF-IDF + RRF search. Read-only intelligence — never
writes code, never opens PRs. See [docs/architecture.md](docs/architecture.md) for the
architecture.

---

## Dev setup

**Prerequisites:** Rust 1.95.0 — pinned by `rust-toolchain.toml`, so `rustup` installs and selects it for you. The
build links the library that LadybugDB publishes; CMake is needed only on a system
for which it publishes none.

```bash
git clone https://github.com/cdeust/ai-architect-mcp-codebase.git
cd ai-architect-mcp-codebase
cargo build --release

cargo test --release --workspace   # full test suite (2900+ tests, the badge of docs/development.md)
cargo clippy --release -- -D warnings   # zero warnings policy
cargo fmt --check
```

The `.mcp.json` shipped at the repo root registers the binary with Claude
Code automatically when you open the directory.

**Iterating on the installed plugin instead of the repo's `.mcp.json`:** if
you develop against a marketplace-installed plugin (so you can dogfood the
exact install path other users hit), the plugin cache's binary digest pin
will reject your rebuilds unless you opt out with
`AI_ARCHITECT_SOURCE_CHECKOUT=1`. See [docs/install.md, developer escape
hatch](docs/install.md#developer-escape-hatch-running-a-local-dev-build-in-place-of-the-release)
for the two accepted checkout layouts, what the flag skips and keeps,
and the non-interactive-shell gotcha (`~/.zshenv`, not `~/.zshrc`).

---

## Branching + workflow

- `main` is the integration branch.
- Branch naming: `feature/<short-slug>`, `fix/<short-slug>`, `docs/<short-slug>`, `tool/<tool-name>` (for new MCP tools).
- One MCP tool per PR when adding new ones. The JSON schema, the handler,
  the receipt-style response shape, and the integration test all in the
  same commit.
- Conventional commit messages preferred. Reference issue numbers in the
  body when applicable.
- Sign off every commit: `git commit -s`. The `DCO` check fails a PR with an
  unsigned commit; `git rebase --signoff main` fixes a branch. See
  [GOVERNANCE.md](GOVERNANCE.md#contribution-licensing).
- A person's pull request from a branch of this repository gets three reviews
  from Claude at most, one for each push, and one more each time the owner sets
  the label `claude-rereview`. What the last review did not accept goes to a new
  pull request. The rules are in
  [docs/agent-guidance.md](docs/agent-guidance.md).
- A pull request from a fork runs the tests, but gets no review from Claude and
  no automatic merge: the owner reviews it and merges it.

---

## Coding standards (excerpt)

Standard Rust style + a few project-specific rules. The full bar comes
from [zetetic coding standards](https://github.com/cdeust/zetetic-team-subagents/blob/main/rules/coding-standards.md):

- **No warnings.** `cargo clippy --release -- -D warnings` must pass.
  Allow-attributes need an inline justification.
- **No `unwrap()` / `expect()`** in non-test code unless paired with a
  comment explaining why the option/result is provably non-`None` /
  non-`Err` at that point.
- **No `unsafe`** without an explicit safety comment per
  [Rust's `unsafe` guidelines](https://doc.rust-lang.org/nomicon/).
- **§8 Source discipline.** Every numeric constant ≥3 significant digits
  needs a `// source:` annotation (citation, benchmark path, measured
  data with date, or "provisional heuristic" with a calibration plan).
- **§4.1 File ≤500 lines, §4.2 function ≤50 lines.** Split along concern
  boundaries, not arbitrary line counts. `scripts/check_file_lengths.py`
  holds the first rule in the `regression` stage, and lets no older file
  through:
  - **Code is covered, in whatever folder:** every file that git tracks whose
    extension is that of a language, and every script that begins with `#!`.
    An extension that the check does not know is refused until someone writes
    there whether it is code, and so is the name of a file without one, such
    as `Makefile`.
  - **A test is exempt:** what is under a folder named `tests` or `fixtures`,
    `*_tests.rs`, `tests.rs` and the corpus of the fuzzer. A test file is as
    long as its cases, and a fixture as the file that it stands for.
  - **What has no modules is not covered:** documents, images, data, tables,
    lock files, patches and settings.
  - **A workflow is settings, and what its steps run is code.** The jobs, their
    conditions and their permissions have no limit. The text of a `run:` has 50
    lines at most, as a function, and those of one file 500 together. A longer
    program, and any that a step would hand to Python with `<<`, is a file of
    `scripts/`: there its tests load it, two workflows share it, and the check
    of its language reads it.

  No stage of the CI measures another function: the review holds that limit.
- **No `Box<dyn Trait>`** when an enum dispatch table works. Reflection
  for control flow is refused per §7.
- **`Result<T, E>` over panics** at every public API boundary.

---

## Adding an MCP tool

Each new tool must:

1. **Have a JSON schema**, in a `src/tool_schemas*.rs` file. The handler checks
   the arguments and names the field that is wrong.
2. **Return a receipt-style response** with timing + counts. No bare
   payloads.
3. **Use reason codes on error.** No cryptic protocol errors that don't
   map to a documented failure mode.
4. **Have an integration test** that exercises the full stdio path
   (request envelope → JSON-RPC frame → handler → response). Unit tests
   alone are insufficient.
5. **Be documented in the tool table of [docs/tools.md](docs/tools.md)**, which
   `scripts/check_doc_claims.py` checks by name, with the number of tools in
   its heading.

Reference: look at `health_check_payload` in `src/server.rs` for the simplest
tool shape, `src/indexing_handlers.rs` for the canonical heavy-lifting
pattern, and `src/process_impact_handlers/impact.rs` for the cross-graph query
pattern.

---

## Modifying graph algorithms

Graph code (Louvain, C2 repair, Tarjan SCC, Leiden, BFS process tracing)
is tested against published reference implementations. Changes here:

1. **Cite the source paper.** Modifications relative to canonical
   pseudocode require a `// source:` block explaining the divergence.
2. **Preserve invariants.** Modularity must monotonically increase across
   Louvain rounds. Tarjan SCC must produce a valid topological order on
   the condensation.
3. **Benchmark before + after.** `benchmarks/graph-algorithms/` has the
   reference fixtures. A regression of >5% on any benchmark blocks
   merge unless explicitly justified.

---

## Testing

```bash
cargo test --workspace                  # full suite (2900+ tests, the badge of docs/development.md)
cargo test --release --workspace        # same suite, release profile
cargo test --release --workspace -- --test-threads=1   # serial mode (debugging flakes)
cargo bench                             # micro-benchmarks
```

The per-stage `tests/*_integration.rs` suites drive the pipeline end to end
against fixture data, and several of them (`tests/artifact_bootstrap.rs`,
`tests/installer.rs`, `tests/temporal_runtime_edges.rs`) spawn a real process
and exercise the wire protocol. These are slow but load-bearing — a wire-level
regression is a regression we ship.

### Testing policy (mandatory)

This is a policy, not a preference. It is what the OpenSSF Best Practices
criteria `test_policy_mandated`, `tests_are_added` and `regression_tests_added50`
are answered against, so it has to be true rather than aspirational.

1. **New functionality ships with tests in the same pull request.** Any change
   that adds a tool, a graph edge kind, a parser lane, or any other behaviour a
   consumer can observe MUST add tests for it to the automated suite. A PR that
   adds behaviour and no test is not ready for review.
2. **Every bug fix ships with a regression test that fails on the pre-fix
   code.** Name it after the failure, not the fix, and reference the issue
   number in the file header — the existing suite does this (see
   `tests/no_naive_cypher_escape.rs` for #16, `tests/coverage_honesty.rs` for
   #57, `tests/parser_parse_bound.rs` for #148).
3. **A defence that only a reviewer enforces will be defeated.** Where a fix can
   be silently reintroduced, add a mechanical guard that fails `cargo test`,
   not a comment asking future readers to be careful.
4. **Line coverage must not fall below 90%.** The Pipeline's `unit` stage
   (`ci.json`) runs the whole workspace once under `cargo llvm-cov`, holds its
   Cobertura line rate to a 90% floor, and checks the coverage badge of
   `docs/development.md` against that same run (ADR-0057). Run it locally
   before a large change: `bash scripts/ci_unit.sh`.
5. **Every test has a result** (ADR-0066). No `#[ignore]`, and no `return` before
   the assertions because a tool or a file is missing: Rust counts that as a pass.
   A test calls `needs("…")`, which fails and says how to install the program. The
   tools come from `rust-toolchain.toml`, a test for one platform is `#[cfg]`-gated,
   and a measure is a benchmark. `tests/every_test_has_a_result.rs` refuses the rest.

---

## Releasing

**A release is not shipped until its pins move.** Tagging, building the
binaries and cutting the GitHub release deliver nothing to plugin installs
on their own: installs subscribe through `.claude-plugin/marketplace.json`,
and the `version` pinned there is what they resolve. A tag the manifest does
not name reaches nobody, and produces no error anywhere.

Four files carry the version and must move together:

| File | Field |
|---|---|
| `.claude-plugin/marketplace.json` | `metadata.version` + `plugins[].version` |
| `.claude-plugin/plugin.json` | `version` |
| `server.json` | `version` + `packages[].version` |
| `Cargo.toml` | `package.version` |

The release checklist therefore ENDS with:

```bash
# after the release run of the tag has ended, before considering the release done
python3 scripts/check_marketplace_pins.py   # must exit 0, without a NOTICE of the registry
```

CI enforces this — the `marketplace-pins` workflow runs on PR/push touching
the manifest and on a weekly cron, because pins go stale by inaction and
inaction never opens a PR. The gate reads the latest local git tag, so it
detects a stale pin even when every manifest agrees with itself.

The gate also compares the version of this repository with the one that the
public MCP registry serves. No list says what may differ: facts do.

| The registry serves | The gate |
|---|---|
| the same version | says nothing |
| an older one, or none, and the tag of this version is not there | gives a notice |
| an older one, or none, and the tag is there | asks the registry again, and fails unless it has this version now |
| a newer one | fails, always |
| another one of the same rank (only the build differs), or a text that is no semantic version | fails: release another number |
| nothing, because it does not answer | fails: nobody knows what it serves |
| anything, while GitHub is past a limit when it is asked for the tag (429, or a 403 whose words, `retry-after` or `x-ratelimit-remaining: 0` say so) | fails, as for no answer; any other 403 is a refusal |
| an answer in another form | fails: this gate would check nothing until it can read it |
| anything, with a certificate that does not hold | fails: a person has to see it, and nothing starts again |

So it is red for the minutes between the push of a tag and the end of its
release, and says there to run it again after that. A difference is never a
success, but for the older version before the tag.

When the registry is behind and GitHub does not say whether the tag is there,
the gate fails: a difference was seen, and nothing excuses it. When it fails for
want of an answer alone, its last line is the word for which `job-retry.yml`
starts a job of `main` again. In a pull request a person does. The gate never
waits for the end of a limit itself: it can be an hour away, and a machine would
wait with it. `scripts/ci_no_answer.py` tells a silence from a refusal, here and
in every other program.

A plugin of another repository that the manifest pins follows the same rule: it
passes once GitHub said that everything it gives is right.

| The manifest gives | GitHub has to say |
|---|---|
| a version | that it is the latest release |
| a commit (`sha`) | that it is on the default branch, and that the tag of the version names it |
| a `ref` beside a commit | that it is at that commit, or is a branch that has it |
| a `ref` without a commit | that it is at the tag of the version |

Claude Code installs the commit, and without one the `ref`, so such a plugin
installs the version that it announces. One that gives a version alone says
nowhere which commit it means: only its version is judged. One that gives a `ref`
alone, or nothing, announces no version, so there is nothing to compare and GitHub
is not asked. No answer, a repository or a name that is not there and an answer in
another form fail, and only the first starts the job again. This manifest has no
such plugin today; that of Cortex has.

The gate also fails when it has nothing to compare: no `server.json` or
`manifest.json`, no version in one of them, no name in `server.json`, or no
version for this repository in `.claude-plugin/marketplace.json`. The schema of
the registry wants the `repository` of `server.json` to be an object with a
`url` and a `source`, so another form of it fails.
`rattle/registry_version` proves the answers on the versions and `rattle/no_answer`
what a silence is (ADR-0064). The scripts read them from the tables of
`scripts/decisions/`. The files of the gate are shared with `cdeust/Cortex`:
change them in both repositories.

Source: the 2026-07-25 incident — this repo's manifests both sat at 0.8.0
while `server.json` and the latest tag were at v0.8.2, a three-way split
that shipped v0.8.1 and v0.8.2 to zero installs (#67). The same class in
`cdeust/Cortex` withheld six `zetetic-team-subagents` releases and two
`cortex-viz` releases (cdeust/Cortex#179).

### What `install` proves before and after a release

The pipeline's `install` job installs the plugin from the checkout and runs
`scripts/smoke_claude_plugin.py --installed`, which first reads the
repository's latest release: one request to the github.com page
`https://github.com/cdeust/ai-architect-mcp-codebase/releases/latest`, without
following the redirect, whose `Location` ends in `/releases/tag/v<X.Y.Z>`. No
REST call and no token are used, so the check does not depend on the anonymous
REST quota that hosted runners share. The latest release is the most recent
one that is neither a draft nor a prerelease, so a draft, a release candidate
and a bare tag never count. Any answer other than that redirect fails the job.

| `plugin.json` version | What `install` requires |
|---|---|
| The latest release, or below it | The published contract. The launcher downloads the asset, verifies its checksum and provenance, and answers the exact tool catalog of that tag and `health_check`. Unchanged, and mandatory: a missing asset or catalog fails, which is also what happens to a version that was skipped or lowered. |
| Above the latest release | The launcher fails closed: exit 1, `FATAL: release asset unavailable: …/v<version>/…`, curl's 404, no answer on stdout, no source build, no binary installed. The job prints `INSTALL: v<version> is not released yet; …`. A launcher that starts a server here is a failure. |

So a release pull request can merge and be tagged: before this, `install`
needed assets that only exist after the tag, and both `merge` and `tag` need
`install`. What the unreleased branch does not prove is the download path. The
tool catalog and `health_check` of the release commit are proved by the `e2e`
job on that commit, from a binary built from source. The assets are proved by
`release.yml`: `verify_staged_assets` checks every checksum and attestation on
the draft, and `publish_verified_release` makes the release public, downloads
each asset anonymously, verifies it again, and returns the release to draft if
that fails. The next `install` run after the release takes the published
branch, because that release is then the latest.

**The release window.** Between the merge of the version bump and
`publish_verified_release`, a plugin updated from the marketplace has a
launcher that names assets that are not public yet. It stops with
`FATAL: release asset unavailable: <url>` (no fallback to a source build in a
marketplace install) and starts normally on the next launch after the release
is public.

The SBOM asset is checked the same way before it is attested:
`scripts/check_sbom_identity.py` fails the `sbom` job unless the file's root
component is `ai-architect-mcp-codebase` at the tag's version.

### Publishing `server.json` to the MCP Registry

**Automatic.** The `publish_registry` job in `.github/workflows/release.yml`
publishes `server.json` to the official MCP Registry
(`registry.modelcontextprotocol.io`) with the `mcp-publisher` CLI, after
`publish_verified_release` succeeds — it can never run against a `.mcpb`
release asset that does not exist yet or is still a draft. Authentication
uses `mcp-publisher login github-oidc`: the job's GitHub Actions OIDC token
is exchanged for a registry credential scoped to `io.github.cdeust/*`. No
secret is stored or required. Source:
[modelcontextprotocol/registry — GitHub OIDC (CI/CD)](https://github.com/modelcontextprotocol/registry/blob/main/docs/reference/cli/commands.md)
and [publishing from GitHub Actions](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/github-actions.mdx),
verified 2026-08-10.

`server.json`'s committed `packages[0].fileSha256` is a placeholder
(`"000...0"`) **by design**: that digest is a property of the built `.mcpb`
bundle and cannot be known before it is built. The `publish_registry` job
downloads the public, checksum- and attestation-verified `.mcpb` asset,
computes its real digest, and patches a runtime copy of `server.json`
before publishing — the committed file is never rewritten. `version` and
`packages[0].identifier`, which *are* known ahead of the build, are still
asserted against the tag being published; a stale commit fails the job
loudly instead of publishing wrong metadata.

Before publishing, the job downloads and re-verifies the `.mcpb` asset's
checksum and provenance attestation. After publishing, it queries the
registry's own API and fails the job if the response does not match — a
green `mcp-publisher publish` exit code is not treated as proof.

**Recovery / first-publish path.** If the registry entry is missing or
stale for a tag whose GitHub Release is already public — including the
very first publish under a renamed identity — re-run `publish_registry` via
`workflow_dispatch` on `release.yml` with the `tag` input set to the
existing tag (e.g. `v0.9.1`). This does not rebuild or re-release anything;
it refuses to run without an explicit tag.

---

## What NOT to do

- Don't introduce a new dependency without justification. The Cargo.toml
  is curated; new crates need an issue discussion or an ADR.
- Don't change the root crate's dependencies without refreshing
  `fuzz/Cargo.lock` in the same pull request. The fuzz harness depends on the
  root crate by path, and `regression` checks every committed lock as it is
  (`--locked`, ADR-0058). `cargo update --manifest-path fuzz/Cargo.toml
  --workspace` changes only what the new requirement needs.
- Don't bypass `cargo clippy`. If clippy is wrong, file an upstream
  issue and add a single `#[allow(...)]` with a comment in the same PR.
- Don't add a tool with no integration test.
- Don't merge a graph-algorithm change without before/after benchmarks.

---

## Code of Conduct

This project follows [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).

---

## Reporting security issues

See [`SECURITY.md`](SECURITY.md). The MCP server reads filesystem paths
from untrusted input; any path-traversal or injection issue is
high-priority.

---

## License

MIT. Contributions are licensed under the same and signed off under the
[DCO](https://developercertificate.org/). See [`LICENSE`](LICENSE).
The graph-theoretic and IR algorithms used remain attributable to their
original authors; the MIT license covers this implementation.

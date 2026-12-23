# ADR-0057: Every check of `ci.yml` runs in a Pipeline stage, once

**Status:** Accepted
**Date:** 2026-12-18
**Decision-makers:** cdeust
**Supersedes:** nothing. **Finishes** the migration that zetetic-team-subagents
`docs/superpowers/specs/2026-10-22-single-ci-design.md` decided: its non-goals say that
fuzz, identity and the other extra workflows stop running on pull requests, and the
`Pipeline` is the one CI of a pull request.
**Amended by:** ADR-0058 (`cargo audit` and `cargo deny` run in `regression`);
ADR-0059 (the proof of the verdict table runs in `regression`);
ADR-0062 (so does the proof of every other table, unless a run on `main` left its record).
**Related:** the measurements of PR #620 and #622 (below); `ci.json`;
`scripts/ci_regression.sh`; `scripts/ci_e2e.sh`; `scripts/ci_environment.sh`;
`scripts/tests/test_ci_stages.py`.

## Context

Measured on PR #620 (head of 17 Dec 21:28Z) from the GitHub jobs API and the job logs:

- The `Pipeline` took 1 h 57. About 92 of those 117 minutes were compilation. The
  dependencies alone take about 17 minutes in each Linux job, because lbug's C++ is
  built from source.
- `ci.yml` ran beside it and did the same work again. `cargo test` took 47.7 min and
  `cargo llvm-cov` took 43.9 min, so the suite ran three times per pull request.
  `cargo build --release` (20.1 min) built the release binary a third time.
- Only `merge` (the Pipeline's last job) and CodeQL are required checks. About ten checks
  ran only in `ci.yml`, so a red result did not stop the merge: clippy, rustfmt, the
  README claims, the release smokes, the Codex validators, ShellCheck, the skills sync,
  the distribution identity, the move proof and the doc-claims unit tests. #620 merged
  with `ci.yml` red: the README claimed 3900+ tests while the suite counted 4017.
- `regression` ran `cargo test --test graph_accuracy`, which compiled the whole
  dependency tree (18.5 min) for a 14 s test. That test already runs inside `unit`
  (`cargo llvm-cov --workspace`, line 4635 of the unit log).
- Fuzz (63 runner-minutes) and the Windows build (12) ran on every pull request and
  gated nothing. #622's `cargo test` log counts zero doctests, and llvm-cov does not run
  doctests.

## Decision

1. **`ci.yml` is deleted. Each check it ran moves into the stage that already holds
   what it needs**, where a red result stops the Pipeline:
   - `unit` runs the suite once (`cargo llvm-cov --workspace --no-report`) and tees its
     log. The Cobertura floor, the JSON export and the README test-count and coverage
     claims (`check_doc_claims.py --test-log --coverage-json`) all read that one run.
     `cargo llvm-cov clean --workspace` runs first, as it did in `ci.yml`: `--no-report`
     turns off cargo-llvm-cov's own clean ("disabled when --no-clean, --no-report, or
     --no-run is passed", cargo-llvm-cov README 0.8.7), and the cache restores
     `target/`. Without it an earlier run's profraw data and test binaries count with
     this run's: a false 89.83 % against 91.20 % on a Cargo.lock-only change (ci.yml job
     101848229453 against 101476560941; tool_schemas.rs counted 1,242 lines instead of
     571). A replay on a one-file crate (cargo-llvm-cov 0.8.7, stable Rust) did not
     reproduce it, neither after deleting a test nor after a version bump: it kept one
     test binary and counted the right lines. The stale count needs the conditions of
     the measured runs (a restore-key cache, a dependency bump), so the hosted
     measurement and the tool's own recommendation are what the clean rests on.
     `clean --workspace` removes only the workspace crates' artifacts, so the cached
     dependencies, lbug among them, are kept.
   - The README test count is the whole workspace's, as `unit` measures it (4,135:
     the root package's 4,017 plus the 118 tests of the four other members). The
     README and CONTRIBUTING commands say `cargo test --workspace` to match.
   - `regression` (`scripts/ci_regression.sh`) runs every check that needs no compiled
     crate: the script tests, the doc-claims gate's tests, the move proof both ways,
     the skills sync, the distribution identity, the plugin bootstrap, ShellCheck (now
     over the stage scripts too) and `cargo fmt --check`.
   - `e2e` (`scripts/ci_e2e.sh`) builds the release binary once, then runs everything
     that reads it: the four smokes, the index-cost check, the Codex validators, clippy
     and the doctests. Clippy runs with `--release` after the build, so it reuses the
     output of lbug's build script, the C++ library: cargo keys a build script's output
     by profile, not by check or build mode. Clippy still checks every Rust dependency
     again, in check mode, and the doctests may rebuild Rust libraries under
     `lto = "thin"`. Two facts back the reuse. On a throwaway crate, `cargo clippy
     --release --all-targets` after `cargo build --release` ran the dependency's build
     script zero more times. `cargo tree` for `-p root -e normal,build`, for
     `--workspace -e normal,build,dev` and for `-p` with dev-dependencies gives lbug's
     build-script closure the same features, so the workspace's feature unification
     does not rebuild it. Not proven until the first hosted run: the reuse under this
     repository's `--workspace`, `--doc` and LTO. That run's log must show one
     `target/release/build/lbug-*/out` and one `Running build-script` for lbug.
   - `environment` starts the binary it built on all three systems
     (`scripts/smoke_binary.py`). On Windows this is the check `windows-build.yml` ran
     on pull requests.
   - Not carried over, none of which gated: the run-summary line that printed the
     measured coverage, `--nocapture` on `graph_accuracy`, and `graph_accuracy`'s own
     early signal; its floor fails `unit` like any other test.
2. **The duplicate `graph_accuracy` run leaves `regression`**: one run, inside `unit`.
3. **Fuzz and the Windows build leave the pull-request path**, as the design decided.
   Fuzz keeps its daily schedule and runs on dispatch. `windows-build.yml` keeps main
   and dispatch.
4. **The Codex validators are fetched without a GitHub token**, from
   raw.githubusercontent.com at their pinned commits, over HTTPS only (redirects
   included). Each body is held to its SHA-256 (measured 2026-12-18, identical through
   the contents API), and a body that differs is never executed. The Pipeline's `e2e`
   job has no token to give `gh`, and the pinned hash is a stronger guarantee than the
   commit in a URL alone. The pins are data, in `scripts/codex-validators.json`. The
   files are fetched, not vendored: the plugin ships this whole repository (marketplace
   source `./`), so a vendored copy would redistribute OpenAI's Apache-2.0 files inside
   this MIT plugin. That is a licensing decision, not taken here.
5. **The marketplace-pin gate's offline tests run in `regression`.** They ran only in
   `marketplace-pins.yml`, which gates nothing; its live check still needs a token and
   stays there.

## Consequences

- **Per push:** about 133 runner-minutes of `ci.yml`, 63 of fuzz and 12 of Windows are
  gone, out of about 350 measured on #620. `regression` sheds about 18.5 min from the
  serial critical path. `e2e` gains the smokes, the validators, clippy's check of the
  Rust crates and the doctests. These are estimates from #620's terms; the hosted
  before/after with `ci-measure.py` is recorded in the pull request.
- **About ten checks gate for the first time.** A stale README number now fails `unit`
  instead of a check nobody reads.
- **Every `ci.json` change cools every Cargo cache once**: the template keys the caches
  on `ci.json`'s hash.
- **Not solved here: the four cold lbug builds on the critical path (about 70 min).**
  Their cause is in the rendered template, not in this repository's files. The caches
  are keyed per job and written from pull requests, so no pull request reads another's
  cache. No `main` cache exists, because a resolver merge starts no push run. The
  rendered `pipeline.yml` is Cortex's copy of 12 November, 141 lines off the template.
  The owner chose (18 December) to fix the keying at the source, in the template, and
  re-render each repository; the plan is in the CI critical-path audit of 18 December,
  step 3. Any stage that runs `cargo llvm-cov --no-report` keeps the clean above once
  `main` writes the cache every pull request restores.
  Solved on 23 December by ADR-0061: `lbug` is no longer compiled, and a schedule of `main`
  writes the cache that every pull request reads.
- **Not in a stage, and outside this decision:** `supply-chain-audit.yml` (`cargo audit`
  and `cargo deny`, on pull requests that change `Cargo.toml` or `Cargo.lock`),
  `marketplace-pins.yml`'s live check, `dco.yml` and the Claude review still run beside
  the Pipeline and gate nothing. The supply-chain audit matters most: `low_risk_files`
  is exactly `Cargo.lock` and `Cargo.toml`, so a low-risk dependency update merges with
  no review and an audit that does not gate. Making it gate (a stage, or a required
  check) is the owner's decision, put to him with this fact. He decided it must gate:
  ADR-0058 runs it in `regression`.
- **A raw.githubusercontent.com outage now fails `e2e`.** The fetch retries three times.
- **Narrowed and named:** clippy now lints the release profile. The only
  `debug_assertions` text in `src/` is the cfg-expression parser's handling of the
  name, not a `#[cfg(debug_assertions)]` item, so no code goes unlinted.
- A broken fuzz harness now fails the nightly run instead of a pull request's
  non-gating smoke.

## Pillars

- **Research:**
  - Baseline: #620 and #622, measured from job logs.
  - `scripts/tests/test_ci_stages.py` and `test_ci_environment.py` run each stage with
    every tool replaced by a recorder and hold it to its exact list of calls, never to
    the script's text. Each call is then made to fail once, and the stage must stop
    there. The validator script runs against two fake bodies: matching pins run both
    validators, a changed body or a broken pins file runs nothing.
  - The independent review's 13 mutants of the stage scripts, plus three more (the
    llvm-cov clean, `--proto-redir`, the lbug build variable), were replayed against
    these tests: 15 of 16 are killed. The survivor is a wrong digest in
    `codex-validators.json`: only the real body can show it, and `e2e`'s fetch then
    fails.
  - Hosted before/after: in the pull request.
- **SSDLC:**
  - The gate widens: ten checks now stop a merge.
  - The validator fetch drops a credential and adds a content pin.
  - No cache write path changes here.
- **Operations:** no data or secrets involved.

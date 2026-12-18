# ADR-0057: Every pull-request check runs in a Pipeline stage, once

**Status:** Accepted
**Date:** 2026-12-18
**Decision-makers:** cdeust
**Supersedes:** nothing. **Finishes** the migration that zetetic-team-subagents
`docs/superpowers/specs/2026-10-22-single-ci-design.md` decided: its non-goals say that
fuzz, identity and the other extra workflows stop running on pull requests, and the
`Pipeline` is the one CI of a pull request.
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
   - `regression` (`scripts/ci_regression.sh`) runs every check that needs no compiled
     crate: the script tests, the doc-claims gate's tests, the move proof both ways,
     the skills sync, the distribution identity, the plugin bootstrap, ShellCheck (now
     over the stage scripts too) and `cargo fmt --check`.
   - `e2e` (`scripts/ci_e2e.sh`) builds the release binary once, then runs everything
     that reads it: the four smokes, the index-cost check, the Codex validators, clippy
     and the doctests. Clippy runs with `--release` after the build, so it reuses the
     lbug library the build compiled. Cargo keys a build script's output by profile, not
     by check or build mode. This was checked on a throwaway crate: `cargo clippy
     --release --all-targets` after `cargo build --release` ran the dependency's build
     script zero more times.
   - `environment` starts the binary it built on all three systems
     (`scripts/smoke_binary.py`). On Windows this is the check `windows-build.yml` ran
     on pull requests.
2. **The duplicate `graph_accuracy` run leaves `regression`**: one run, inside `unit`.
3. **Fuzz and the Windows build leave the pull-request path**, as the design decided.
   Fuzz keeps its daily schedule and runs on dispatch. `windows-build.yml` keeps main
   and dispatch.
4. **The Codex validators are fetched without a GitHub token**, from
   raw.githubusercontent.com at their pinned commits. Each body is held to its SHA-256
   (measured 2026-12-18, identical through the contents API), and a body that differs is
   never executed. The Pipeline's `e2e` job has no token to give `gh`, and the pinned
   hash is a stronger guarantee than the commit in a URL alone.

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
  rendered `pipeline.yml` also differs from the template's current version. Changing
  that changes the CI of every repository the template renders, so it is the owner's
  decision. It is put to him with the measurements, not built here.
- **Narrowed and named:** clippy now lints the release profile. The only
  `debug_assertions` text in `src/` is the cfg-expression parser's handling of the
  name, not a `#[cfg(debug_assertions)]` item, so no code goes unlinted.
- A broken fuzz harness now fails the nightly run instead of a pull request's
  non-gating smoke.

## Pillars

- **Research:**
  - Baseline: #620 and #622, measured from job logs.
  - `scripts/tests/test_ci_stages.py` pins each moved check to its stage. It also runs
    each stage with its tools stubbed: order, propagation of a failure, and rejection
    of a changed validator body.
  - Hosted before/after: in the pull request.
- **SSDLC:**
  - The gate widens: ten checks now stop a merge.
  - The validator fetch drops a credential and adds a content pin.
  - No cache write path changes here.
- **Operations:** no data or secrets involved.

# ADR-0058: cargo audit and cargo deny gate the merge, in `regression`

**Status:** Accepted
**Date:** 2026-12-18
**Decision-makers:** cdeust
**Amends:** ADR-0057, whose "not in a stage" consequence left the supply-chain
audit outside the Pipeline and put the choice to the owner.
**Related:** `scripts/run-supply-chain-audit.sh`; `scripts/supply-chain-tools.json`;
`scripts/lib/pinned-fetch.sh`; `scripts/tests/fixtures/supply_chain/`;
`.github/workflows/supply-chain-audit.yml`; `deny.toml`;
`scripts/tests/test_ci_stages.py`; `fuzz/Cargo.toml`; `fuzz/Cargo.lock`; `.github/dependabot.yml`.

## Context

- Only `merge` and CodeQL are required checks (GOVERNANCE.md). `cargo audit` and
  `cargo deny` ran in `supply-chain-audit.yml`, on pull requests that change
  `Cargo.toml` or `Cargo.lock`, daily and on pushes to `main`. A red result there
  stopped nothing.
- `ci.json`'s `low_risk_files` is `Cargo.lock` and `Cargo.toml`. A Dependabot minor or
  patch update of those files merges on green required checks with no review
  (`pipeline-post-merge.yml`, `_is_low_risk`). So a dependency update could reach `main`
  with no review and with an audit that gated nothing.
- The tools were built with `cargo install --version ^0.22` and `^0.20`, so each run
  could take a different version, compiled for about 4 minutes. The run on #625 took
  cargo-audit 0.22.2 and cargo-deny 0.20.2 and passed on this tree.
- On 18 December the owner decided that cargo audit and cargo deny must gate the merge.

## Decision

1. **`regression` runs them on every pull request.** `scripts/ci_regression.sh` calls
   `scripts/run-supply-chain-audit.sh`. `merge` needs `regression`, and `regression`
   runs on every pull request, documentation-only ones included. A low-risk update is
   therefore audited before it merges.
2. **Every committed `Cargo.lock` is a tree to check.** `_is_low_risk` matches
   `Cargo.lock` in any directory, and `fuzz/` is a workspace of its own with its own
   lock. The script reads the committed locks from `git ls-files`, so a new workspace
   cannot be left out. It stops if the root lock is not among them. On each lock it
   runs `cargo audit --file <lock>`, then `cargo deny --manifest-path <dir>/Cargo.toml
   --locked`, so the committed lock is checked as it is and never re-resolved. Wiring
   the fuzz tree in found it failing:
   - three yanked crates (`serde`, `serde_core`, `serde_derive` 1.0.229), updated to
     1.0.230;
   - no licence on the harness crate, now `MIT` as every crate of the root workspace;
   - `libfuzzer-sys` is `(MIT OR Apache-2.0) AND NCSA`, NCSA covering LLVM's libFuzzer
     runtime. NCSA is accepted for that one crate in `deny.toml`'s `exceptions`, not
     added to `allow`: the shipped binary still takes only the `allow` list.

   Dependabot now watches `/fuzz` too, so the update that clears a fuzz-only advisory
   is opened like any other.
3. **Release binaries, pinned by SHA-256.** cargo-audit 0.22.2 and cargo-deny 0.20.2,
   the versions that passed on #625, come from their upstream release archives (the
   x86_64 Linux musl builds). They are held to the digests in
   `scripts/supply-chain-tools.json` (GitHub's recorded asset digests, the same as
   measured on download). The fetch is the one `run-codex-validators.sh` already used,
   moved to `scripts/lib/pinned-fetch.sh` so both scripts share it: HTTPS only,
   redirects included, and the body compared before anything reads it. No
   `cargo install`: the archives cost seconds where the build cost about 4 minutes.
4. **A known-vulnerable tree first.** Each tool must first report RUSTSEC-2021-0003 in
   `scripts/tests/fixtures/supply_chain/` (`smallvec` 1.6.0). It must exit non-zero and
   name the advisory. A tool that passes the fixture, warns without failing, or fails
   for another reason stops the run, because its silence on this tree would prove
   nothing. The fixture files are not named `Cargo.*`, so no dependency scanner reads
   them as a tree this repository ships.
5. **What blocks, on each tree.** The old workflow's checks, with one repeated run
   removed and the index failure made an error.
   - `cargo audit` blocks on vulnerabilities. It lists the unmaintained, unsound and
     notice advisories without blocking (cargo-audit 0.22.2, `src/config.rs:56-60`;
     the repository has no `audit.toml`).
   - The workflow's second, report-only `cargo audit --deny warnings` is gone. It
     printed the same list again and its exit status was discarded.
   - `cargo deny --all-features check` applies `deny.toml`. It blocks on
     vulnerabilities, a `notice` advisory on any crate, an `unmaintained` advisory on
     any crate of the tree, and an `unsound` advisory on a crate the workspace depends
     on directly. An `unsound` crate deeper in the tree is listed only by
     `cargo audit`. These scopes are cargo-deny 0.20.2's defaults
     (`src/advisories/cfg.rs:281-282`), which the daily run already applied;
     `deny.toml` now writes them out, so a tool upgrade cannot change them unseen.
   - A yanked crate blocks (`yanked = "deny"`). cargo-deny reads yanks from the cached
     crates.io index, and reports an index it cannot read as a warning,
     `index-failure`. The script passes `-D index-failure`, so that warning is an error
     and an unreadable index cannot let a yanked crate through. The override's path
     was run: `cargo deny check bans` exits 0 on this tree and 2 with
     `-D duplicate`, and both codes go through the same overriding sink
     (`src/diag/sink.rs`, 0.20.2).
6. **`supply-chain-audit.yml` keeps only its daily run and dispatch.** It runs the same
   script. Its pull-request and push runs would repeat `regression`'s work, which is the
   duplication ADR-0057 removed. Its checkout no longer persists the token.

## Consequences

- **The advisory database is fetched live on each run.** A new advisory, or an upstream
  yank (`deny.toml` has `yanked = "deny"`), turns every open pull request red, whatever
  its diff, until a fix or a reasoned `deny.toml` entry lands. The other option is a
  database pinned to a commit and moved by its own pull request: a pull request then
  goes red only from its own diff, and the daily run still alerts. That choice bears on
  the merge throughput the owner set, so it is his. This decision takes the live
  database, which is what the daily workflow has always used.
- **An `unmaintained` advisory blocks too.** cargo-deny blocks on it for any crate of
  the tree, transitive ones included. A new one on a transitive crate turns every open
  pull request red. The only ways out are an upgrade, often a major one, or an `ignore`
  entry in `deny.toml` with a reason. Before #78, the transitive `instant`
  (unmaintained) needed such an entry. The unsound `lru` and `cxx` were transitive
  too, so the scope skipped them: their entries raised `advisory-not-detected` and
  were dropped (b80388ec). The `cxx` entry came back in 0ec7d74f as a record of
  `lbug`'s exact pin, while `cxx` was still transitive, and left with 1.0.205. A
  pinned database would also confine this to the pull request that moves it.
- **A RustSec database, GitHub or crates.io outage turns `regression` red.** It is not
  retried beyond the tools' own fetch.
- **Linux x86_64 only.** The script refuses any other system before it fetches anything.
  `regression` runs on `ubuntu-latest`. A local run on macOS stops at that check.
- **The binaries run with the job's token.** `regression`'s checkout keeps the read-only
  `contents` token in `.git/config`, as every stage's checkout does. That is unchanged
  and named in #625's audit notes.
- **`regression` grows by about 14 seconds.** Measured on the hosted `regression` of
  #628 (run 50243836890, root tree only): from 07:46:15 to 07:46:29.9 for the
  download, the fixture and both tools. The fuzz tree adds one more pair of calls.

## Pillars

- **Research:**
  - `scripts/tests/test_ci_stages.py` replaces the two tools with recorders inside fake
    release archives, served by a stub `curl` with a stub `uname`. It holds the script to
    its exact list of calls and makes each call on a tree fail once. The fakes answer
    the fixture as the real tools do: only from a whole tree (the vulnerable lock, and
    for cargo-deny a package manifest and a target), cargo-audit on stdout and
    cargo-deny on stderr. Each archive carries a second file at the other tool's place,
    which only a whole-archive extraction would install. A tool that is silent, warns or
    crashes on the fixture must stop the run. A changed archive, a broken pins file or
    another system must stop it before anything runs. Every tracked lock must be
    checked, and no root lock stops the run. The scratch directory must be made under
    `TMPDIR` and removed. The `regression` trace includes the call.
  - A guard test now requires every `scripts/tests/test_*.py` to run in a stage.
  - 30 mutants of the new script, the shared fetch, the stage and the workflow were
    replayed on the final code: 30 killed, none surviving.
  - The real tools, at the pinned versions, were run on this workstation (cargo-audit
    0.22.2 and cargo-deny 0.20.2, built by `cargo install`) with the script's flags:
    both trees exit 0.
  - The hosted `regression` of #628 ran the pinned Linux archives on the root tree:
    they matched their pins, both reported RUSTSEC-2021-0003 in the fixture, the tree
    passed (`advisories ok, bans ok, licenses ok, sources ok`) and the index loaded.
- **SSDLC (STRIDE):**
  - **Tampering:** the binaries are held to SHA-256 over HTTPS-only redirects.
  - **Denial of service:** a live database or an outage can turn every pull request
    red. This is named above and put to the owner.
  - **Information disclosure:** the fetch uses no token, and the job holds a read-only
    `contents` token.
  - **Spoofing, repudiation and elevation of privilege:** nothing new. No secret is read
    and no write permission is added.
- **Operations:** not applicable. No runtime component or data changes.

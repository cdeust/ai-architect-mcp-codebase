#!/usr/bin/env bash
# cargo audit and cargo deny, from release binaries pinned by SHA-256 (ADR-0058).
#
# The `regression` stage runs this on every pull request, so a known-vulnerable,
# yanked, unlicensed or unknown-source dependency stops the merge, including a
# low-risk Dependabot update of Cargo.lock that merges without a review.
# supply-chain-audit.yml runs it daily, since an advisory lands against code that
# has not changed. The advisory database is fetched live on each run.
set -euo pipefail

here="$(dirname "${BASH_SOURCE[0]}")"
pins="$here/supply-chain-tools.json"
fixture="$here/tests/fixtures/supply_chain"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"

# The advisory the fixture tree carries: smallvec 1.6.0, buffer overflow in
# `SmallVec::insert_many`, fixed in 1.6.1.
FIXTURE_ADVISORY=RUSTSEC-2021-0003

# `install_tool <name> <dir>`: the pinned release archive of <name>, checked,
# then its one binary moved to <dir>/bin/<name>.
install_tool() {
  local name="$1" dir="$2" url expected member
  url="$(pinned_value "$pins" "$name" url)"
  expected="$(pinned_value "$pins" "$name" sha256)"
  member="$(pinned_value "$pins" "$name" member)"
  pinned_fetch "$url" "$expected" "$dir/$name.tar.gz"
  tar -xzf "$dir/$name.tar.gz" -C "$dir" "$member"
  mv "$dir/$member" "$dir/bin/$name"
}

# `expect_advisory <tool> <command...>`: the command must fail and name
# FIXTURE_ADVISORY. A tool that exits 0 on the fixture, or fails for another
# reason, proves nothing when it then passes this repository.
expect_advisory() {
  local tool="$1" output status=0
  shift
  output="$("$@" 2>&1)" || status=$?
  if [[ "$status" -eq 0 || "$output" != *"$FIXTURE_ADVISORY"* ]]; then
    printf '%s\n' "$output" >&2
    echo "$tool did not report $FIXTURE_ADVISORY in the fixture tree (exit $status)" >&2
    return 1
  fi
}

main() {
  # The pins name Linux x86_64 binaries, the system of the Pipeline's runners.
  local system
  system="$(uname -s) $(uname -m)"
  if [[ "$system" != "Linux x86_64" ]]; then
    echo "cargo-audit and cargo-deny are pinned for Linux x86_64 only, not $system" >&2
    return 1
  fi

  local scratch
  scratch="$(mktemp -d "${TMPDIR:-/tmp}/supply-chain.XXXXXX")"
  # shellcheck disable=SC2064 # expand now: `scratch` is local to main.
  trap "rm -rf '$scratch'" EXIT
  mkdir "$scratch/bin" "$scratch/fixture" "$scratch/fixture/src"

  # cargo-deny reads yanks from the crates.io index under CARGO_HOME, and a
  # cached index entry is read as it is: `cargo metadata` does not revalidate
  # it, nor does `cargo deny fetch index`. `regression` restores
  # ~/.cargo/registry/index from its cache, so a crate yanked since that cache
  # was saved would pass. Every tool therefore runs with a CARGO_HOME of its
  # own, whose index is fetched in this run; `-D index-failure` below makes an
  # entry it cannot fetch an error. The crate archives and their sources are
  # the job's own, linked rather than downloaded again: they are checked
  # against the checksums of Cargo.lock, and a yank does not change them.
  # `rm -rf` removes the links, not what they point to.
  local home="${CARGO_HOME:-$HOME/.cargo}"
  # A relative symlink target would be read from the scratch registry, not here.
  [[ "$home" == /* ]] || home="$PWD/$home"
  mkdir -p "$home/registry/cache" "$home/registry/src" "$scratch/cargo-home/registry"
  ln -s "$home/registry/cache" "$scratch/cargo-home/registry/cache"
  ln -s "$home/registry/src" "$scratch/cargo-home/registry/src"
  export CARGO_HOME="$scratch/cargo-home"

  install_tool cargo-audit "$scratch"
  install_tool cargo-deny "$scratch"

  cp "$fixture/manifest.toml" "$scratch/fixture/Cargo.toml"
  cp "$fixture/vulnerable.lock" "$scratch/fixture/Cargo.lock"
  : >"$scratch/fixture/src/lib.rs"
  # cargo-deny is the first to ask for the advisories. It judges no change here,
  # so when nobody answers it the job starts again (scripts/ci_silence.py). Not
  # so cargo-audit, which has one message for a server that it did not reach and
  # for one that refused it (0.22.2, measured on 24 December 2026), nor the
  # calls below, which judge the locks of the commit: those wait for a person.
  expect_advisory cargo-deny python3 -I "$pinned_scripts/ci_start.py" "$pinned_scripts/ci_silence.py" \
    "$scratch/bin/cargo-deny" --manifest-path "$scratch/fixture/Cargo.toml" check advisories
  expect_advisory cargo-audit "$scratch/bin/cargo-audit" audit \
    --file "$scratch/fixture/Cargo.lock"

  # Every committed Cargo.lock is a tree of its own: the root workspace, and
  # fuzz/, which is its own workspace. `_is_low_risk` lets a Dependabot update
  # of a Cargo.lock in any directory merge without a review, so each of them
  # is checked here, read from Git so that a new one cannot be left out.
  # From the top level, whatever directory the script is started from: the
  # root lock is found there, and `--config` below names its deny.toml.
  local top lock root=false
  local -a locks=()
  top="$(git rev-parse --show-toplevel)"
  cd "$top"
  # A scratch file preserves both the NUL delimiters and Git's exit status.
  git ls-files -z -- Cargo.lock '*/Cargo.lock' >"$scratch/locks" || return "$?"
  # Read whole before any tool runs, so no tool can consume the list.
  while IFS= read -r -d '' lock; do
    locks+=("$lock")
    if [[ "$lock" == Cargo.lock ]]; then root=true; fi
  done <"$scratch/locks"
  if [[ "$root" != true ]]; then
    echo "no committed Cargo.lock at the repository root" >&2
    return 1
  fi
  # cargo-deny also reads license exceptions from these files, looking from
  # each manifest's directory up to the working directory. Here at the top
  # level, one would apply to every tree, the shipped one included, without
  # any change to deny.toml; a tree's own exceptions go beside its manifest.
  local exceptions
  for exceptions in deny.exceptions.toml .deny.exceptions.toml .cargo/deny.exceptions.toml; do
    if [[ -e "$exceptions" ]]; then
      echo "$exceptions would apply to every tree: put exceptions beside the manifest they serve" >&2
      return 1
    fi
  done
  for lock in "${locks[@]}"; do
    # cargo audit blocks on vulnerabilities only, and lists the unmaintained,
    # unsound and notice advisories without blocking (cargo-audit 0.22.2
    # src/config.rs:56-60; this repository has no audit.toml). That list is
    # the one report of an unsound crate deeper than a direct dependency.
    "$scratch/bin/cargo-audit" audit --file "$lock"
    # Licenses, bans, sources and advisories, by the root deny.toml, on the
    # committed lock as it is (`--locked`). `--workspace` takes every member of
    # the workspace as a root: without it, cargo-deny checks only the crates
    # the root package reaches, and the other members' dependencies go
    # unchecked. `--config` keeps one policy for every tree: a deny.toml beside
    # another manifest would otherwise replace it. A tree's own license
    # exceptions live in its deny.exceptions.toml (fuzz/), so they never apply
    # to the shipped tree. An index entry that cannot be fetched, or a cached
    # one that cannot be loaded, would leave a yanked crate unchecked with only
    # a warning; `-D` makes each an error. `--locked` also means a change to
    # the root crate's dependencies must refresh fuzz/Cargo.lock, which
    # resolves them too: `cargo update --manifest-path fuzz/Cargo.toml --workspace`.
    "$scratch/bin/cargo-deny" --manifest-path "$(dirname "$lock")/Cargo.toml" \
      --locked --all-features --workspace --config deny.toml \
      check -D index-failure -D index-cache-load-failure
  done
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

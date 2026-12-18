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
  # A template, so the directory is under TMPDIR on Linux and macOS alike.
  scratch="$(mktemp -d "${TMPDIR:-/tmp}/supply-chain.XXXXXX")"
  # shellcheck disable=SC2064 # expand now: `scratch` is local to main.
  trap "rm -rf '$scratch'" EXIT
  mkdir "$scratch/bin" "$scratch/fixture" "$scratch/fixture/src"
  install_tool cargo-audit "$scratch"
  install_tool cargo-deny "$scratch"

  cp "$fixture/manifest.toml" "$scratch/fixture/Cargo.toml"
  cp "$fixture/vulnerable.lock" "$scratch/fixture/Cargo.lock"
  : >"$scratch/fixture/src/lib.rs"
  expect_advisory cargo-audit "$scratch/bin/cargo-audit" audit \
    --file "$scratch/fixture/Cargo.lock"
  expect_advisory cargo-deny "$scratch/bin/cargo-deny" \
    --manifest-path "$scratch/fixture/Cargo.toml" check advisories

  # Every committed Cargo.lock is a tree of its own: the root workspace, and
  # fuzz/, which is its own workspace. `_is_low_risk` lets a Dependabot update
  # of a Cargo.lock in any directory merge without a review, so each of them
  # is checked here, read from Git so that a new one cannot be left out.
  local listed lock root=false
  local -a locks=()
  listed="$(git ls-files -- Cargo.lock '*/Cargo.lock')"
  # Read whole before any tool runs, so no tool can consume the list.
  while IFS= read -r lock; do
    locks+=("$lock")
    if [[ "$lock" == Cargo.lock ]]; then root=true; fi
  done <<<"$listed"
  if [[ "$root" != true ]]; then
    echo "no committed Cargo.lock at the repository root" >&2
    return 1
  fi
  for lock in "${locks[@]}"; do
    # cargo audit blocks on vulnerabilities only, and lists the unmaintained,
    # unsound and notice advisories without blocking (cargo-audit 0.22.2
    # src/config.rs:56-60; this repository has no audit.toml). That list is
    # the one report of an unsound crate deeper than a direct dependency.
    "$scratch/bin/cargo-audit" audit --file "$lock"
    # Licenses, bans, sources and advisories, by deny.toml, on the committed
    # lock as it is (`--locked`). A crates.io index that cannot be read would
    # leave a yanked crate unchecked with only a warning; `-D index-failure`
    # makes it an error.
    "$scratch/bin/cargo-deny" --manifest-path "$(dirname "$lock")/Cargo.toml" \
      --locked --all-features check -D index-failure
  done
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

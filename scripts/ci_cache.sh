#!/usr/bin/env bash
# What the build cache of a job of the Pipeline holds (.github/workflows/build-cache.yml, ADR-0061).
#
#   ci_cache.sh JOB    on a machine that restored nothing, leaves in target/ and ~/.cargo what that job compiles or
#                      downloads of other people's crates
#
# The commands are those of the job itself, so that what is cached is what it reads. The workspace's own output changes
# with each commit and is taken out.
set -euo pipefail

# cargo-deny reads the sources of every tree that has a Cargo.lock (run-supply-chain-audit.sh). After a silence the job
# starts again (scripts/ci_silence.py).
fetch_every_lock() {
  local lock
  while IFS= read -r lock; do
    python3 -I scripts/ci_start.py scripts/ci_silence.py \
      cargo fetch --locked --manifest-path "$(dirname "$lock")/Cargo.toml"
  done
}

main() {
  case "${1:-}" in
    unit-build)
      bash scripts/ci_unit.sh build
      cargo clean --workspace
      rm -rf target/ci-unit target/*.profraw
      ;;
    regression)
      local locks
      locks="$(git ls-files -- Cargo.lock '*/Cargo.lock')"
      fetch_every_lock <<< "$locks"
      ;;
    e2e)
      bash scripts/ci_e2e.sh compile
      cargo clean --workspace --release
      ;;
    *) echo "usage: ci_cache.sh unit-build | regression | e2e" >&2; return 2 ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

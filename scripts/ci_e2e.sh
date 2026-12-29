#!/usr/bin/env bash
# The `e2e` stage of ci.json: one release build, then everything that reads it.
#
#   ci_e2e.sh            the stage
#   ci_e2e.sh compile    only what the stage compiles, for the build cache (ci_cache.sh)
#
# Clippy and the doctests run on the release profile after the build, so they
# reuse what it compiled. The smokes and the Codex validators ran before only in
# ci.yml, which did not gate the merge (ADR-0057).
set -euo pipefail

readonly BINARY=target/release/ai-architect-mcp-codebase
# How a command that only asks a service for something is started: after a silence the job starts again
# (scripts/ci_silence.py, ADR-0061). A command that builds or tests the change is not started so.
readonly ASKS=(python3 -I scripts/ci_start.py scripts/ci_silence.py)
# shellcheck source=scripts/lib/pinned-corpora.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/pinned-corpora.sh"

build() {
  # zstd-sys (tantivy) and lbug both carry a zstd and rust-lld refused the
  # duplicate symbols (run 26411205432), so zstd-sys links the system libzstd.
  # Every Linux build uses this variable and this apt list: scripts/ci_unit.sh,
  # scripts/ci_environment.sh, fuzz.yml, release.yml.
  # lbug comes as its published library. PR #473 compiled it from source, 20 of
  # the 22 minutes of a Linux release build, because the library of lbug 0.21.2
  # crashed under the libstdc++ of Ubuntu 26.04. That of 0.24.0 does not (ADR-0061).
  export ZSTD_SYS_USE_PKG_CONFIG=1
  # One command, as in scripts/ci_unit.sh.
  "${ASKS[@]}" sudo sh -c \
    'apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config'
  # What the build would download, apart from it: a build that fails is the failure of the change.
  "${ASKS[@]}" cargo fetch --locked
  cargo build --release --locked --bin ai-architect-mcp-codebase
  # Apart from the server, whose features stay those of its own build.
  cargo build --release --locked -p bench-end-result --bin bench_end_result
}

# The shipped commands, started from the binary just built: the MCP handshake
# and health_check through the core profile, from both host manifests.
smokes() {
  python3 scripts/smoke_binary.py "$BINARY"
  PATH="$PWD/target/release:$PATH" python3 scripts/smoke_portable_hosts.py
  CLAUDE_PLUGIN_ROOT="$PWD" python3 scripts/smoke_claude_plugin.py
  python3 scripts/smoke_mcpb.py
  python3 scripts/check_index_cost.py "$BINARY"
}

# The answers of the binary just built, scored against the hand labels of
# benches/corpora. Below 0.85 for the whole or 0.75 for a language, or with a
# corpus that could not be measured, the stage fails (ADR-0066, point 8).
accuracy() {
  pinned_corpora
  cargo run --release --locked -p bench-end-result --bin bench_end_result -- --all --binary "$BINARY"
}

# Validators fetched from immutable commits and held to their SHA-256; PyYAML
# is the validator's only external import and is exact-version pinned.
codex_validators() {
  # When the index does not answer, pip says so in its log alone, and here that no version matches.
  "${ASKS[@]}" sh -c 'log="$(mktemp)"; python3 -m pip install --disable-pip-version-check --log "$log" PyYAML==6.0.3'\
' || { grep "Could not fetch URL" "$log" >&2; exit 1; }'
  bash scripts/run-codex-validators.sh \
    plugins/ai-architect-mcp-codebase \
    plugins/ai-architect-mcp-codebase/skills/understand-codebase \
    plugins/ai-architect-mcp-codebase/skills/impact-analysis \
    plugins/ai-architect-mcp-codebase/skills/validate-change-plan
}

lints_and_doctests() {
  cargo clippy --release --locked --workspace --all-targets -- -D warnings
  # Doctests link the release library built above; none exist today, and one
  # added later runs here (llvm-cov in `unit` does not run doctests).
  cargo test --release --locked --doc
}

main() {
  case "${1:-}" in
    '')
      build
      smokes
      accuracy
      codex_validators
      lints_and_doctests
      ;;
    compile)
      build
      lints_and_doctests
      ;;
    *) echo "usage: ci_e2e.sh [compile]" >&2; return 2 ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

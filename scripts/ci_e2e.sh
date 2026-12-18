#!/usr/bin/env bash
# The `e2e` stage of ci.json: one release build, then everything that reads it.
# Clippy runs on the release profile after the build, so it reuses the lbug C++
# library the build compiled instead of compiling it a second time (cargo keys a
# build script's output by profile, not by check or build mode). The smokes and
# the Codex validators ran before only in ci.yml, which did not gate the merge
# (ADR-0057).
set -euo pipefail

readonly BINARY=target/release/ai-architect-mcp-codebase

build() {
  # lbug is built from source on Linux. The crates.io prebuilt liblbug.a was
  # compiled against an older libstdc++; once ubuntu-latest moved to 26.04 (GCC
  # 15 libstdc++, 2026-10-25) the lib tests died with SIGSEGV after
  # graph_store::read_only_tests on every run (runs 40977146156, 41179897129),
  # the signature of lbug 0.17.1 on 26.04 in rysweet/Simard#3171 (std::vformat
  # in Database::initBufferManager, libstdc++ std::format ABI), and
  # LBUG_LOCALIZE_BUNDLED_SYMBOLS=1 on the prebuilt did not change it (#473 run
  # 41623081637). Building from source compiles lbug with the runner's own
  # compiler and libstdc++. zstd-sys (tantivy) and lbug both carry a zstd and
  # rust-lld refused the duplicate symbols (run 26411205432), so zstd-sys links
  # the system libzstd. Every Linux build path uses these two variables and this
  # apt list: ci.json `unit`, scripts/ci_environment.sh, fuzz.yml, release.yml.
  export LBUG_BUILD_FROM_SOURCE=1 ZSTD_SYS_USE_PKG_CONFIG=1
  sudo apt-get update -qq
  sudo apt-get install -y --no-install-recommends libzstd-dev pkg-config cmake
  cargo build --release --locked --bin ai-architect-mcp-codebase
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

# Validators fetched from immutable commits and held to their SHA-256; PyYAML
# is the validator's only external import and is exact-version pinned.
codex_validators() {
  python3 -m pip install --disable-pip-version-check PyYAML==6.0.3
  bash scripts/run-codex-validators.sh \
    plugins/ai-architect-mcp-codebase \
    plugins/ai-architect-mcp-codebase/skills/understand-codebase \
    plugins/ai-architect-mcp-codebase/skills/impact-analysis \
    plugins/ai-architect-mcp-codebase/skills/validate-change-plan
}

main() {
  build
  smokes
  codex_validators
  cargo clippy --release --locked --workspace --all-targets -- -D warnings
  # Doctests link the release library built above; none exist today, and one
  # added later runs here (llvm-cov in `unit` does not run doctests).
  cargo test --release --locked --doc
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

#!/usr/bin/env bash
# The `unit` stage of ci.json: every test of the workspace under coverage, then the numbers of the documents against the run.
#
#   ci_unit.sh          everything in one job, or the report alone when CI_UNIT_PARTS names the shards' results
#   ci_unit.sh build    compile once; writes $OUT/tests.tar.zst and, for the workflow's matrix, the list of shards
#   ci_unit.sh run N    the tests of shard N, on another runner; writes $OUT/parts/N.tar.zst
#
# The suite is divided by its size (scripts/unit_shards.py), so this stage takes about as long whatever it becomes. The
# programs keep the paths they were built at: `env!` and the coverage map hold them.
set -euo pipefail

readonly OUT=target/ci-unit PLAN=target/ci-unit/plan.json
export PATH="$PWD/target/ci-tools/bin:$PATH"
# How a command that only asks a service for something is started: after a silence the job starts again
# (scripts/ci_silence.py, ADR-0061). A command that builds or tests the change is not started so.
readonly ASKS=(python3 -I scripts/ci_start.py scripts/ci_silence.py)
# shellcheck source=scripts/lib/pinned-corpora.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/pinned-corpora.sh"
# Neither debug information nor incremental state is read here; both are most of what a build writes.
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0

tools() {
  # zstd-sys (tantivy) and lbug both carry a zstd, and rust-lld refused the duplicate symbols (run 26411205432), so
  # zstd-sys links the system's. Every Linux build uses this variable and this list of packages.
  export ZSTD_SYS_USE_PKG_CONFIG=1
  # One command: `update` ends well when no server answered it, and then `install` fails for want of its lists.
  # source: https://github.com/Debian/apt, doc/apt-get.8.xml, `--error-on`: "even a transient one"
  "${ASKS[@]}" sudo sh -c \
    'apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config'
  "${ASKS[@]}" cargo install cargo-llvm-cov --locked --version '^0.8' --root target/ci-tools
  # What the build would download, apart from it: a build that fails is the failure of the change.
  "${ASKS[@]}" cargo fetch --locked
}

# Coverage writes one profile for each process, next to the programs. $1 is what writes them, and a profile's name
# starts with it: the process number and the program are the same on two runners as soon as their numbers meet, and
# `report` would then unpack one profile over the other. cargo-llvm-cov reads the name and merges every *.profraw of
# target/ (cargo-llvm-cov 0.8.7, src/main.rs `LLVM_PROFILE_FILE_NAME`, src/report.rs `merge_profraw`).
coverage() {
  export LLVM_PROFILE_FILE_NAME="$1-%p-%m.profraw"
  "${ASKS[@]}" rustup component add llvm-tools-preview
  local variables
  variables="$(cargo llvm-cov show-env --sh)"
  eval "$variables"
}

build() {
  tools
  coverage all
  cargo llvm-cov clean --workspace --locked
  mkdir -p "$OUT/parts"
  cargo test --workspace --locked --no-run --message-format=json-render-diagnostics > "$OUT/build.json"
  python3 scripts/unit_shards.py plan "$OUT/build.json" "$PLAN"
}

pack() {
  python3 scripts/unit_shards.py files "$PLAN" > "$OUT/files"
  tar --zstd -cf "$OUT/tests.tar.zst" "$PLAN" target/ci-tools/bin -T "$OUT/files"
  python3 -I -c 'import json, sys
shards = json.load(open(sys.argv[1]))["shards"]
print("shards=" + json.dumps(list(range(1, len(shards) + 1))))' \
    "$PLAN" >> "$GITHUB_OUTPUT"
}

# A failed shard still packs what it ran, for the log; its exit code is the tests'.
run() {
  tar --zstd -xf "$OUT/tests.tar.zst"
  coverage "shard-$1"
  pinned_corpora
  mkdir -p "$OUT/parts"
  local code=0
  python3 scripts/unit_shards.py run "$PLAN" "$1" 2>&1 | tee "$OUT/parts/$1.log" || code=$?
  find target -maxdepth 1 -name '*.profraw' -print0 \
    | tar --zstd -cf "$OUT/parts/$1.tar.zst" --null -T - "$OUT/parts/$1.log"
  return "$code"
}

unpack() {
  local part
  tar --zstd -xf "$OUT/tests.tar.zst"
  for part in "$CI_UNIT_PARTS"/*.tar.zst; do
    tar --zstd -xf "$part"
  done
}

report() {
  python3 scripts/unit_shards.py check "$PLAN" "$OUT"/parts/*.log
  cat "$OUT"/parts/*.log > test-output.log
  cargo llvm-cov report --cobertura --output-path coverage.xml
  cargo llvm-cov report --json --output-path coverage.json
  python3 scripts/check_doc_claims.py --test-log test-output.log --coverage-json coverage.json
}

main() {
  case "${1:-}" in
    build) build; pack ;;
    run) run "$2" ;;
    '')
      if [ -n "${CI_UNIT_PARTS:-}" ]; then
        unpack
        coverage report
      else
        build
        pinned_corpora
        python3 scripts/unit_shards.py run "$PLAN" all 2>&1 | tee "$OUT/parts/all.log"
      fi
      report
      ;;
    *) echo "usage: ci_unit.sh [build | run N]" >&2; return 2 ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

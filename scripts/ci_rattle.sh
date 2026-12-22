#!/usr/bin/env bash
# Proves the programs of rattle/ again and compares what they print with the
# tables the server reads (ADR-0059). The `regression` stage runs this.
#
# A table is accepted only when its program's theorem is proved in this run and
# the program prints the committed file byte for byte. The checker is then made
# to refuse a program that lets a blocking finding pass: a checker that accepts
# it would prove nothing here.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
pins="$here/rattle-tools.json"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"

# `<program> <table>`: what each proved program prints, and where the server
# keeps it.
TABLES=("verify_verdict src/simplification/verify_verdict.tsv")

# `install_toolchain <dir>`: Bazel at <dir>/bazel, and Rattle's sources with
# their compiler where rattle/MODULE.bazel looks for them.
install_toolchain() {
  local dir="$1" upstream="$1/build/rattle-upstream" url expected source commit
  url="$(pinned_value "$pins" bazel url)"
  expected="$(pinned_value "$pins" bazel sha256)"
  pinned_fetch "$url" "$expected" "$dir/bazel"
  chmod +x "$dir/bazel"

  source="$(pinned_value "$pins" rattle source)"
  commit="$(pinned_value "$pins" rattle commit)"
  git init --quiet "$upstream"
  # The commit is a digest of the whole tree: git refuses other content.
  git -C "$upstream" fetch --quiet --depth 1 "$source" "$commit"
  git -C "$upstream" checkout --quiet --detach "$commit"

  url="$(pinned_value "$pins" rattle url)"
  expected="$(pinned_value "$pins" rattle sha256)"
  pinned_fetch "$url" "$expected" "$dir/rattle.zst"
  mkdir -p "$upstream/rattle/build"
  zstd --quiet -d "$dir/rattle.zst" -o "$upstream/rattle/build/rattle"
  chmod +x "$upstream/rattle/build/rattle"
}

prove() {
  "$scratch/bazel" --output_user_root="$scratch/bazel-root" build \
    --noshow_progress --sandbox_default_allow_network=false "$@"
}

# `compare_table <program> <table>`: what the proved program prints is the
# committed table.
compare_table() {
  "bazel-bin/$1/$1" >"$scratch/$1.printed"
  if ! cmp "$scratch/$1.printed" "$root/$2"; then
    echo "$2 is not what rattle/$1 prints: commit its output" >&2
    return 1
  fi
}

# `refuse_a_blocking_finding_let_through`: the same program with its first
# verdict weakened must fail on its theorem, and on nothing else.
refuse_a_blocking_finding_let_through() {
  local program=verify_verdict/src/main.rt output status=0
  sed -i 's/return Verdict::Block;/return Verdict::SimplifyRecommended;/' "$program"
  if cmp --quiet "$program" "$root/rattle/$program"; then
    echo "$program has no 'return Verdict::Block;' to weaken" >&2
    return 1
  fi
  output="$(prove //verify_verdict 2>&1)" || status=$?
  if [[ "$status" -eq 0 || "$output" != *"Checking the theorem of //verify_verdict:verify_verdict failed"* ]]; then
    printf '%s\n' "$output" >&2
    echo "Rattle did not refuse a program that lets a blocking finding pass (exit $status)" >&2
    return 1
  fi
}

main() {
  local system table
  system="$(uname -s) $(uname -m)"
  if [[ "$system" != "Linux x86_64" ]]; then
    echo "Rattle proves programs for Linux x86_64 only, not $system" >&2
    return 1
  fi
  root="$(dirname "$here")"
  scratch="$(mktemp -d "${TMPDIR:-/tmp}/rattle.XXXXXX")"
  # Bazel leaves its server running and its outputs read-only.
  # shellcheck disable=SC2064 # expand now: the paths do not change.
  trap "(cd '$scratch/rattle' && '$scratch/bazel' --output_user_root='$scratch/bazel-root' shutdown) || true; cd /; chmod -R u+w '$scratch'; rm -rf '$scratch'" EXIT
  install_toolchain "$scratch"
  # A copy, since the last check rewrites a program.
  cp -R "$root/rattle" "$scratch/rattle"
  cd "$scratch/rattle"
  prove //...
  for table in "${TABLES[@]}"; do
    # shellcheck disable=SC2086 # two words: the program and its table.
    compare_table $table
  done
  refuse_a_blocking_finding_let_through
  echo "rattle: ${#TABLES[@]} decision table(s) proved and compared, the weakened program refused"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

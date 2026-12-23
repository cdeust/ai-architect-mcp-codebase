#!/usr/bin/env bash
# Proves the program of rattle/ again and compares what it prints with the
# table the server reads (ADR-0059). The `regression` stage runs this.
#
# The table is accepted only when the theorem is proved in this run and the
# program prints the committed file byte for byte. The checker is then made to
# refuse a weakened program: a checker that accepts it would prove nothing here.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
pins="$here/rattle-tools.json"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"

# The proved program, the committed file it prints, and the change that makes it
# wrong: a blocking finding no longer blocks.
PROGRAM=verify_verdict
TABLE=src/simplification/verify_verdict.tsv
RULE='return Verdict::Block;'
WEAKENED='return Verdict::SimplifyRecommended;'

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

# `prove <targets>`: with the modules of rattle/MODULE.bazel.lock and no others.
prove() {
  "$scratch/bazel" --output_user_root="$scratch/bazel-root" build \
    --noshow_progress --sandbox_default_allow_network=false --lockfile_mode=error "$@"
}

# `compare_table`: what the proved program prints is the committed table.
compare_table() {
  "bazel-bin/$PROGRAM/$PROGRAM" >"$scratch/printed"
  if ! cmp "$scratch/printed" "$root/$TABLE"; then
    echo "$TABLE is not what rattle/$PROGRAM prints: commit its output" >&2
    return 1
  fi
}

# `refuse_the_weakened_program`: it must fail on its theorem, and on nothing
# else.
refuse_the_weakened_program() {
  local source="$PROGRAM/src/main.rt" output status=0
  sed "s/$RULE/$WEAKENED/" "$root/rattle/$source" >"$source"
  if cmp -s "$source" "$root/rattle/$source"; then
    echo "$source has no '$RULE' to weaken" >&2
    return 1
  fi
  output="$(prove "//$PROGRAM" 2>&1)" || status=$?
  if [[ "$status" -eq 0 || "$output" != *"Checking the theorem of //$PROGRAM:$PROGRAM failed"* ]]; then
    printf '%s\n' "$output" >&2
    echo "Rattle did not refuse the weakened $PROGRAM (exit $status)" >&2
    return 1
  fi
}

main() {
  local system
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
  compare_table
  refuse_the_weakened_program
  echo "rattle: $PROGRAM proved, its table compared, the weakened program refused"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

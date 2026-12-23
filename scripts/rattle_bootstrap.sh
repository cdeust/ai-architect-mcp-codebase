#!/usr/bin/env bash
# One leg of Rattle's own bootstrap.sh, in the same order, with a stamp after
# each stage: a hosted job is stopped at 6 hours and the whole bootstrap takes
# longer, so the next leg continues from the stamps. Stage 1 also continues
# from its own folder (reference/stage0/README.md, WORK).
#
#   rattle_bootstrap.sh <Rattle checkout>
#
# Exit 0: build/rattle is there, and the last two stages built the same bytes.
# source: bootstrap.sh at the commit of rattle-tools.json.
set -euo pipefail
cd "$1/rattle"

# The stages below are those of this bootstrap.sh. Another one may build
# otherwise: stop here, not after hours of it.
# source: sha256sum rattle/bootstrap.sh at 3237c1496bb7566637d2bacf51c67d8c984d4e56.
COPIED=82bbbe8df00de2a233756fd8ff82f5ec02373d0a414b0c2dbfbabb9efe449046
found="$(sha256sum bootstrap.sh | cut -d' ' -f1)"
if [[ "$found" != "$COPIED" ]]; then
  echo "bootstrap.sh of this commit is $found, not the one copied here: bring its stages into rattle_bootstrap.sh, then its digest" >&2
  exit 1
fi

mkdir -p build/stamps
export ANTT_CACHE_DIR=$PWD/build/stage1/antt-cache

once() { # once NAME COMMAND...
  if [ -e "build/stamps/$1" ]; then
    echo "$1: kept"
    return
  fi
  local began=$SECONDS
  "${@:2}"
  touch "build/stamps/$1"
  echo "$1: $((SECONDS - began)) s" | tee -a build/times
}
fresh() { rm -rf "build/$1" && mkdir -p "build/$1"; }

# shellcheck source=/dev/null
source bootstrap/steps.sh # sets `image`, among others
: "${image:?}"

stage0() { build_antt && generate_sources && bootstrap/mounts/generate.sh; }
stage1() { mkdir -p build/stage1 && compile_with_antt build/stage1/bootstrap; }
stage2() { fresh stage2 && compile_with_prover build/stage1/bootstrap build/stage2; }
stage2_link() { build_image && link build/stage1/bootstrap build/stage2 rattle --image "$image"; }
stage3() {
  fresh stage3
  optimize build/stage2/rattle build/stage3
  link build/stage2/rattle build/stage3 rattle --image "$image"
}
last() { # last STAGE: the compiler built by the stage before it
  local previous="build/stage$(($1 - 1))/rattle"
  fresh "stage$1"
  optimize "$previous" "build/stage$1" -O3 --profile compiler/cli/rattle/profile.txt
  link "$previous" "build/stage$1" rattle --image "$image"
}
finish() {
  diff --recursive --brief build/stage4 build/stage5
  install build/stage5/rattle build/rattle
}

once stage0 stage0
once stage1 stage1
once stage2 stage2
once stage2-link stage2_link
once stage3 stage3
once stage4 last 4
once stage5 last 5
once equal finish

#!/usr/bin/env bash
# One leg of Rattle's bootstrap.sh, resumable: the same stages in the same order, a stamp after each. Stage 1
# continues from its own folder (reference/stage0/README.md, WORK). Exit 0: build/rattle is there. 75: time is up.
set -euo pipefail
cd "$1/rattle"
mkdir -p build/stamps
export ANTT_CACHE_DIR=$PWD/build/stage1/antt-cache
once() { # once NAME COMMAND...
  if [ -e "build/stamps/$1" ]; then echo "$1: kept"; return; fi
  local began=$SECONDS
  echo "$1: begins $(date -u +%T)"
  "${@:2}"
  touch "build/stamps/$1"
  echo "$1: done in $((SECONDS - began)) s" | tee -a build/times
}
fresh() { rm -rf "build/$1"; mkdir -p "build/$1"; }
# shellcheck source=/dev/null
source bootstrap/steps.sh # sets image, among others
: "${image:?}"
stage0() { build_antt; generate_sources; bootstrap/mounts/generate.sh; }
stage1() { mkdir -p build/stage1; compile_with_antt build/stage1/bootstrap; }
stage2() { fresh stage2; compile_with_prover build/stage1/bootstrap build/stage2; }
stage2_link() { build_image; link build/stage1/bootstrap build/stage2 rattle --image "$image"; }
stage3() { fresh stage3; optimize build/stage2/rattle build/stage3; link build/stage2/rattle build/stage3 rattle --image "$image"; }
last() {
  fresh "stage$1"
  optimize "build/stage$(($1 - 1))/rattle" "build/stage$1" -O3 --profile compiler/cli/rattle/profile.txt
  link "build/stage$(($1 - 1))/rattle" "build/stage$1" rattle --image "$image"
}
finish() { diff --recursive --brief build/stage4 build/stage5; install build/stage5/rattle build/rattle; }
once stage0 stage0
once stage1 stage1
once stage2 stage2
once stage2-link stage2_link
once stage3 stage3
once stage4 last 4
once stage5 last 5
once equal finish
cat build/times
sha256sum build/rattle

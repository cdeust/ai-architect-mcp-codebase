#!/usr/bin/env bash
# Proves the programs of rattle/ again and compares what they print with the
# tables that the server reads, src/decisions/*.tsv, and with those that the
# scripts of the CI read, scripts/decisions/*.tsv (ADR-0059, ADR-0062,
# ADR-0064). The `regression` stage runs this.
#
# A table is accepted only when the theorems are proved in this run and the
# program of its name prints the committed file byte for byte. The loops that the
# server compiles have to be the proved text. The checker is then made to refuse
# each weakened set of sources, rattle/weakened/*.patch: a checker that accepts
# one would prove nothing here.
#
# What is proved is what git holds of these files at the commit, never a file
# beside it. proof_record.py writes it to a folder of its own, names it, and asks
# GitHub whether main has proved the very same: then it isn't proved again. The
# step gives the commit in its output `commit`, for the job of the verdict.
#
# Each Python here is started with -I: without it the working directory, or the
# folder of the program, comes before the standard library, and a file named
# hashlib.py in a pull request would name its files as main names others.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"

# `output <name> <value>`: what the step of a workflow gives to the ones after it.
output() {
  [[ -z "${GITHUB_OUTPUT:-}" ]] || echo "$1=$2" >>"$GITHUB_OUTPUT"
}

# `install_toolchain`: Bazel, and Rattle's sources with their compiler where
# rattle/MODULE.bazel looks for them.
install_toolchain() {
  local upstream="$scratch/build/rattle-upstream" pins="$scratch/scripts/rattle-tools.json"
  local url expected source commit
  url="$(pinned_value "$pins" bazel url)"
  expected="$(pinned_value "$pins" bazel sha256)"
  pinned_fetch "$url" "$expected" "$scratch/bazel"
  chmod +x "$scratch/bazel"

  source="$(pinned_value "$pins" rattle source)"
  commit="$(pinned_value "$pins" rattle commit)"
  git init --quiet "$upstream"
  # The commit is a digest of the whole tree: git refuses other content.
  git -C "$upstream" fetch --quiet --depth 1 "$source" "$commit"
  git -C "$upstream" checkout --quiet --detach "$commit"

  url="$(pinned_value "$pins" rattle url)"
  expected="$(pinned_value "$pins" rattle sha256)"
  pinned_fetch "$url" "$expected" "$scratch/rattle.zst"
  mkdir -p "$upstream/rattle/build"
  zstd --quiet -d "$scratch/rattle.zst" -o "$upstream/rattle/build/rattle"
  chmod +x "$upstream/rattle/build/rattle"
}

# `prove <arguments>`: with the modules of rattle/MODULE.bazel.lock and no others.
prove() {
  "$scratch/bazel" --output_user_root="$scratch/bazel-root" build \
    --noshow_progress --sandbox_default_allow_network=false --lockfile_mode=error "$@"
}

# `compare_tables`: what each proved program prints is the one committed table of
# its name, and there is no table that no program prints.
compare_tables() {
  local source table name programs tables
  programs="$(for source in */src/main.rt; do echo "${source%%/*}"; done | sort)"
  tables="$(for table in "$scratch"/{src,scripts}/decisions/*.tsv; do basename "$table" .tsv; done | sort)"
  if [[ "$programs" != "$tables" ]]; then
    printf 'The programs of rattle/ are\n%s\nand the tables of src/decisions/ and scripts/decisions/ are\n%s\n' \
      "$programs" "$tables" >&2
    return 1
  fi
  for table in "$scratch"/{src,scripts}/decisions/*.tsv; do
    name="$(basename "$table" .tsv)"
    "bazel-bin/$name/$name" >"$scratch/printed"
    if ! cmp "$scratch/printed" "$table"; then
      echo "${table#"$scratch"/} is not what rattle/$name prints: commit its output" >&2
      return 1
    fi
  done
}

# `refuse <patch>`: the sources with this change fail, each crate that the patch
# names on its theorem or its contracts, and at the file that the patch names.
refuse() {
  local patch="$1" output status=0 names file crate
  names="$(sed -n 's/^Refused: //p' "$patch")"
  if [[ -z "$names" ]]; then
    echo "$patch doesn't say which files are to be refused" >&2
    return 1
  fi
  patch --silent --strip=1 --fuzz=0 <"$patch"
  output="$(prove --keep_going //... 2>&1)" || status=$?
  patch --silent --strip=1 --fuzz=0 --reverse <"$patch"
  for file in $names; do
    crate="${file%%/*}"
    if [[ "$status" -eq 0 || "$output" != *"--> $file:"* ||
      ! "$output" =~ Checking\ the\ (theorem|contracts)\ of\ //$crate:$crate\ failed ]]; then
      printf '%s\n' "$output" >&2
      echo "Rattle did not refuse $file as $patch weakens it (exit $status)" >&2
      return 1
    fi
  done
}

# `clean_up`: Bazel leaves its server running and its outputs read-only.
clean_up() {
  cd /
  if [[ -x "$scratch/bazel" ]]; then
    (cd "$scratch/rattle" && "$scratch/bazel" --output_user_root="$scratch/bazel-root" shutdown) || true
  fi
  chmod -R u+w "$scratch"
  rm -rf "$scratch"
}

# `prove_all`: in the folder that proof_record.py wrote, since the weakened sets
# rewrite it.
prove_all() {
  local patch
  install_toolchain
  cd "$scratch/rattle"
  time prove //...
  compare_tables
  for patch in weakened/*.patch; do
    time refuse "$patch"
  done
}

main() {
  local system record commit said=needed
  # No record speaks for the server's copies, so this comes first.
  python3 -I "$here/proved_sources.py" --check
  scratch="$(mktemp -d "${TMPDIR:-/tmp}/rattle.XXXXXX")"
  trap clean_up EXIT
  record="$(python3 -I "$here/proof_record.py" export "$scratch")"
  if [[ -n "${GITHUB_REPOSITORY:-}" ]]; then
    said="$(python3 -I "$here/proof_record.py" ask "$record")"
  fi
  if [[ "$said" == "done" ]]; then
    echo "rattle: a run of main has proved these very files ($record)"
  else
    system="$(uname -s) $(uname -m)"
    if [[ "$system" != "Linux x86_64" ]]; then
      echo "Rattle proves programs for Linux x86_64 only, not $system" >&2
      return 1
    fi
    prove_all
    output record "$record"
    echo "rattle: every program proved, every table compared, every weakened set refused"
  fi
  commit="$(git -C "$here" rev-parse HEAD)"
  output commit "$commit"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

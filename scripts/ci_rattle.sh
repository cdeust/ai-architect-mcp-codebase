#!/usr/bin/env bash
# Proves the programs of rattle/ again and compares what they print with the
# tables that the server reads, src/decisions/*.tsv, and with those that the
# scripts of the CI read, scripts/decisions/*.tsv (ADR-0059, ADR-0062,
# ADR-0064). The job of .github/workflows/rattle-proof.yml runs this.
#
# A table is accepted only when the theorems are proved in this run and the
# program of its name prints the committed file byte for byte. The checker is then
# made to refuse each weakened set of sources, rattle/weakened/*.patch: a checker
# that accepts one would prove nothing here.
#
# What is proved is what git holds of these files at the commit, never a file
# beside it. proof_inputs.py writes it to a folder of its own. It refuses what
# could turn a proof off, a program that claims more than to print its table, and
# a weakened set that changes more than sources.
#
# This builds and runs programs of the commit under judgement, so it is given no
# token, asks GitHub nothing and hands nothing on: its caller learns whether it
# succeeded, and no more.
#
# Each Python here is started with -I: without it the working directory, or the
# folder of the program, comes before the standard library, and a file named
# hashlib.py in a pull request would name its files as main names others.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"
# After a silence of what a command asks, the job starts again (scripts/ci_silence.py).
asks=(python3 -I "$here/ci_start.py" "$here/ci_silence.py")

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
  "${asks[@]}" git -C "$upstream" fetch --quiet --depth 1 "$source" "$commit"
  git -C "$upstream" checkout --quiet --detach "$commit"

  url="$(pinned_value "$pins" rattle url)"
  expected="$(pinned_value "$pins" rattle sha256)"
  pinned_fetch "$url" "$expected" "$scratch/rattle.zst"
  mkdir -p "$upstream/rattle/build"
  zstd --quiet -d "$scratch/rattle.zst" -o "$upstream/rattle/build/rattle"
  chmod +x "$upstream/rattle/build/rattle"
}

# `bazel <arguments>`: with the options written here, and those of no other file.
# `through`, when a caller sets it, is the program that starts it.
bazel() {
  "${through[@]}" "$scratch/bazel" \
    --nosystem_rc --nohome_rc --noworkspace_rc --output_user_root="$scratch/bazel-root" "$@"
}

# `prove <arguments>`: with the modules of rattle/MODULE.bazel.lock and no others.
prove() {
  bazel build \
    --noshow_progress --sandbox_default_allow_network=false --lockfile_mode=error "$@"
}

# `download`: the modules, with a command that reads no source and proves nothing.
# What a proof writes can hold any text, so none is started this way.
# source: https://bazel.build/reference/command-line-reference#build-flag--build;
# with Bazel 9.3.1 it left the same repositories as whole proofs (24 December 2026)
download() {
  local through=("${asks[@]}")
  prove --nobuild //...
}

# `compare_tables`: what each proved program prints is the one committed table of
# its name, and there is no table that no program prints. A program runs only once
# its claim is proved, which proof_inputs.py holds: it writes its table on the
# standard output, and makes no other call to the system.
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
    env -i "bazel-bin/$name/$name" >"$scratch/printed"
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
  # The program that said to proof_inputs.py what this patch changes.
  git apply "$patch"
  output="$(prove --keep_going //... 2>&1)" || status=$?
  git apply --reverse "$patch"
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
    (cd "$scratch/rattle" && bazel shutdown) || true
  fi
  chmod -R u+w "$scratch"
  rm -rf "$scratch"
}

main() {
  local system manifest patch
  system="$(uname -s) $(uname -m)"
  if [[ "$system" != "Linux x86_64" ]]; then
    echo "Rattle proves programs for Linux x86_64 only, not $system" >&2
    return 1
  fi
  scratch="$(mktemp -d "${TMPDIR:-/tmp}/rattle.XXXXXX")"
  trap clean_up EXIT
  # The digest of what is proved. The record of a proof of main is about the same bytes (scripts/proof_record.py).
  manifest="$(python3 -I "$here/proof_inputs.py" "$(dirname "$here")" "$scratch")"
  install_toolchain
  # The weakened sets rewrite this folder.
  cd "$scratch/rattle"
  download
  time prove //...
  compare_tables
  for patch in weakened/*.patch; do
    time refuse "$patch"
  done
  echo "rattle: every program proved, every table compared, every weakened set refused"
  echo "rattle: the manifest of these files is sha256:$manifest"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

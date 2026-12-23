#!/usr/bin/env bash
# Proves the programs of rattle/ again and compares what they print with the
# tables the server reads, src/decisions/*.tsv (ADR-0059, ADR-0062). The
# `regression` stage runs this.
#
# A table is accepted only when the theorems are proved in this run and the
# program of its name prints the committed file byte for byte. The loops that the
# server compiles have to be the proved text. The checker is then made to refuse
# each weakened set of sources, rattle/weakened/*.patch: a checker that accepts
# one would prove nothing here.
#
# Nothing but the files that `digest_inputs` reads can change that answer. A
# green run on main leaves a record under their digest, and a run that finds one
# doesn't prove them again.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
pins="$here/rattle-tools.json"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"

# `digest_inputs`: one SHA-256 of all that the answer of this script depends on,
# with the name and the size of each file.
digest_inputs() {
  python3 - "$root" <<'PY'
import hashlib
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
found = [*(root / "rattle").rglob("*"), *(root / "src/decisions").glob("*.tsv")]
found += [root / "scripts" / name for name in ("ci_rattle.sh", "lib/pinned-fetch.sh", "rattle-tools.json")]
digest = hashlib.sha256()
for name, path in sorted((path.relative_to(root).as_posix(), path) for path in found):
    # Bazel leaves links to its outputs in a developer's rattle/.
    if path.is_file() and not path.is_symlink():
        body = path.read_bytes()
        digest.update(f"{name}\0{len(body)}\0".encode() + body)
print(digest.hexdigest())
PY
}

# `is_recorded <record>`: whether a run on main has left it. A pull request can
# leave an artifact of the same name, so that the run counts and not the name. It
# is one of this repository's main, and not of a fork that has a main as well; and
# not one of a pull request from main, which runs what the other branch holds.
is_recorded() {
  local record="$1" api run runs event
  [[ -n "${GITHUB_REPOSITORY:-}" ]] || return 1
  api="repos/$GITHUB_REPOSITORY/actions"
  if ! runs="$(gh api "$api/artifacts?name=$record" --jq '.artifacts[]
      | select(.expired == false) | .workflow_run
      | select(.head_branch == "main" and .head_repository_id == .repository_id) | .id')"; then
    echo "rattle: GitHub doesn't say whether $record is there, so everything is proved" >&2
    return 1
  fi
  for run in $runs; do
    event="$(gh api "$api/runs/$run" --jq .event)" || continue
    case "$event" in push | workflow_run) return 0 ;; esac
  done
  return 1
}

# `leave_record <record>`: what the workflow uploads if this run is on main.
leave_record() {
  [[ -n "${GITHUB_OUTPUT:-}" ]] || return 0
  echo "$1: proved at ${GITHUB_SHA:-an unknown commit}" >"$RUNNER_TEMP/record.txt"
  echo "record=$1" >>"$GITHUB_OUTPUT"
}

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

# `prove <arguments>`: with the modules of rattle/MODULE.bazel.lock and no others.
prove() {
  "$scratch/bazel" --output_user_root="$scratch/bazel-root" build \
    --noshow_progress --sandbox_default_allow_network=false --lockfile_mode=error "$@"
}

# `compare_tables`: what each proved program prints is the committed table of its
# name, and there is no table that no program prints.
compare_tables() {
  local source table name programs tables
  programs="$(for source in */src/main.rt; do echo "${source%%/*}"; done | sort)"
  tables="$(for table in "$root"/src/decisions/*.tsv; do basename "$table" .tsv; done | sort)"
  if [[ "$programs" != "$tables" ]]; then
    printf 'The programs of rattle/ are\n%s\nand the tables of src/decisions/ are\n%s\n' \
      "$programs" "$tables" >&2
    return 1
  fi
  for name in $programs; do
    "bazel-bin/$name/$name" >"$scratch/printed"
    if ! cmp "$scratch/printed" "$root/src/decisions/$name.tsv"; then
      echo "src/decisions/$name.tsv is not what rattle/$name prints: commit its output" >&2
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

# `prove_all`: in a copy of rattle/, since the weakened sets rewrite it.
prove_all() {
  local patch
  scratch="$(mktemp -d "${TMPDIR:-/tmp}/rattle.XXXXXX")"
  # Bazel leaves its server running and its outputs read-only.
  # shellcheck disable=SC2064 # expand now: the paths do not change.
  trap "(cd '$scratch/rattle' && '$scratch/bazel' --output_user_root='$scratch/bazel-root' shutdown) || true; cd /; chmod -R u+w '$scratch'; rm -rf '$scratch'" EXIT
  install_toolchain "$scratch"
  cp -R "$root/rattle" "$scratch/rattle"
  cd "$scratch/rattle"
  time prove //...
  compare_tables
  for patch in weakened/*.patch; do
    time refuse "$patch"
  done
}

main() {
  local system record
  root="$(dirname "$here")"
  # No record speaks for the server's copies, so this comes first.
  python3 "$here/proved_sources.py" --check
  record="rattle-proof-$(digest_inputs)"
  if is_recorded "$record"; then
    echo "rattle: a run on main has proved these very files ($record)"
    return 0
  fi
  system="$(uname -s) $(uname -m)"
  if [[ "$system" != "Linux x86_64" ]]; then
    echo "Rattle proves programs for Linux x86_64 only, not $system" >&2
    return 1
  fi
  prove_all
  leave_record "$record"
  echo "rattle: every program proved, every table compared, every weakened set refused"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

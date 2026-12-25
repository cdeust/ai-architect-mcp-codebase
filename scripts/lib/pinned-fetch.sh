# shellcheck shell=bash
# The one way a CI script fetches something it then runs: a URL and its SHA-256,
# read from a pins file kept beside the script, fetched over HTTPS only, and
# compared before anything reads the body. Python is started with -I, so that no
# file of the working directory stands for one of its modules. Sourced by
# run-codex-validators.sh, run-supply-chain-audit.sh and the scripts of Rattle.
# When nobody answers curl the job starts again (scripts/ci_silence.py); a body
# that is not the pinned one is for a person to look at.

pinned_scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# `pinned_value <pins.json> <name> <field>`: one field of a pins file. A missing
# file, a missing entry or a value that is not a non-empty string stops the
# caller. Assign it to a variable before use: a failing command substitution
# inside an argument list does not stop a script under `set -e`.
pinned_value() {
  python3 -I -c '
import json, sys
value = json.load(open(sys.argv[1]))[sys.argv[2]][sys.argv[3]]
if not isinstance(value, str) or not value:
    sys.exit(f"{sys.argv[1]}: {sys.argv[2]}.{sys.argv[3]} must be a non-empty string")
print(value)
' "$1" "$2" "$3"
}

# `pinned_fetch <url> <sha256> <output>`: the body at <url> written to <output>,
# or exit 1 when its SHA-256 is not <sha256>. Redirects must stay on HTTPS.
pinned_fetch() {
  local url="$1" expected="$2" output="$3" actual
  python3 -I "$pinned_scripts/ci_start.py" "$pinned_scripts/ci_silence.py" \
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --tlsv1.2 --retry 3 --output "$output" "$url"
  actual="$(python3 -I -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$output")"
  if [[ "$actual" != "$expected" ]]; then
    echo "pinned body changed: $url has SHA-256 $actual, expected $expected" >&2
    exit 1
  fi
}

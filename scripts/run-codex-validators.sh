#!/usr/bin/env bash
# Run the Codex plugin + skill validators from immutable OpenAI source commits.
set -euo pipefail

if [[ $# -lt 2 ]]; then
  echo "usage: run-codex-validators.sh <plugin-root> <skill> [skill...]" >&2
  exit 2
fi

plugin_root="$1"
shift
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

# The pins live beside this script in codex-validators.json:
#   plugin validator: openai/codex, Apache-2.0.
#   skill validator: openai/skills system skill snapshot, Apache-2.0.
# Each URL is content-addressed by the most recent commit that changed the
# validator when this gate was introduced (verified 2026-08-03), and each body
# is held to its SHA-256 (measured 2026-12-18, identical through the contents
# API and raw.githubusercontent.com). The fetch needs no GitHub token, so the
# Pipeline's e2e job runs it as is; a body that differs is not executed. The
# files are fetched, not vendored: the plugin ships this whole repository
# (marketplace source "./"), so a vendored copy would redistribute them.
pins="$(dirname "${BASH_SOURCE[0]}")/codex-validators.json"

# `pin <name> <field>`: one field of codex-validators.json; a missing file, a
# missing entry or a value that is not a non-empty string stops the script.
pin() {
  python3 -c '
import json, sys
value = json.load(open(sys.argv[1]))[sys.argv[2]][sys.argv[3]]
if not isinstance(value, str) or not value:
    sys.exit(f"{sys.argv[1]}: {sys.argv[2]}.{sys.argv[3]} must be a non-empty string")
print(value)
' "$pins" "$1" "$2"
}

fetch() {
  local name="$1" output="$2" url expected actual
  url="$(pin "$name" url)"
  expected="$(pin "$name" sha256)"
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --tlsv1.2 --retry 3 --output "$output" "$url"
  actual="$(python3 -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$output")"
  if [[ "$actual" != "$expected" ]]; then
    echo "validator body changed: $url has SHA-256 $actual, expected $expected" >&2
    exit 1
  fi
}

fetch plugin "$scratch/validate_plugin.py"
fetch skill "$scratch/quick_validate.py"

python3 "$scratch/validate_plugin.py" "$plugin_root"
for skill in "$@"; do
  python3 "$scratch/quick_validate.py" "$skill"
done

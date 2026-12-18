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

# plugin validator: openai/codex, Apache-2.0.
# skill validator: openai/skills system skill snapshot.
# Each URL is content-addressed by the most recent commit that changed the
# validator when this gate was introduced (verified 2026-08-03), and each body
# is held to its SHA-256 (measured 2026-12-18, identical through the contents
# API and raw.githubusercontent.com). The fetch needs no GitHub token, so the
# Pipeline's e2e job runs it as is; a body that differs is not executed.
plugin_url="https://raw.githubusercontent.com/openai/codex/2c351cb8646054427e0ea81a484233114b1234f7/codex-rs/skills/src/assets/samples/plugin-creator/scripts/validate_plugin.py"
plugin_sha256="ebda00d55d7518b127f675f062fb5c6e7a1ffdc0a99df1a55ac594400d7d3228"
skill_url="https://raw.githubusercontent.com/openai/skills/e8acbcb5f86cef1e04b96eed7557148b719c5f6b/skills/.system/skill-creator/scripts/quick_validate.py"
skill_sha256="6cc9dc3199c935916cf6f73fcbbbb0e3bb1b58c8f5109fefa499978908164f51"

fetch() {
  local url="$1" expected="$2" output="$3" actual
  curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
    --retry 3 --output "$output" "$url"
  actual="$(python3 -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$output")"
  if [[ "$actual" != "$expected" ]]; then
    echo "validator body changed: $url has SHA-256 $actual, expected $expected" >&2
    exit 1
  fi
}

fetch "$plugin_url" "$plugin_sha256" "$scratch/validate_plugin.py"
fetch "$skill_url" "$skill_sha256" "$scratch/quick_validate.py"

python3 "$scratch/validate_plugin.py" "$plugin_root"
for skill in "$@"; do
  python3 "$scratch/quick_validate.py" "$skill"
done

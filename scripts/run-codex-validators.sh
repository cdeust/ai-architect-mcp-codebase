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
here="$(dirname "${BASH_SOURCE[0]}")"
pins="$here/codex-validators.json"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"

fetch() {
  local name="$1" output="$2" url expected
  url="$(pinned_value "$pins" "$name" url)"
  expected="$(pinned_value "$pins" "$name" sha256)"
  pinned_fetch "$url" "$expected" "$output"
}

fetch plugin "$scratch/validate_plugin.py"
fetch skill "$scratch/quick_validate.py"

python3 "$scratch/validate_plugin.py" "$plugin_root"
for skill in "$@"; do
  python3 "$scratch/quick_validate.py" "$skill"
done

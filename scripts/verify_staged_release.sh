#!/usr/bin/env bash
# Verifies every asset of a draft release before release.yml publishes it: its checksum, its provenance, and that the
# release has these assets and no other.
#
# The job `verify_staged_assets` starts it at the top of the checkout, with TAG, REPOSITORY (owner/name) and GH_TOKEN.
# The job that publishes takes from GITHUB_OUTPUT the checksums and the digest of the inventory, to hold the public
# release against them. When GitHub does not answer, the log says so to the person who starts the job again (ADR-0061,
# point 8).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
asks=(python3 -I "$here/ci_start.py" "$here/ci_silence.py")
TARBALLS=(ai-architect-mcp-codebase-{macos-aarch64,linux-x86_64,linux-aarch64,windows-x86_64}.tar.gz)
OTHERS=(ai-architect-mcp-codebase.mcpb ai-architect-mcp-codebase.cdx.json mcp-contract.json)

# `published <asset>...`: the files that stand for each asset on the release.
published() {
  local asset
  for asset in "$@"; do
    printf '%s\n' "$asset" "$asset.sha256" "$asset.sigstore.json"
  done
}

download() {
  local name patterns=()
  while read -r name; do patterns+=(--pattern "$name"); done < <(published "$@")
  "${asks[@]}" gh release download "$TAG" --repo "$REPOSITORY" "${patterns[@]}"
}

# This workflow built the asset, from this tag. It judges what came, so its failure is never called a silence.
attested() {
  gh attestation verify "$1" --repo "$REPOSITORY" \
    --signer-workflow "$REPOSITORY/.github/workflows/release.yml" \
    --source-ref "refs/tags/$TAG" \
    --bundle "$1.sigstore.json"
}

# Downloads and verifies each asset into the working directory.
verify_assets() {
  local asset
  for asset in "${TARBALLS[@]}"; do
    download "$asset"
    sha256sum --check "$asset.sha256"
    attested "$asset"
  done
  download "${OTHERS[@]}"
  for asset in "${OTHERS[@]}"; do sha256sum --check "$asset.sha256"; done
  for asset in "${OTHERS[@]}"; do attested "$asset"; done
}

main() {
  local expected actual checksums inventory_sha
  bash "$here/check_release_tag.sh"
  mkdir -p release-assets
  cd release-assets
  verify_assets
  expected=$(published "${TARBALLS[@]}" "${OTHERS[@]}" | sort)
  actual=$("${asks[@]}" gh release view "$TAG" --repo "$REPOSITORY" --json assets --jq '.assets[].name' | sort)
  test "$actual" = "$expected"
  checksums=$(python3 -I -c 'import glob,json; print(json.dumps({line.split()[1].lstrip("*"): line.split()[0] for path in glob.glob("*.sha256") for line in open(path)}))')
  echo "checksums=$checksums" >> "$GITHUB_OUTPUT"
  inventory_sha=$(printf '%s\n' "$expected" | sha256sum | awk '{print $1}')
  echo "inventory_sha=$inventory_sha" >> "$GITHUB_OUTPUT"
}

main

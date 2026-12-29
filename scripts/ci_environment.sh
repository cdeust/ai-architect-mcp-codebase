#!/usr/bin/env bash
# Bare-runner environment probe. Sources: windows-build.yml at f3b51d3
# (OpenSSL import-library names/search paths), scripts/ci_e2e.sh (Linux zstd).
set -euo pipefail

# How a command that only asks a service for something is started: after a silence the job starts again
# (scripts/ci_silence.py, ADR-0061). A command that builds or tests the change is not started so.
readonly ASKS=(python3 -I scripts/ci_start.py scripts/ci_silence.py)

prepare_windows_openssl() {
  local shim="$1" directory native_path
  shift
  mkdir -p "$shim"
  for directory in "$@"; do
    if [ -f "$directory/libssl.lib" ] && [ -f "$directory/libcrypto.lib" ]; then
      cp "$directory/libssl.lib" "$shim/ssl.lib"
      cp "$directory/libcrypto.lib" "$shim/crypto.lib"
      cp "$directory/libssl.lib" "$shim/libssl.lib"
      cp "$directory/libcrypto.lib" "$shim/libcrypto.lib"
      native_path="$(cygpath -w "$shim")"
      export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-L native=$native_path"
      printf 'OpenSSL import libraries from: %s\n' "$directory"
      return 0
    fi
  done
  echo '::error::no libssl.lib/libcrypto.lib found in the runner locations' >&2
  return 1
}

checkout_compiler_sources() {
  # JHipster marks *.ts and *.java as text without specifying eol. Native
  # CRLF shifts compiler byte ranges even with autocrlf off. Explicit eol
  # attributes (e.g. *.cmd) still win. https://git-scm.com/docs/gitattributes
  git -C "$1" -c core.eol=lf -c core.autocrlf=false -c core.longpaths=true checkout -q --detach "$2"
}

# This is test data, not another installed runner dependency. Fetch only the
# pinned public checkout and do not execute JHipster or its build tooling.
probe_windows_compiler_http() {
  local binary="$1" work="$2" checkout
  local readonly_sha=cd6f935f6733d51b7051d1f50d418263ebc0dcd2
  checkout="$(mktemp -d "$work/jhipster.XXXXXX")"
  GIT_TERMINAL_PROMPT=0 git -C "$checkout" init -q
  GIT_TERMINAL_PROMPT=0 "${ASKS[@]}" git -C "$checkout" -c credential.helper= fetch -q --no-tags --depth=1 \
    https://github.com/jhipster/jhipster-sample-app.git "$readonly_sha"
  checkout_compiler_sources "$checkout" "$readonly_sha"
  python3 scripts/smoke_jhipster_http.py --require-windows "$binary" "$checkout" \
    scripts/fixtures/jhipster-http "$work"
}

main() {
  : "${CI_OS:?CI_OS is unset}" "${CI_WORK:?CI_WORK is unset}"
  case "$CI_OS" in
    # zstd-sys links the system libzstd so its copy does not collide with
    # lbug's. The ubuntu-latest image (26.04) ships pkg-config but no
    # libzstd-dev, so the probe installs the build deps itself: the one
    # exception to the bare-runner rule (pipeline.yml decision 6). The apt list
    # is the one every other Linux build path uses (ci_unit.sh, ci_e2e.sh,
    # fuzz.yml, release.yml), kept identical on purpose.
    # source: actions/runner-images images/ubuntu/Ubuntu2604-Readme.md
    linux)
      # One command, as in scripts/ci_unit.sh.
      "${ASKS[@]}" sudo sh -c \
        'apt-get update -qq && apt-get install -y --no-install-recommends libzstd-dev pkg-config'
      export ZSTD_SYS_USE_PKG_CONFIG=1
      ;;
    macos) ;;
    windows)
      prepare_windows_openssl "$CI_WORK/openssl-shim" \
        '/c/Program Files/OpenSSL/lib/VC/x64/MD' \
        '/c/Program Files/OpenSSL/lib/VC' \
        '/c/Program Files/OpenSSL/lib' \
        '/c/vcpkg/installed/x64-windows/lib'
      ;;
    *) printf 'Unsupported CI_OS: %s\n' "$CI_OS" >&2; return 1 ;;
  esac
  # What the build would download, apart from it: a build that fails is the failure of the change.
  "${ASKS[@]}" cargo fetch --locked
  if [ "$CI_OS" = windows ]; then
    # Cover the path migration and artifact round-trip before fixing the
    # executable used by the three probes below.
    cargo test --release --locked --test repo_path_identity --test artifact_bootstrap
    cargo test --release --locked --lib repo_path_form
  fi
  cargo run --release --locked --bin ai-architect-mcp-codebase -- install --dry-run
  # Issue #449 on every OS of the matrix: the binary just built is started
  # (initialize, tools/list against the tree's catalog, health_check). On
  # Windows this is the check windows-build.yml ran on pull requests.
  local binary=target/release/ai-architect-mcp-codebase
  if [ "$CI_OS" = windows ]; then binary="$binary.exe"; fi
  python3 scripts/smoke_binary.py "$binary"
  if [ "$CI_OS" = windows ]; then
    # Keep both witnesses on the same binary as the ordinary smoke.
    python3 scripts/portable_warm_index.py \
      --binary "$binary" --scratch "$CI_WORK" --require-windows
    probe_windows_compiler_http "$binary" "$CI_WORK"
  fi
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi

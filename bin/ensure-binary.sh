#!/usr/bin/env bash
# Ensure the Claude plugin has the canonical ai-architect-mcp-codebase binary.
#
# Marketplace cache (CLAUDE_PLUGIN_ROOT set, unless an explicit source checkout
# is confirmed): download the release archive, verify its SHA-256 and bundled
# Sigstore provenance against the fixed
# producer/workflow identity, then install it atomically. Persist the verified
# digest and re-check it on every launch.
#
# Source checkout (no CLAUDE_PLUGIN_ROOT, or explicit opt-in plus .git): never
# substitute a release binary for local source. Rebuild when sources are newer
# than target/.
#
# Live-mount montage (marketplace cache whose installed binary is a symlink
# into a separately checked-out source tree, e.g. a dev-symlink montage):
# a marketplace cache has no .git of its own, so the plain opt-in above can
# never fire for it and the digest pin goes FATAL against a binary the
# developer intentionally rebuilt. Same explicit opt-in
# (AI_ARCHITECT_SOURCE_CHECKOUT=1) additionally accepts this shape when the
# installed binary resolves (following symlinks) to a path outside $ROOT that
# sits inside its own .git-bearing tree. See issue #206.

set -euo pipefail

EXPECTED_REPO="cdeust/ai-architect-mcp-codebase"
EXPECTED_REPOSITORY_URL="https://github.com/${EXPECTED_REPO}"
EXPECTED_SIGNER_WORKFLOW="${EXPECTED_REPO}/.github/workflows/release.yml"
# This is a release pin, not a floating minimum. The distribution identity gate
# requires it to match Cargo.toml and every public manifest before merge.
EXPECTED_VERSION="0.15.0"
EXPECTED_PLUGIN_MANIFEST_SHA256="42d91010725514efd78db6eebfbec9b4d72b76d757edf29de8f8e06a545756ba"
# The Cargo pin hashes the [package] table only (see cargo_package_table), never
# the dependency tables: those are what Dependabot rewrites, and in marketplace
# mode nothing builds from them - the binary is the attested release asset. The
# table still binds the package name, version and metadata to the reviewed
# release. scripts/bootstrap_pins.py defines the same bytes: both refuse a
# manifest holding a NUL byte or no [package] table, and agree on every other.
EXPECTED_CARGO_PACKAGE_SHA256="7f6c80a0b3a337054d1034db5ef3b550927bf349b2e96a023ae288f1bf064b9f"

ROOT="${CLAUDE_PLUGIN_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
BINARY_NAME="ai-architect-mcp-codebase"
case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) BINARY_NAME="$BINARY_NAME.exe" ;;
esac
BIN="$ROOT/target/release/$BINARY_NAME"
DIGEST_FILE="$BIN.sha256"
MANIFEST="$ROOT/Cargo.toml"
PLUGIN_MANIFEST="$ROOT/.claude-plugin/plugin.json"
SRC_DIR="$ROOT/src"
MODE="${1:-quiet}"

log() {
    if [ "$MODE" = "verbose" ]; then
        echo "ai-architect-mcp-codebase: $*" >&2
    fi
}

err() {
    echo "ai-architect-mcp-codebase: $*" >&2
}

fatal() {
    err "FATAL: $*"
    exit 1
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        fatal "neither sha256sum nor shasum is available"
    fi
}

# Pre: $MANIFEST exists.
# Post: prints the [package] table of $MANIFEST - from its header up to, not
# including, the next line that opens a table - one "\n"-terminated line each;
# exits nonzero when the manifest holds a NUL byte (BSD awk drops the rest of
# such a line, so the bytes after it would go unhashed) or no [package] table
# (an empty table would pin nothing). LC_ALL=C: in a UTF-8 locale BSD awk
# aborts on a byte that is not UTF-8, after printing the lines before it.
cargo_package_table() {
    [ "$(LC_ALL=C tr -d '\000' < "$MANIFEST" | wc -c)" -eq "$(wc -c < "$MANIFEST")" ] \
        || return 1
    LC_ALL=C awk '
        /^\[package\][ \t]*$/ { inside = 1 }
        inside && /^\[/ && !/^\[package\][ \t]*$/ { exit }
        inside { print }
        END { if (!inside) exit 3 }
    ' "$MANIFEST"
}

# Post: prints the SHA-256 of the [package] table of $MANIFEST; exits nonzero
# when cargo_package_table does (pipefail is set), so a caller must not compare
# a digest it did not get.
cargo_package_sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        cargo_package_table | sha256sum | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        cargo_package_table | shasum -a 256 | awk '{print $1}'
    else
        fatal "neither sha256sum nor shasum is available"
    fi
}

resolve_path() {
    # Portable symlink resolution (macOS ships BSD readlink without -f).
    # Follows relative and absolute link targets, bounded against loops,
    # then canonicalizes the final directory with `cd -P`.
    local target="$1" iterations=0 link dir base
    while [ -L "$target" ]; do
        iterations=$((iterations + 1))
        [ "$iterations" -le 40 ] || fatal "symlink resolution exceeded 40 hops at $target"
        link=$(readlink "$target")
        case "$link" in
            /*) target="$link" ;;
            *) target="$(dirname -- "$target")/$link" ;;
        esac
    done
    dir=$(cd -- "$(dirname -- "$target")" 2>/dev/null && pwd -P) || fatal "cannot resolve directory for $target"
    base=$(basename -- "$target")
    printf '%s/%s\n' "$dir" "$base"
}

find_git_root() {
    # Walk up from a resolved directory looking for a .git boundary.
    local dir="$1"
    while :; do
        [ -e "$dir/.git" ] && { printf '%s\n' "$dir"; return 0; }
        [ "$dir" = "/" ] && return 1
        dir=$(dirname -- "$dir")
    done
}

download() {
    local remaining
    remaining=$((DOWNLOAD_DEADLINE - $(date +%s)))
    [ "$remaining" -gt 0 ] || fatal "release download exceeded the 180-second global budget"
    # 5 s connect bound; abort a stalled transfer below 1 KiB/s for 30 s.
    # --retry-max-time shares the remaining global budget across retries.
    curl --fail --location --silent --show-error \
        --connect-timeout 5 --max-time "$remaining" --retry-max-time "$remaining" \
        --speed-limit 1024 --speed-time 30 --retry 2 --retry-connrefused \
        "$1" -o "$2"
}

verify_provenance() {
    local artifact=$1
    local bundle=$2
    local release_version=$3
    local -a gh_args=(
        attestation verify "$artifact"
        --repo "$EXPECTED_REPO"
        --signer-workflow "$EXPECTED_SIGNER_WORKFLOW"
        --source-ref "refs/tags/v$release_version"
        --bundle "$bundle"
    )
    # gh is a Go binary and ignores SIGALRM on macOS. When available, Perl
    # remains the parent, receives the alarm itself, then sends SIGTERM and
    # SIGKILL to gh. This is not the broken `alarm; exec gh` pattern: the alarm
    # never enters Go.
    # The 30 s bound is 6x the measured 5 s cold TUF-root lookup on 2026-08-04.
    # The trust-anchor argv exists in one place and is exercised on every host.
    if command -v perl >/dev/null 2>&1; then
        perl -e '
          use strict;
          use warnings;
          my $seconds = shift @ARGV;
          my $pid = fork();
          die "fork failed: $!\n" unless defined $pid;
          if ($pid == 0) { exec @ARGV; die "exec failed: $!\n"; }
          my $timed_out = 0;
          local $SIG{ALRM} = sub {
            $timed_out = 1;
            kill "TERM", $pid;
            select undef, undef, undef, 2;
            kill "KILL", $pid if kill 0, $pid;
          };
          alarm $seconds;
          while (waitpid($pid, 0) == -1) {
            next if $!{EINTR};
            die "waitpid failed: $!\n";
          }
          my $status = $?;
          alarm 0;
          exit(124) if $timed_out;
          exit(1) if $status == -1;
          exit(128 + ($status & 127)) if $status & 127;
          exit($status >> 8);
        ' 30 gh "${gh_args[@]}" >&2
    else
        err "WARNING: Perl unavailable; provenance verification has no local time bound"
        gh "${gh_args[@]}" >&2
    fi
}

[ -f "$MANIFEST" ] || fatal "Cargo.toml missing at $MANIFEST"
[ -f "$PLUGIN_MANIFEST" ] || fatal "plugin.json missing at $PLUGIN_MANIFEST"

marketplace_install="no"
if [ -n "${CLAUDE_PLUGIN_ROOT:-}" ]; then
    # This is a developer escape hatch, never a decision packaged metadata may
    # make: a marketplace cache has no .git, and every accepted bypass is
    # announced even when the launcher requested quiet mode.
    source_checkout_hatch="no"
    montage_note=""
    if [ "${AI_ARCHITECT_SOURCE_CHECKOUT:-0}" = "1" ]; then
        if [ -e "$ROOT/.git" ]; then
            source_checkout_hatch="yes"
        elif [ -L "$BIN" ]; then
            # Live-mount montage: the installed binary is a symlink into a
            # source tree checked out elsewhere. Accept only if the resolved
            # target lies OUTSIDE $ROOT (a real montage, not self-reference)
            # and inside its own .git-bearing tree (a real source checkout,
            # not an arbitrary file).
            resolved_bin="$(resolve_path "$BIN")"
            case "$resolved_bin" in
                "$ROOT"/*|"$ROOT") ;;
                *)
                    if git_root=$(find_git_root "$(dirname -- "$resolved_bin")"); then
                        source_checkout_hatch="yes"
                        montage_note="live-mounted dev symlink: $BIN -> $resolved_bin (source checkout at $git_root)"
                    fi
                    ;;
            esac
        fi
    fi
    if [ "$source_checkout_hatch" = "yes" ]; then
        err "bootstrap verification skipped (source-checkout mode)"
        if [ -n "$montage_note" ]; then
            err "$montage_note"
            [ -f "$resolved_bin" ] && [ -x "$resolved_bin" ] \
                || fatal "live-mounted dev binary is missing or not executable: $resolved_bin; build it in its source checkout"
            # Never compile from the marketplace cache, even in developer mode.
            exit 0
        fi
    else
        marketplace_install="yes"
    fi
fi

if [ "$marketplace_install" = "yes" ]; then
    [ "$(sha256_file "$PLUGIN_MANIFEST")" = "$EXPECTED_PLUGIN_MANIFEST_SHA256" ] \
        || fatal "plugin manifest does not match the reviewed release identity"
    cargo_package_digest=$(cargo_package_sha256) \
        || fatal "Cargo package table could not be extracted (NUL byte or no [package] table)"
    [ "$cargo_package_digest" = "$EXPECTED_CARGO_PACKAGE_SHA256" ] \
        || fatal "Cargo package table does not match the reviewed release identity"
    version="$EXPECTED_VERSION"

    # An obsolete or unreadable cache record falls through to the stricter
    # download path, which verifies SHA-256 and provenance again. A digest
    # mismatch at the current version remains fatal because that is tampering.
    if [ -x "$BIN" ] && [ -f "$DIGEST_FILE" ]; then
        cached_version=""
        expected=""
        cached_path=""
        extra=""
        if read -r cached_version expected cached_path extra < "$DIGEST_FILE" \
            && [ -n "$cached_version" ] \
            && [[ "$expected" =~ ^[0-9a-fA-F]{64}$ ]] \
            && [ -n "$cached_path" ] \
            && [ -z "$extra" ]; then
            if [ "$cached_version" = "$version" ]; then
                actual=$(sha256_file "$BIN")
                [ "$actual" = "$expected" ] \
                    || fatal "cached binary digest mismatch; reinstall the plugin"
                log "cached binary SHA-256 verified at $BIN"
                exit 0
            fi
            err "cached binary version mismatch; refreshing verified release"
        else
            err "cached binary metadata is invalid or obsolete; refreshing verified release"
        fi
        rm -f "$DIGEST_FILE"
    fi

    command -v curl >/dev/null 2>&1 || fatal "curl is required for marketplace installation"
    command -v gh >/dev/null 2>&1 \
        || fatal "GitHub CLI 2.68+ is required to verify release provenance: https://cli.github.com/"
    # Read the whole help text, then look for the flag. `gh ... --help | grep -q`
    # fails under pipefail whenever grep leaves at its first match while gh is
    # still writing: gh dies of SIGPIPE and the pipeline is non-zero although
    # the flag is there.
    # source: run 43277987083, install (macos-latest), 2026-11-12; measured the
    # same day with gh 2.89.0 on Linux: 22 of 1900 runs fail (gh 141, grep 0).
    gh_help=$(gh attestation verify --help 2>&1) || true
    case "$gh_help" in
        *--source-ref*) ;;
        *) fatal "GitHub CLI lacks 'gh attestation verify --source-ref'; upgrade to version 2.68 or newer" ;;
    esac

    case "$(uname -s)-$(uname -m)" in
        Darwin-arm64) release_target="macos-aarch64" ;;
        Linux-x86_64) release_target="linux-x86_64" ;;
        Linux-aarch64) release_target="linux-aarch64" ;;
        MINGW*-x86_64|MSYS*-x86_64|CYGWIN*-x86_64) release_target="windows-x86_64" ;;
        *)
            fatal "unsupported plugin platform $(uname -s)/$(uname -m); supported: macOS arm64, Linux x86_64, Linux aarch64, Windows x86_64 (Git Bash)"
            ;;
    esac

    asset="ai-architect-mcp-codebase-${release_target}.tar.gz"
    base="${EXPECTED_REPOSITORY_URL}/releases/download/v${version}"
    download_dir=$(mktemp -d)
    trap 'rm -rf "$download_dir"' EXIT
    DOWNLOAD_DEADLINE=$(($(date +%s) + 180))
    err "installing v${version} for ${release_target}"

    download "$base/$asset" "$download_dir/$asset" \
        || fatal "release asset unavailable: $base/$asset"
    download "$base/$asset.sha256" "$download_dir/$asset.sha256" \
        || fatal "release checksum unavailable"
    expected=$(awk '{print $1}' "$download_dir/$asset.sha256")
    actual=$(sha256_file "$download_dir/$asset")
    [ -n "$expected" ] && [ "$actual" = "$expected" ] \
        || fatal "release checksum verification failed"

    download "$base/$asset.sigstore.json" "$download_dir/$asset.sigstore.json" \
        || fatal "release provenance bundle unavailable"
    verify_provenance "$download_dir/$asset" "$download_dir/$asset.sigstore.json" "$version" \
        || fatal "release provenance verification failed or exceeded the 30-second budget"

    # Streaming the one expected member into a new regular file prevents tar
    # symlinks, hardlinks, devices, ownership and permission metadata from
    # reaching the plugin cache. mv publishes the verified binary atomically.
    staged_bin="$download_dir/ai-architect-mcp-codebase.verified"
    tar -xzOf "$download_dir/$asset" "$BINARY_NAME" > "$staged_bin" \
        || fatal "release archive does not contain the expected binary"
    [ -s "$staged_bin" ] || fatal "release binary is empty"
    chmod 0755 "$staged_bin"
    installed_digest=$(sha256_file "$staged_bin")
    mkdir -p "$(dirname "$BIN")"
    mv -f "$staged_bin" "$BIN"
    printf '%s  %s  %s\n' "$version" "$installed_digest" "$BIN" > "$DIGEST_FILE"
    err "release binary installed; SHA-256 and Sigstore provenance verified"
    exit 0
fi

# Source checkout: preserve the developer's source/binary freshness contract.
needs_build="no"
if [ ! -x "$BIN" ]; then
    needs_build="missing"
elif [ -d "$SRC_DIR" ]; then
    newer=$(find "$SRC_DIR" "$MANIFEST" "$ROOT/Cargo.lock" \
                -newer "$BIN" -print -quit 2>/dev/null || true)
    if [ -n "$newer" ] || [ "$ROOT/.cargo/config.toml" -nt "$BIN" ]; then
        needs_build="stale"
    fi
fi

if [ "$needs_build" = "no" ]; then
    log "source-checkout binary up-to-date at $BIN"
    exit 0
fi

command -v cargo >/dev/null 2>&1 \
    || fatal "cargo not found; install Rust from https://rustup.rs"
err "building from source (reason: $needs_build; first build can take several minutes)"
if [ "$(uname -s)" = "Linux" ]; then
    # Same linkage as .github/workflows/ci.yml: the crates.io prebuilt liblbug.a
    # SIGSEGVs under GCC 15's libstdc++ (Ubuntu 26.04, PR #473), so lbug is
    # compiled here; zstd-sys links the system libzstd so its copy does not
    # collide with lbug's. Needs cmake, pkg-config and libzstd-dev.
    export LBUG_BUILD_FROM_SOURCE=1 ZSTD_SYS_USE_PKG_CONFIG=1
fi
# Cargo discovers .cargo/config.toml from its working directory, not from
# --manifest-path. Build at our checkout root, never the project being indexed.
if (cd -- "$ROOT" && cargo build --release --quiet) >&2; then
    [ -x "$BIN" ] || fatal "cargo succeeded but $BIN is not executable"
    err "source build complete"
else
    fatal "cargo build failed; rerun without --quiet for full output (Linux needs cmake, pkg-config and libzstd-dev)"
fi

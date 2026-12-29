// cargo_targets — maps a Cargo project's COMPILED targets (issue #284, lot 3
// of tasks/plan-issues-282-283-284.md, part (a1)).
//
// Layer: indexer/persistence support, sibling of `coverage`. Answers one
// question the coverage sidecar could not ask before this module existed:
// "is this `.rs` file part of any Cargo target at all?" A Kani proof harness
// under `kani/`, a `fuzz/` directory excluded from the workspace, or a module
// gated behind a disabled `#[cfg(feature)]` all get parsed and indexed (the
// walker in `walk.rs` visits every `.rs` file, feature-blind) but rust-analyzer
// cannot resolve calls inside them — its crate graph only knows about compiled
// targets (measured: probe C in the plan, `tasks/plan-issues-282-283-284.md`
// §0.2 — no `publishDiagnostics` for a file outside the crate graph, and
// `textDocument/definition` answers `[]`). Today that shows up as an
// unexplained resolution gap; this module lets the coverage sidecar (and,
// downstream, `query_graph(graph="missed")` / `index_status`) say WHY.
//
// Source of truth: `cargo metadata --no-deps --offline --format-version 1`,
// which lists every compiled target's `src_path` for the workspace (or single
// crate) rooted at the given manifest. Precedent for shelling out to a fixed,
// argument-injection-safe command from this indexer: `git` in
// `src/git_diff/command.rs` (`git diff`) and `src/indexer/incremental/bootstrap.rs`
// (`git_output`, `git diff --name-status` / `git ls-files`). `--no-deps`
// excludes the resolved dependency graph (this module only cares about the
// analyzed crate's OWN targets); `--offline` forbids any network access, so a
// missing registry index can never turn an index run into a network call.
// source: `cargo-metadata(1)` output schema (`packages[].targets[].src_path`),
// verified against a live `cargo metadata --no-deps` run on this repo,
// 2026-09-09.
//
// `TargetMap::Unknown` is the deliberate default whenever the map cannot be
// trusted — no `Cargo.toml`, `cargo` missing from PATH, or `cargo metadata`
// exiting non-zero (this is exactly issue #282's "workspace failed to load"
// case: a crate nested under a parent `[workspace] members = []` makes
// `cargo metadata` fail with "current package believes it's in a workspace
// when it's not", per the plan's probe). `Unknown` NEVER attributes a file as
// outside a target — absence of the map is not evidence a file is uncompiled,
// it is evidence nothing was determined. This mirrors the coverage sidecar's
// own sparse-map honesty rule (`coverage.rs`'s module doc): silence is not a
// completeness claim.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

mod metadata;

pub(crate) use metadata::parse_metadata_json;
use metadata::run_cargo_metadata;

/// The coverage detail attached to every `OutsideBuildTargets` gap, shared so
/// the wording is identical on every write path (full index, incremental
/// overlay).
pub const OUTSIDE_TARGETS_DETAIL: &str = "not in any Cargo target (cargo metadata --no-deps); \
    declarations are indexed, calls cannot be resolved by the language server";

/// The compiled-target surface of a Cargo project, rooted at some directory.
///
/// `Known` is deliberately coarse-grained ("under a target's source
/// directory") rather than a precise `mod` tree, per the plan's documented
/// trade-off (`tasks/plan-issues-282-283-284.md` §3.2): it never flags a file
/// that IS compiled (a false "outside" would be worse than the gap this
/// module closes), at the cost of missing files that are compiled only behind
/// a disabled `#[cfg(feature)]` inside an otherwise-compiled directory (a
/// known, documented gap — see the boy-scout report).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetMap {
    /// Nothing could be determined: no `Cargo.toml` at the queried root,
    /// `cargo` not on PATH, or `cargo metadata` failed (including a workspace
    /// that refuses to load, issue #282). Carries no target information,
    /// only why (issue #316): the coverage report surfaces it so an unknown
    /// map is never mistaken for a clean one.
    Unknown {
        /// The cause: cargo's own stderr, "cargo not found on PATH", …
        detail: String,
    },
    /// A successfully parsed target set.
    Known {
        /// Root-relative directories that hold at least one compiled
        /// target's source root (e.g. `src`, `tests`, `benches`). Any file
        /// under one of these is treated as compiled, UNLESS it fails the
        /// `.rs`-extension / not-a-target-file checks first (see
        /// `is_outside_targets`).
        target_dirs: BTreeSet<PathBuf>,
        /// Root-relative paths of the target entry files themselves
        /// (`src/lib.rs`, `build.rs`, …). Tracked separately from
        /// `target_dirs` so a root-level target file (`build.rs`, parent
        /// directory `.`) does not turn the ENTIRE root into a target
        /// directory — which would make every file in the tree "inside" and
        /// silently defeat outside-detection.
        target_files: BTreeSet<PathBuf>,
        /// Every target entry file with the features its package enables by
        /// default (issue #291): the roots of the module trees the default
        /// build compiles, for `feature_gated`.
        crate_roots: Vec<CrateRoot>,
        /// The names other code of the repository writes to import a library
        /// of the workspace (`use dy_wcet::X`): the `name` of every library
        /// target, so a `[lib] name` override is honoured, with hyphens
        /// turned into underscores as Rust does. Read to tell a `use` of a
        /// crate of this repository from a `use` of a foreign one (issues
        /// #348 and #349).
        crate_names: BTreeSet<String>,
        /// Files outside every target directory that a crate root's module
        /// tree still reaches, through a `#[path]` that climbs out of it
        /// (`#[cfg(kani)] #[path = "../kani/proofs.rs"] mod proofs;`). They
        /// are compiled, so they are never outside the targets. Filled by
        /// `discover`, which reads the tree; empty from `parse_metadata_json`.
        module_files: BTreeSet<PathBuf>,
    },
}

/// What a Cargo target builds, as far as production code is concerned. Only
/// `test`, `bench` and `example` targets are non-production; every other kind
/// (`lib`, `bin`, `proc-macro`, `custom-build`, a kind this build does not know)
/// is production, so an unknown kind can never hide a caller. Issue #354.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    Production,
    Test,
    Bench,
    Example,
}

/// One compiled target's entry file and its package's default feature set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrateRoot {
    /// Root-relative entry file (`src/lib.rs`, `src/bin/x.rs`, …).
    pub entry: PathBuf,
    /// Features enabled when the package is built with default features.
    pub default_features: BTreeSet<String>,
    /// What the target builds (issue #354).
    pub kind: TargetKind,
    /// The crate name other code imports it by, for a library-like target
    /// (`lib`, `proc-macro`, ...); `None` for a bin, test, bench, example or
    /// build script, whose `crate` is its own tree (issue #357).
    pub lib_name: Option<String>,
}

impl TargetMap {
    /// True iff `rel` (root-relative, forward-slash or native separator —
    /// `Path` component comparison is separator-agnostic) is a `.rs` file
    /// this map affirmatively knows is NOT part of any compiled Cargo
    /// target.
    ///
    /// Precondition: none — safe on any path. Postcondition: `Unknown` always
    /// returns `false` (never attributes on a missing/failed map); a non-`.rs`
    /// path always returns `false` (`Cargo.toml`, `README.md`, … were never
    /// candidates — this predicate answers "outside a target", not "not a
    /// target file").
    pub fn is_outside_targets(&self, rel: &Path) -> bool {
        let Self::Known {
            target_dirs,
            target_files,
            module_files,
            ..
        } = self
        else {
            return false;
        };
        if rel.extension().and_then(|e| e.to_str()) != Some("rs") {
            return false;
        }
        if target_files.contains(rel) || module_files.contains(rel) {
            return false;
        }
        !target_dirs.iter().any(|dir| rel.starts_with(dir))
    }
}

/// Discovers `root`'s compiled Cargo targets by shelling out to
/// `cargo metadata --no-deps --offline --format-version 1 --manifest-path
/// <root>/Cargo.toml`. Every failure mode collapses to `TargetMap::Unknown`
/// carrying its cause (issue #316: "cargo not found on PATH", cargo's own
/// stderr, …) — this function never panics and never guesses.
///
/// Precondition: none (safe to call speculatively — callers gate this on
/// "a `Cargo.toml` exists and at least one `.rs` file was indexed" for cost,
/// not correctness). Postcondition: `Known` iff the subprocess exited 0 and
/// its stdout parsed as the documented schema relative to `root` AS GIVEN;
/// `Unknown` otherwise.
///
/// Deliberately does NOT canonicalize `root`: measured (2026-09-09, macOS,
/// `cargo` 1.95.0) — `cargo metadata --manifest-path <p>/Cargo.toml` reports
/// every `targets[].src_path` (and `workspace_root`) prefixed with `<p>`
/// EXACTLY as given, symlinks unresolved. Canonicalizing `root` here while
/// the indexer's own `relative_path` (path_identity.rs) strips the RAW `codebase_path`
/// argument would silently diverge on any root that sits behind a symlink —
/// macOS's `/tmp` → `/private/tmp` is the common case, and it is exactly the
/// layout `tests/coverage_honesty.rs`'s fixtures use (`tempfile::tempdir()`).
/// A `TargetMap` built from a canonicalized root against non-canonicalized
/// `rel` paths fails EVERY `strip_prefix`, silently emptying `target_dirs`/
/// `target_files` — which does not degrade to `Unknown` (the map is still
/// `Known`, just empty) and so flags EVERY `.rs` file as outside targets,
/// including the crate's own `src/lib.rs`. That false positive was caught by
/// `tests/coverage_honesty.rs::kani_harness_outside_cargo_targets_is_flagged_and_lib_rs_is_not`
/// failing during this lot's own verification pass, not by inspection —
/// the plan's original design here (`tasks/plan-issues-282-283-284.md` §3.3:
/// `strip_prefix(canonicalize(root))`) does not hold and is deviated from.
pub fn discover(root: &Path) -> TargetMap {
    let manifest = root.join("Cargo.toml");
    if !manifest.is_file() {
        return unknown(format!("no Cargo.toml at {}", root.display()));
    }
    let output = match run_cargo_metadata(&manifest) {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return unknown("cargo not found on PATH".to_string());
        }
        Err(e) => return unknown(format!("cargo metadata could not be spawned: {e}")),
    };
    if !output.status.success() {
        // The whole stderr, trimmed: cargo's first line names the error, the
        // following ones name the manifests and the fix (measured on the
        // #282 nested shape: 5 lines, under 1 KiB), and the text is
        // deterministic for a given tree.
        return unknown(format!(
            "cargo metadata failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let Ok(text) = String::from_utf8(output.stdout) else {
        return unknown("cargo metadata printed non-UTF-8 output".to_string());
    };
    with_module_files(parse_metadata_json(&text, root), root)
}

/// `map` with the files its crate roots reach through a `#[path]` outside every
/// target directory (see `TargetMap::Known::module_files`).
fn with_module_files(map: TargetMap, root: &Path) -> TargetMap {
    let TargetMap::Known {
        target_dirs,
        target_files,
        crate_roots,
        crate_names,
        ..
    } = map
    else {
        return map;
    };
    let module_files = super::feature_gated::reached_on_disk(root, &crate_roots)
        .into_iter()
        .filter(|file| !target_dirs.iter().any(|dir| file.starts_with(dir)))
        .collect();
    TargetMap::Known {
        target_dirs,
        target_files,
        crate_roots,
        crate_names,
        module_files,
    }
}

fn unknown(detail: String) -> TargetMap {
    TargetMap::Unknown { detail }
}

#[cfg(test)]
#[path = "cargo_targets_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cargo_crate_names_tests.rs"]
mod crate_names_tests;

// cargo_targets::metadata — the reading of `cargo metadata`: the command, the part of its schema that is read, and the
// `TargetMap` that its answer gives. The parent module says which command and why.

use super::{unknown, CrateRoot, TargetKind, TargetMap};
use crate::indexer::cargo_features;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The fixed, argument-injection-safe `cargo metadata` invocation.
pub(super) fn run_cargo_metadata(manifest: &Path) -> std::io::Result<std::process::Output> {
    Command::new("cargo")
        .arg("metadata")
        .arg("--no-deps")
        .arg("--offline")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(manifest)
        .output()
}

/// The subset of `cargo metadata --format-version 1`'s schema this module
/// reads. Unknown fields are ignored by default (no `deny_unknown_fields`) —
/// this module has no opinion on the rest of the schema.
#[derive(Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoPackage>,
}

#[derive(Deserialize)]
struct CargoPackage {
    targets: Vec<CargoTarget>,
    /// `[features]`, plus one implicit entry per optional dependency.
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct CargoTarget {
    src_path: String,
    /// The target's crate name; absent in an old fixture.
    #[serde(default)]
    name: String,
    /// `["lib"]`, `["bin"]`, `["test"]`, …
    #[serde(default)]
    kind: Vec<String>,
}

// source: cargo-metadata(1), `packages[].targets[].kind`: the kinds a
// dependency can `use`. A `bin`, `test`, `example` or `bench` target cannot be
// imported.
const IMPORTABLE_KINDS: [&str; 6] = ["lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"];

/// Pure parse of a `cargo metadata --no-deps --format-version 1` JSON payload
/// into a `TargetMap`, relative to `root` — the SAME (non-canonicalized) path
/// value the caller fed `cargo` as the manifest directory (see `discover`'s
/// doc for why canonicalizing here would be wrong). Split from `discover` so
/// it is testable against a fixed JSON fixture with no subprocess. Malformed
/// JSON, or a target whose `src_path` does not sit under `root` (should not
/// happen for `--no-deps`, but a workspace with an unusual layout is not this
/// module's problem to diagnose) → the JSON case returns `Unknown`; an
/// out-of-root target is silently skipped (its absence from
/// `target_dirs`/`target_files` cannot flag any in-root file as outside, so
/// this is safe by construction, not merely convenient).
pub(crate) fn parse_metadata_json(json: &str, root: &Path) -> TargetMap {
    let meta = match serde_json::from_str::<CargoMetadata>(json) {
        Ok(meta) => meta,
        Err(e) => return unknown(format!("cargo metadata output did not parse: {e}")),
    };
    let mut target_dirs = BTreeSet::new();
    let mut target_files = BTreeSet::new();
    let mut crate_roots = Vec::new();
    let mut crate_names = BTreeSet::new();
    for pkg in meta.packages {
        let default_features = cargo_features::default_closure(&pkg.features);
        for t in pkg.targets {
            let importable = t
                .kind
                .iter()
                .any(|k| IMPORTABLE_KINDS.contains(&k.as_str()));
            let lib_name = importable.then(|| t.name.replace('-', "_"));
            if let Some(name) = lib_name.as_ref().filter(|n| !n.is_empty()) {
                crate_names.insert(name.clone());
            }
            let kind = TargetKind::from_cargo(&t.kind);
            let abs = PathBuf::from(&t.src_path);
            let Ok(rel) = abs.strip_prefix(root) else {
                continue;
            };
            let rel = rel.to_path_buf();
            if let Some(parent) = rel.parent() {
                if parent != Path::new("") {
                    target_dirs.insert(parent.to_path_buf());
                }
            }
            crate_roots.push(CrateRoot {
                entry: rel.clone(),
                default_features: default_features.clone(),
                kind,
                lib_name,
            });
            target_files.insert(rel);
        }
    }
    TargetMap::Known {
        target_dirs,
        target_files,
        crate_roots,
        crate_names,
        module_files: BTreeSet::new(),
    }
}

impl TargetKind {
    /// source: cargo-metadata(1), `packages[].targets[].kind`.
    fn from_cargo(kinds: &[String]) -> Self {
        let has = |k: &str| kinds.iter().any(|kind| kind == k);
        if has("test") {
            Self::Test
        } else if has("bench") {
            Self::Bench
        } else if has("example") {
            Self::Example
        } else {
            Self::Production
        }
    }
}

// iac — infrastructure-as-code indexing pass (issue #63).
//
// Runs as a POST-PASS after the main index loop, exactly like `light_link`:
// every File node already exists, so a manifest can reference another file's
// node with no forward-reference problem. The pass ADDS typed nodes/edges to
// the deployment surface; it never touches the File nodes the walker created.
//
// Layer (coding-standards §2.2): a pipeline pass inside the indexer. It depends
// on graph_store (the port) and its own parsers (dockerfile/k8s/kustomize); the
// graph store depends on nothing here. No new dependency crosses outward
// (issue #63 criterion 7).
//
// Node model (all ids `<file-rel>::…`-prefixed so the incremental per-file
// symbol purge reclaims them on reparse — issue #62 integration; no new purge
// code):
//   IacResource `<rel>::dockerfile`         — a Dockerfile build target
//   IacResource `<rel>::k8s::<doc>`          — one per K8s manifest document
//   IacModule   `<rel>::kustomize`           — a Kustomize overlay
//   IacImage    `<rel>::image::<n>`          — a referenced container image
//
// Edge model:
//   Defines_File_IacResource / _IacModule    (1.0, structural — file contains it)
//   Imports_IacResource_IacImage             (1.0, image literally declared)
//   Imports_IacResource_File                 (heuristic: image→Dockerfile,
//                                             ConfigMap/Secret/Service name-match,
//                                             Dockerfile COPY source)
//   Imports_IacModule_File / _IacModule      (kustomize path references)
//
// Cross-file references target STABLE File nodes (which survive a modify), never
// another file's purgeable IacResource, so an unchanged referencer's edge is not
// collaterally dropped when a referenced file is reparsed. Heuristic edges carry
// confidence < 1.0 and a `resolution_method` provenance string; unresolved
// references simply produce no edge (a reported miss, not a fabricated one —
// issue #63 criterion 3).

mod dockerfile;
mod edges;
mod file_kind;
mod first_seen;
mod image_ref;
mod k8s;
mod kustomize;
mod nodes;
mod parsed;
mod paths;
mod references;

use crate::graph_store::GraphStore;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub(super) use file_kind::is_iac_candidate;
use file_kind::{classify, IacKind};
use nodes::emit_nodes;
use parsed::{parse_dockerfile, parse_kustomization, parse_manifest, ParsedIac};
use paths::rel_id;
use references::{emit_reference_edges, ResolutionIndexes};

/// The parse gaps a single IaC pass detected, handed to the coverage collector
/// by the caller (full index or incremental). Mirrors the ParseOutcome split.
#[derive(Debug, Default)]
pub(super) struct IacGaps {
    /// (rel, 1-based inclusive line ranges) — indexed but incomplete
    /// (templated/malformed manifest documents).
    pub partial: Vec<(String, Vec<(u32, u32)>)>,
    /// (rel, reason) — an IaC file that could not be read at all.
    pub skipped: Vec<(String, String)>,
}

/// Full-index entry point: process every IaC file in `files`, resolving cross
/// references against that same set. source: mirrors light_link::link_loose_file_imports.
pub(super) fn run_iac_pass(
    store: &GraphStore,
    root: &Path,
    files: &[PathBuf],
) -> Result<IacGaps, String> {
    run_iac_pass_for(store, root, files, files)
}

/// Incremental-friendly core: derive IaC nodes/edges OUT of `sources` (the
/// reparsed files), resolving references against `all_files` (the full current
/// tree) and against the IaC nodes already in the graph.
///
/// Preconditions: every File node for `all_files` exists in `store` (post-pass,
/// like light_link); each source file's stale `<rel>::` IaC nodes have already
/// been purged by the incremental machinery (or the graph is fresh). Postcondition
/// on `Ok(gaps)`: for every IaC file in `sources`, its IacResource/IacModule/
/// IacImage nodes and structural edges exist, and its resolvable reference edges
/// (to stable File nodes / images) have been drawn; `gaps` lists the documents
/// that parsed incompletely. Unresolved references produce no edge; read errors
/// become a `skipped` gap, never a hard error.
pub(super) fn run_iac_pass_for(
    store: &GraphStore,
    root: &Path,
    sources: &[PathBuf],
    all_files: &[PathBuf],
) -> Result<IacGaps, String> {
    let mut gaps = IacGaps::default();
    let mut parsed = ParsedIac::default();

    // ---- Phase 1: parse each source IaC file --------------------------------
    for path in sources {
        let rel = rel_id(root, path);
        match classify(path) {
            IacKind::Dockerfile => parse_dockerfile(path, &rel, &mut parsed, &mut gaps),
            IacKind::Kustomization => parse_kustomization(path, &rel, &mut parsed, &mut gaps),
            IacKind::MaybeManifest => parse_manifest(path, &rel, &mut parsed, &mut gaps),
            IacKind::Other => {}
        }
    }

    // ---- Phase 2: emit nodes + intra-file edges -----------------------------
    emit_nodes(store, &parsed)?;

    // ---- Phase 3: resolve + emit cross-file reference edges -----------------
    // Resolution indexes are built from the FULL current tree and the graph's
    // existing IaC nodes, so a changed manifest resolves against unchanged
    // targets (issue #63 criterion 5).
    let file_ids: HashSet<String> = all_files.iter().map(|f| rel_id(root, f)).collect();
    let indexes = ResolutionIndexes::build(store, &file_ids)?;
    emit_reference_edges(store, &parsed, &indexes)?;

    Ok(gaps)
}

/// The files the IaC pass extracted something from (issue #447): every File
/// with an outgoing `Defines_File_IacResource` or `Defines_File_IacModule`
/// edge, read from the graph rather than from one pass's sources, so an
/// incremental refresh sees the untouched manifests too. A Dockerfile defines
/// its `::dockerfile` resource and a Kustomization its module, so both are
/// covered; a `.yaml` that is not a Kubernetes manifest defines nothing and is
/// not in the set. All or nothing: a failed read of either edge table is an
/// `Err`, never a partial set.
pub(super) fn files_with_iac_nodes(store: &GraphStore) -> Result<HashSet<String>, String> {
    let mut files = HashSet::new();
    for edge in ["Defines_File_IacResource", "Defines_File_IacModule"] {
        let found = store.execute_query(&format!(
            "MATCH (f:File)-[:{edge}]->() RETURN DISTINCT f.id"
        ))?;
        files.extend(
            found
                .rows
                .into_iter()
                .filter_map(|row| row.into_iter().next()),
        );
    }
    Ok(files)
}

// indexer::pass_coverage — what each pass of an index says of its files, folded into the coverage collector: the parse
// of one file, the infrastructure as code, the loose links and the Cargo targets. The full index calls all of it, and
// the incremental one the parts that it shares.

use super::coverage::CoverageCollector;
use super::path_identity::relative_path;
use super::persist::ParseOutcome;
use super::{cargo_attribution, cargo_targets, csharp_projects, iac, light_link, source_text};
use crate::graph_store::GraphStore;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Runs the IaC pass over every source file and folds its parse gaps into the
/// coverage collector. The files it touches already have a File node and were
/// already `note_indexed` by the main loop; the IaC pass only ADDS gap records
/// for IaC files it could not fully interpret (templated/malformed manifests,
/// FROM-less Dockerfiles). Best-effort: a pass-level error is logged, not
/// propagated, so IaC parsing can never fail a completed code index.
pub(super) fn record_iac_gaps(
    collector: &mut CoverageCollector,
    store: &GraphStore,
    codebase_path: &Path,
    source_files: &[PathBuf],
) {
    match iac::run_iac_pass(store, codebase_path, source_files) {
        Ok(gaps) => fold_iac_gaps(collector, gaps),
        Err(e) => eprintln!("indexer: IaC pass skipped: {e}"),
    }
}

/// The files the IaC pass drew nodes from (issue #447), for the
/// `no_extraction` tally of both the full and the incremental pass.
/// Best-effort like the IaC pass itself: a failed read is logged and leaves
/// the set empty, so those files are tallied as unextracted rather than
/// failing a completed index.
pub(super) fn iac_extracted_files(store: &GraphStore) -> std::collections::HashSet<String> {
    iac::files_with_iac_nodes(store).unwrap_or_else(|e| {
        eprintln!("indexer: IaC file set not read for the no_extraction tally: {e}");
        std::collections::HashSet::new()
    })
}

/// Flags each indexed `.rs` file that sits outside every compiled Cargo
/// target (issue #284): a proof harness under `kani/`, a `fuzz/` directory
/// excluded from the workspace, or any directory Cargo's target discovery
/// does not walk; then each file the default build compiles out through a
/// `#[cfg(feature)]` on its `mod` declaration (issue #291), from the same map.
/// Records whether that map was known (issue #316): a Python/TypeScript-only
/// corpus, or one with no root `Cargo.toml`, is `not_applicable` and pays no
/// subprocess; a failed `cargo metadata` (the #282 nested-workspace case) or
/// a missing `cargo` is `unknown` and attributes NOTHING — absence of the map
/// is never evidence a file is uncompiled. See `cargo_attribution.rs`.
pub(super) fn record_cargo_attributions(
    collector: &mut CoverageCollector,
    codebase_path: &Path,
    source_files: &[PathBuf],
) -> cargo_attribution::CargoFacts {
    let rust_files: BTreeSet<PathBuf> = source_files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("rs")))
        .map(|f| relative_path(codebase_path, f))
        .collect();
    let found = cargo_attribution::attribute(codebase_path, &rust_files);
    for rel in &found.outside_targets {
        collector.record_outside_targets(rel, cargo_targets::OUTSIDE_TARGETS_DETAIL);
    }
    let outside_targets = found.outside_targets.iter().cloned().collect();
    for (rel, detail) in found.feature_gated {
        collector.record_feature_gated(&rel, detail);
    }
    let every: Vec<String> = source_files
        .iter()
        .map(|f| super::path_identity::file_key(&relative_path(codebase_path, f)))
        .collect();
    let known = found.status == cargo_attribution::CargoAttributionStatus::Known;
    collector.set_cargo_attribution(found.status);
    cargo_attribution::CargoFacts {
        known,
        crate_names: found.crate_names,
        file_features: found.file_features,
        target_contexts: found.target_contexts,
        targets: found.targets,
        target_owners: found.target_owners,
        file_cfg: found.file_cfg,
        outside_targets,
        csharp_projects: csharp_projects::read(codebase_path, every.iter().map(String::as_str)),
    }
}

/// Records each IaC parse gap into the collector: incomplete parses become
/// ParsePartial (with line ranges), unreadable IaC files become Skipped. Shared
/// by the full and incremental callers so both surface IaC gaps identically.
pub(super) fn fold_iac_gaps(collector: &mut CoverageCollector, gaps: iac::IacGaps) {
    for (rel, ranges) in gaps.partial {
        collector.record_partial(&rel, ranges);
    }
    for (rel, reason) in gaps.skipped {
        collector.record_content_skipped(&rel, &reason);
    }
}

/// Names each source whose links are unknown because the file is past the bound of one file. Shared by the full
/// and incremental callers, like `fold_iac_gaps`.
pub(super) fn record_unlinked(collector: &mut CoverageCollector, pass: light_link::LinkPass) {
    for (rel, size) in pass.oversized {
        collector.record_content_skipped(&rel, &source_text::oversized(size));
    }
}

/// Feeds one file's `ParseOutcome` into the coverage collector, logging the
/// non-clean cases so they are visible in stderr as well as the sidecar.
pub(super) fn record_outcome(collector: &mut CoverageCollector, rel: &str, outcome: ParseOutcome) {
    match outcome {
        ParseOutcome::Indexed => collector.note_indexed(),
        ParseOutcome::Partial(ranges) => {
            collector.note_indexed();
            collector.record_partial(rel, ranges);
        }
        ParseOutcome::Skipped(reason) => {
            eprintln!("indexer: skipping {rel}: {reason}");
            collector.record_skipped(rel, reason);
        }
        ParseOutcome::Quarantined(reason) => {
            eprintln!("indexer: QUARANTINED {rel}: {reason} (isolated; index continues)");
            collector.record_quarantined(rel, reason);
        }
    }
}

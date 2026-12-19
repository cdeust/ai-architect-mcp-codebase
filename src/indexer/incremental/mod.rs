// incremental — changed-files-only re-indexing (issue #62).
//
// Layer: application/use-case within the indexer. This module owns the *policy*
// of "index only what changed": it classifies the current file tree against the
// persisted manifest (`super::manifest`), purges the graph nodes of the files
// that changed/vanished, re-parses only those files through the same
// walk→parse→persist machinery the full index uses, and re-derives the
// light-link edges out of them. It depends inward on `graph_store` (the store
// port), `parser`, and its sibling indexer submodules; nothing depends on it
// except the composition roots (`do_index_codebase`, and `analyze_codebase`'s
// reuse check and refresh, issue #443) and their tests.
//
// Reference: DeusData/codebase-memory-mcp `src/pipeline/pipeline_incremental.c`.
// Their design, adapted to AP's store and improved:
//   * Classify by (mtime, size) against a stored per-file manifest — added /
//     modified / deleted / unchanged (their `classify_files` +
//     `find_deleted_files`). AP mirrors this on the hot path.
//   * The C reference purges a changed file's nodes INCLUDING its file node,
//     then snapshots inbound cross-file edges before the purge so cross-file
//     references survive (their `incr_capture_inbound_edge`). AP improves on
//     this for the common case: a *modified* file keeps its File node (its id —
//     the repo-relative path — is stable across an edit), so every inbound
//     File→File / Dir→File edge survives structurally with no snapshot needed.
//     Only the file's *symbols* are purged and re-parsed. AP still snapshots
//     inbound cross-file edges into a modified file's *symbols* (the case the C
//     reference targets) so a resolved graph's cross-file edges are preserved.
//   * Rename detection: the C reference has NONE (a rename is delete+add). AP's
//     documented improvement — the manifest stores a content hash per file, so
//     a (deleted, added) pair with an identical hash is reported as a rename.
//     The store makes an in-place primary-key rewrite unavailable (lbug/Kuzu
//     forbid SET on a PK), so a rename is executed as purge-old + parse-new
//     (equivalent to a full index of the renamed tree) but REPORTED as a
//     rename in the response counts.
//
// Submodules (issue #288 split — file was 3x the §4.1 500-line cap):
//   * `classify`  — discovery + manifest-diff classification (added/changed/
//     deleted/renamed) against the prior manifest.
//   * `coverage`  — the coverage-sidecar merge path: carry-forward of
//     unchanged files' gaps, overlay of fresh reparse gaps, and the
//     outside-build-targets recompute (issue #284).
//   * `bootstrap` — the artifact-bootstrap fill (issue #55): git-diff or
//     manifest-hash classification against an imported artifact's baseline.
//   * `mutate`    — the graph-mutation primitives: purge (symbols/File node/
//     FileContent/light-links), orphan-directory pruning, and re-parse of a
//     modified or new file.
//   * `bounded`   — `index_incremental_bounded`, which declines past a share
//     of the tree changed so `analyze_codebase` rebuilds (issue #443).
//   * `edges`     — the inbound cross-file edge snapshot/re-link pair that
//     keeps a resolved graph's edges into a changed file from being orphaned
//     by its purge.
// This file keeps the entry points (`index_incremental`, `full_manifest`,
// whose snapshot both full paths take before indexing, and
// `write_full_manifest`, which now only builds test fixtures) and
// `apply_changes`, the shared core both `index_incremental` and
// `bootstrap::fill_after_bootstrap` call.

use crate::graph_store::GraphStore;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::coverage::FileCoverage;
use super::manifest::{self, FileManifest};
use super::persist::ParseOutcome;
use super::walk::{ParsePolicy, WalkOptions};
use super::{light_link, IncrementalResult, IndexOptions};
use std::collections::BTreeMap;

mod bootstrap;
mod bounded;
mod change_check;
mod classify;
mod coverage;
mod cross_links;
mod edges;
mod full_manifest;
mod mutate;
mod stale_sites;

pub use bootstrap::{fill_after_bootstrap, FillMethod, FillResult};
pub use bounded::{index_incremental_bounded, Refresh};
use change_check::check_total_bytes;
use classify::{classify, discover};
pub(super) use coverage::apply_cargo_facts;
use coverage::save_incremental_coverage;
use edges::{relink_inbound_edges, snapshot_inbound_edges};
#[allow(unused_imports)] // `write_full_manifest`: see the re-export in `indexer/mod.rs`
pub use full_manifest::{full_manifest, full_manifest_within, write_full_manifest};
use mutate::{
    existing_directory_ids, prune_orphan_directories, purge_file_content, purge_file_node,
    purge_file_symbols, purge_outbound_light_links, reparse_modified_file, reparse_new_file,
};

// Every symbol the parser emits carries a file-scoped qualified-name id
// (`<rel_path>::…`): the top-level extraction scope is the file path and nested
// scopes recurse through it, while CallSite/Import/Module ids are all
// `caller_qn::…` or `qual(scope, …)` — verified across the language extractors.
// So `starts_with(id, "<rel>::")` selects exactly one file's symbols across
// every symbol label (Module, Function, Method, Struct, Enum, Variant, Trait,
// Field, Constant, TypeAlias, Import, CallSite). `File` and `Directory` are
// keyed by the bare path (no `::`), so the same predicate never matches them —
// which is why the purge can run label-agnostically (see `mutate::purge_file_symbols`).

/// A file discovered on disk during the incremental scan, with the cheap change
/// signal (mtime, size) already read.
#[derive(Debug, Clone)]
pub(super) struct Discovered {
    /// Repo-relative, forward-slash id — identical to the File node's `id`.
    pub(super) rel: String,
    pub(super) abs: PathBuf,
    pub(super) mtime_ns: i64,
    pub(super) size: u64,
}

/// A rename: the old file's nodes are purged, the new file is parsed fresh.
/// The pair is keyed on an identical content hash at detection time; the hash
/// itself is not retained past classification.
#[derive(Debug, Clone)]
pub(super) struct Rename {
    pub(super) old_rel: String,
    pub(super) new_file: Discovered,
}

/// The set of files to act on, independent of HOW they were classified
/// (manifest diff or git diff). This is exactly what `apply_changes` consumes.
#[derive(Debug, Default)]
pub(super) struct ChangeSet {
    /// Modified files: File node kept, symbols re-parsed.
    pub(super) changed: Vec<Discovered>,
    /// New files: inserted from scratch.
    pub(super) added: Vec<Discovered>,
    /// Files gone from disk: File node + symbols purged.
    pub(super) deleted: Vec<String>,
    /// Rename pairs (old purged, new parsed), reported distinctly.
    pub(super) renamed: Vec<Rename>,
}

/// The classification of the current tree against the prior manifest: the
/// `ChangeSet` to apply, plus the unchanged set (for the count) and the manifest
/// to persist after the pass succeeds.
pub(super) struct Plan {
    pub(super) change_set: ChangeSet,
    /// Files whose (mtime, size) — or content hash — is unchanged: no work.
    pub(super) unchanged: Vec<Discovered>,
    /// The manifest for the current tree, written on success. Carries every
    /// current file's next state (hashes reused for unchanged files).
    pub(super) next_manifest: FileManifest,
}

/// Runs a changed-files-only re-index of `codebase` into the existing graph at
/// `graph_dir`, using `prior` (the loaded manifest) as the change baseline.
///
/// Preconditions: `graph_dir` is an existing, openable graph previously built by
/// a full index of (an ancestor state of) `codebase`; `manifest_path` is where
/// the refreshed manifest is written; `prior` is the manifest that graph was
/// left with. Postconditions on `Ok`: the graph equals what a full index of the
/// current `codebase` tree would produce at the index stage (File/Directory +
/// symbol nodes, structural + light-link edges), the manifest at
/// `manifest_path` reflects the current tree, and the returned counts sum the
/// files by class. Invariant preserved across the pass: for every unchanged
/// file, none of its nodes or edges are touched (asserted by the integration
/// test's per-file count check).
///
/// The refreshed manifest keeps `prior`'s scope only when this pass ran with
/// the same settings and saved a coverage report built on the previous one
/// (issue #443, reviews of #478). An IaC reference of a file it did not
/// re-parse is drawn again (`cross_links::redraw_iac`), and the Cargo map is
/// computed again over the whole tree and written to every file
/// (`apply_cargo_facts`), so neither drops the scope.
pub fn index_incremental(
    codebase: &Path,
    graph_dir: &Path,
    manifest_path: &Path,
    options: &IndexOptions,
    prior: &FileManifest,
) -> Result<IncrementalResult, String> {
    match refresh(codebase, graph_dir, manifest_path, options, prior, None)? {
        Refresh::Applied(r) => Ok(*r),
        Refresh::Declined { .. } => Err("an unbounded refresh never declines".into()),
    }
}

fn refresh(
    codebase: &Path,
    graph_dir: &Path,
    manifest_path: &Path,
    options: &IndexOptions,
    prior: &FileManifest,
    max_touched_pct: Option<u64>,
) -> Result<Refresh, String> {
    let start = Instant::now();
    let store = GraphStore::open_or_create(graph_dir)?;
    store.require_entry_metadata()?;
    store.require_cfg_gate_metadata()?;
    store.require_code_context_metadata()?;
    store.require_body_kind_metadata()?;
    store.require_java_fact_form()?;
    store.require_python_import_columns()?;
    store.require_ts_import_columns()?;
    store.require_http_contract_columns()?;
    store.require_crate_evidence_metadata()?;
    crate::indexer::require_path_identity(&store)?;
    store.ensure_cfg_active_columns()?;
    store.ensure_rel_tables()?;
    // No create_schema() here: the graph already exists (this path is reached
    // only when a prior full index built it with the current schema), and the
    // DDL pass is ~0.4s of pure fixed cost that would defeat the whole point of
    // an incremental re-index. A schema mismatch fails this pass instead, and
    // both callers then fall back to a full rebuild on their own. source: measured — skipping
    // the redundant CREATE TABLE IF NOT EXISTS pass is the single largest
    // incremental speedup on small change sets.

    let policy = options.parse_policy();
    let walk_opts = WalkOptions {
        language_filter: options.language_filter,
        dependency_scope: options.dependency_scope,
        exclude_dirs: options.exclude_dirs.clone(),
    };
    let (current, walk_gaps, walk_pruned) = discover(codebase, walk_opts)?;
    // The full index refuses a tree over the cap; so does this pass, before it
    // hashes anything (review of #478).
    check_total_bytes(&current, super::MAX_TOTAL_BYTES)?;
    let mut plan = classify(prior, &current);
    let cs = &plan.change_set;
    let touched = (cs.changed.len() + cs.added.len() + cs.deleted.len() + cs.renamed.len()) as u64;
    // The share is taken of every file on either side of the change: the
    // current files plus the deleted ones, which are gone from `current` but
    // counted in `touched` (review of #552, note 2). Over `current` alone,
    // deleting 29 of 100 files read as 29 of 71 (41%) and declined a refresh
    // that parses nothing. A renamed file is one of the current files.
    let files = (current.len() + cs.deleted.len()) as u64;
    if max_touched_pct.is_some_and(|pct| touched * 100 > pct.saturating_mul(files)) {
        return Ok(Refresh::Declined { touched, files });
    }
    // Issue #443: the refreshed manifest vouches for the graph only when the
    // graph it extends was built with these same settings. Different settings
    // leave files the new ones would add or drop, so the scope becomes unknown
    // and the next scope-checking caller (`analyze_codebase`) rebuilds. The
    // same holds for a coverage report that was not saved or was built
    // without the previous one, decided below once this pass has saved it.
    // An applied change no longer drops the scope: the next `resolve_graph`
    // retracts the rows it does not decide again (`resolver::retract`,
    // `resolver::retract_edges`). Nor does a changed Cargo map (a `Cargo.toml`
    // edit, or an added, deleted or renamed `.rs` file, which is a key of the
    // map): the parse reads none of it, this pass computes it again over the
    // whole tree and writes it to every file, the Cargo-derived coverage gaps
    // are never carried forward (`merge_coverage`), and the resolver reads the
    // facts the latest pass recorded and resets the rows that follow them
    // (issues #353 and #358) before it retracts the rest.
    let scope = options.scope();
    let settings_match = prior.scope.as_ref() == Some(&scope);

    store.set_java_fact_coverage(false)?;
    store.set_python_import_coverage(None)?;
    store.set_ts_import_coverage(None)?;
    let (reparsed, reparsed_gaps) =
        apply_changes(&store, codebase, &plan.change_set, &current, policy)?;

    // Coverage (issue #57/#249): carry forward unchanged files' gaps, overlay
    // the freshly-reparsed files' gaps (clearing any that are now clean), plus
    // the walk-level excluded/unreadable directories discovered this pass,
    // save.
    let mut merged_gaps = reparsed_gaps;
    merged_gaps.extend(walk_gaps);
    let cov = save_incremental_coverage(
        codebase,
        graph_dir,
        &store,
        &current,
        &plan.change_set,
        coverage::PassGaps {
            files: merged_gaps,
            pruned_dirs: walk_pruned,
            language_filtered: options.language_filter.is_some(),
        },
        "incremental",
    );
    // Persist the refreshed manifest (built by classify, hashes reused).
    // A coverage sidecar that is not this pass's report would be carried
    // forward by the next reuse as if it were; a report built without the
    // previous one lost the unchanged files' gaps (Claude reviews of #478).
    let coverage_saved = cov.write_error.is_none() && cov.prior_loaded;
    let scope_kept = settings_match && coverage_saved;
    plan.next_manifest.scope = scope_kept.then_some(scope);
    manifest::save(manifest_path, &plan.next_manifest)?;
    store.set_java_fact_coverage(scope_kept && super::java_facts_complete(options, &cov.report))?;
    let python_coverage = scope_kept
        .then(|| super::python_import_coverage::unavailable_paths(options, &cov.report))
        .flatten();
    store.set_python_import_coverage(python_coverage.as_ref())?;
    let ts_coverage = scope_kept
        .then(|| super::ts_import_coverage::unavailable_paths(options, &cov.report))
        .flatten();
    store.set_ts_import_coverage(ts_coverage.as_ref())?;
    // Every pass writes the facts again, even an unchanged one: the digest
    // records what was computed, not that each best-effort write landed, so a
    // pass that skipped them would make a failed write permanent (Claude
    // review of #478).
    let cargo_facts_digest = apply_cargo_facts(&store, &cov.facts);

    // Intentionally NO node_count()/edge_count() here — see `IncrementalResult`.

    Ok(Refresh::Applied(Box::new(IncrementalResult {
        graph_path: graph_dir.to_path_buf(),
        changed: plan.change_set.changed.len() as u64,
        added: plan.change_set.added.len() as u64,
        deleted: plan.change_set.deleted.len() as u64,
        renamed: plan.change_set.renamed.len() as u64,
        unchanged: plan.unchanged.len() as u64,
        files_reparsed: reparsed,
        elapsed_ms: start.elapsed().as_millis() as u64,
        coverage: cov.report,
        coverage_write_error: cov.write_error,
        scope_kept,
        cargo_facts_digest,
    })))
}

/// Applies a classified `ChangeSet` to the open graph: snapshot inbound
/// cross-file edges into modified files, purge the changed/deleted/renamed-old
/// nodes, re-parse the changed/added/renamed-new files, prune orphaned
/// directories, re-derive light-link edges out of the re-parsed files, and
/// re-link the snapshot, and draw the IaC layer again when a reference of an
/// unchanged file may have moved. Returns the number of files re-parsed
/// (changed + added + renamed-new).
///
/// This is the shared core of both incremental entry points: the local
/// manifest-driven re-index (`index_incremental`) and the artifact bootstrap
/// fill (`bootstrap::fill_after_bootstrap`), which differ only in HOW they
/// classify. `all_current` is the full current file discovery, used so a
/// re-parsed file's light links resolve against every File node that exists,
/// not just the changed ones.
///
/// Postcondition: the graph equals what a full index of the current tree would
/// produce at the index stage, given a correct `changes` classification.
/// Invariant: unchanged files' nodes and edges are never touched.
pub(super) fn apply_changes(
    store: &GraphStore,
    codebase: &Path,
    changes: &ChangeSet,
    all_current: &[Discovered],
    policy: ParsePolicy,
) -> Result<(u64, BTreeMap<String, FileCoverage>), String> {
    // Coverage gaps for the reparsed files only (issue #57). The caller merges
    // this with the carried-forward coverage of unchanged files.
    let mut collector = super::coverage::CoverageCollector::default();
    // The set of files whose nodes are being purged-and-reparsed. Used both to
    // scope the inbound-edge snapshot (source must be OUTSIDE this set) and to
    // re-run light-linking only for these sources.
    let mut reparsed_set: HashSet<String> = HashSet::new();
    for d in &changes.changed {
        reparsed_set.insert(d.rel.clone());
    }
    for d in &changes.added {
        reparsed_set.insert(d.rel.clone());
    }
    for r in &changes.renamed {
        reparsed_set.insert(r.new_file.rel.clone());
    }

    // Read before the purge: an IaC reference of a file this pass does not
    // re-parse may move with this change set, and the reparsed-only IaC step
    // would leave it (`cross_links`, Codex review of #523).
    let iac_redraw = cross_links::iac_references_stale(store, changes);

    // ---- 1. Snapshot inbound cross-file edges into MODIFIED files' symbols --
    // (Deleted/renamed-old files are NOT snapshotted: their inbound edges must
    // die, exactly as a full re-index would drop an edge to a vanished target.)
    let changed_rels: Vec<&str> = changes.changed.iter().map(|d| d.rel.as_str()).collect();
    let saved_edges = snapshot_inbound_edges(store, &changed_rels, &reparsed_set)?;
    // Issue #353: the sites of other files whose resolution edge the purge below
    // takes away are reopened now, while the edges still exist (see `stale_sites`).
    let purged_rels: Vec<&str> = changes
        .changed
        .iter()
        .map(|d| d.rel.as_str())
        .chain(changes.deleted.iter().map(String::as_str))
        .chain(changes.renamed.iter().map(|r| r.old_rel.as_str()))
        .collect();
    let mut leaving = reparsed_set.clone();
    leaving.extend(purged_rels.iter().map(|rel| rel.to_string()));
    let reopened = stale_sites::reopen_sites_resolved_into(store, &purged_rels, &leaving)?;

    // ---- 2. Purge -----------------------------------------------------------
    for d in &changes.changed {
        purge_file_symbols(store, &d.rel)?;
        purge_outbound_light_links(store, &d.rel)?;
        purge_file_content(store, &d.rel)?;
    }
    for rel in &changes.deleted {
        purge_file_symbols(store, rel)?;
        purge_file_node(store, rel)?;
        purge_file_content(store, rel)?;
    }
    for r in &changes.renamed {
        purge_file_symbols(store, &r.old_rel)?;
        purge_file_node(store, &r.old_rel)?;
        purge_file_content(store, &r.old_rel)?;
    }

    // ---- 3. Re-parse changed/added/renamed-new files ------------------------
    // Seed the "already inserted" directory set with the Directory nodes the
    // graph already holds, so inserting a NEW file under an existing directory
    // does not try to re-CREATE that directory (a primary-key violation). Only
    // genuinely new directories are created, matching a full index.
    let mut dir_nodes_inserted: HashSet<PathBuf> = existing_directory_ids(store)?;
    for d in &changes.changed {
        let outcome = reparse_modified_file(store, codebase, d, policy)?;
        record_reparse_outcome(&mut collector, &d.rel, outcome);
    }
    for d in &changes.added {
        let outcome = reparse_new_file(store, codebase, d, policy, &mut dir_nodes_inserted)?;
        record_reparse_outcome(&mut collector, &d.rel, outcome);
    }
    for r in &changes.renamed {
        let outcome = reparse_new_file(
            store,
            codebase,
            &r.new_file,
            policy,
            &mut dir_nodes_inserted,
        )?;
        record_reparse_outcome(&mut collector, &r.new_file.rel, outcome);
    }

    // A deletion or rename can empty a directory. A full index never creates a
    // Directory node with no descendant file, so prune any that were orphaned to
    // keep the graph identical to a from-scratch index of the current tree.
    if !changes.deleted.is_empty() || !changes.renamed.is_empty() {
        prune_orphan_directories(store)?;
    }

    // ---- 4. Re-derive light-link edges OUT of the re-parsed files -----------
    // Resolve against the full current file set so a changed file can still link
    // to an unchanged target's File node.
    let all_files: Vec<PathBuf> = all_current.iter().map(|d| d.abs.clone()).collect();
    let reparsed_files: Vec<PathBuf> = all_current
        .iter()
        .filter(|d| reparsed_set.contains(&d.rel))
        .map(|d| d.abs.clone())
        .collect();
    if !reparsed_files.is_empty() {
        match light_link::link_file_imports_for(store, codebase, &reparsed_files, &all_files) {
            Ok(_) => {}
            Err(e) => eprintln!("incremental: light-link pass skipped: {e}"),
        }
    }

    // An added, deleted or renamed file also moves the links of unchanged
    // sources, which resolve against the file set (Codex review of #523).
    cross_links::relink_unchanged_sources(store, codebase, changes, all_current)?;

    // ---- 4b. Re-derive IaC nodes/edges OUT of the re-parsed files -----------
    // (issue #63 incremental integration). The changed files' stale `<rel>::`
    // IaC nodes were already reclaimed by `purge_file_symbols` above (they share
    // the symbol id-prefix), so this re-emits from the current text and resolves
    // references against every File node — exactly like the light-link step. IaC
    // reference edges target stable File nodes, so an unchanged referencer's edge
    // into a reparsed file is not disturbed. Parse gaps fold into the collector
    // so the coverage sidecar carries the IaC honesty signal too.
    // When a reference of an unchanged file may move, step 6 draws the whole
    // layer instead.
    if !iac_redraw && !reparsed_files.is_empty() {
        match super::iac::run_iac_pass_for(store, codebase, &reparsed_files, &all_files) {
            Ok(gaps) => super::fold_iac_gaps(&mut collector, gaps),
            Err(e) => eprintln!("incremental: IaC pass skipped: {e}"),
        }
    }

    // ---- 5. Re-link the snapshotted inbound cross-file edges -----------------
    relink_inbound_edges(store, &saved_edges)?;
    stale_sites::restore_sites_with_edge(store, &reopened)?;

    // ---- 6. Draw the IaC layer again when a reference may have moved --------
    // Last, so no edge step 5 restored into an IaC node outlives the redraw.
    // A failure fails the pass (the callers rebuild): a layer left half drawn
    // is not the one a full index draws.
    if iac_redraw {
        let gaps = cross_links::redraw_iac(store, codebase, &all_files, &reparsed_set)?;
        super::fold_iac_gaps(&mut collector, gaps);
    }

    Ok((reparsed_set.len() as u64, collector.into_files()))
}

/// Records one reparsed file's outcome into the coverage collector, logging the
/// non-clean cases. Unlike the full-index recorder, `files_indexed` is not
/// tracked here (the incremental caller counts the whole current tree).
fn record_reparse_outcome(
    collector: &mut super::coverage::CoverageCollector,
    rel: &str,
    outcome: ParseOutcome,
) {
    match outcome {
        ParseOutcome::Indexed => {}
        ParseOutcome::Partial(ranges) => collector.record_partial(rel, ranges),
        ParseOutcome::Skipped(reason) => {
            eprintln!("incremental: skipping {rel}: {reason}");
            collector.record_skipped(rel, reason);
        }
        ParseOutcome::Quarantined(reason) => {
            eprintln!("incremental: QUARANTINED {rel}: {reason} (isolated; index continues)");
            collector.record_quarantined(rel, reason);
        }
    }
}

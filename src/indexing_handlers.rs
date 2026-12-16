//! Stage 3a — `index_codebase` / `index_status` / `ingest_traces` handler
//! logic. Extracted from `main.rs` per issue #151 (Fowler: Extract Class).

use crate::artifact;
use crate::cochange;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::handler_util::*;
use crate::history_handlers::*;
use crate::indexer;
pub(crate) use crate::indexing_handlers_coverage::{
    coverage_summary, coverage_summary_for_graph, query_missed_response,
};
use crate::query_handlers::*;

// ---------------------------------------------------------------------------
// Stage 3a — index_codebase
// ---------------------------------------------------------------------------

pub(crate) fn run_index_codebase(arguments: &Value) -> Value {
    match do_index_codebase(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "stage": 3, "status": "error", "reason": "index_failed", "message": msg
        }),
    }
}

/// Everything `index_codebase` needs after its arguments have been validated
/// and the output directory prepared.
///
/// A parameter object rather than ten positional arguments (§4.4): these values
/// are derived together, travel together through bootstrap / incremental / full
/// paths, and are meaningless apart.
struct IndexRequest {
    codebase: std::path::PathBuf,
    output_dir: std::path::PathBuf,
    graph_dir: std::path::PathBuf,
    manifest_path: std::path::PathBuf,
    options: indexer::IndexOptions,
    want_export: bool,
    want_bootstrap: bool,
    accept_stale: bool,
    want_full: bool,
    want_cochange: bool,
}

impl IndexRequest {
    /// Validates the caller's arguments and prepares the output directory.
    ///
    /// Touches the filesystem deliberately — hence `prepare`, not `parse`: the
    /// legacy artifact-dir migration (#195) must run before anything walks the
    /// tree, and `validate_graph_path_safe` must run before any destructive op
    /// on the derived `graph/` path (source: H4 fix).
    fn prepare(args: &serde_json::Map<String, Value>) -> Result<Self, String> {
        let path_str = args
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or("missing required field 'path'")?;
        let output_str = args
            .get("output_dir")
            .and_then(|v| v.as_str())
            .ok_or("missing required field 'output_dir'")?;
        let options = indexer::IndexOptions {
            language_filter: parse_language_filter(args)?,
            dependency_scope: parse_dependency_scope(args)?,
            exclude_dirs: parse_exclude_dirs(args)?,
            full_ast: parse_bool_arg(args, "full_ast", false)?,
        };
        let codebase = require_absolute(path_str, "path")?;
        if !codebase.exists() {
            return Err(format!("path does not exist: {}", codebase.display()));
        }
        let want_export = parse_bool_arg(args, "export_artifact", false)?;
        let want_bootstrap = parse_bool_arg(args, "bootstrap", false)?;
        if want_export {
            crate::runtime_policy::check_repo_mutation_allowed("export_artifact")?;
        }
        let output_dir = require_absolute(output_str, "output_dir")?;
        let graph_dir = output_dir.join("graph");
        validate_graph_path_safe(&graph_dir)?;
        crate::runtime_policy::check_output_outside_repo(&output_dir, &codebase)?;
        crate::runtime_policy::check_output_outside_repo(&graph_dir, &codebase)?;
        crate::runtime_policy::check_write_allowed(&graph_dir)?;
        if !crate::runtime_policy::is_read_only_repo() {
            artifact::migrate_legacy_dir(&codebase);
        }
        fs::create_dir_all(&output_dir).map_err(|e| format!("create output dir: {e}"))?;
        let manifest_path = indexer::manifest::manifest_path(&output_dir);
        Ok(IndexRequest {
            codebase,
            output_dir,
            graph_dir,
            manifest_path,
            options,
            want_export,
            want_bootstrap,
            accept_stale: parse_bool_arg(args, "accept_stale", false)?,
            // Issue #62: force a from-scratch rebuild even when an incremental
            // baseline exists (e.g. after changing the language filter or
            // dependency scope: the manifest records them since #443, but
            // this tool's incremental pass does not compare them).
            want_full: parse_bool_arg(args, "full", false)?,
            // Issue #58: mine git temporal coupling (FILE_CHANGES_WITH) after
            // indexing. Cheap (one bounded `git log`) and the architect agent
            // reads churning pairs straight from the graph.
            want_cochange: parse_bool_arg(args, "cochange", true)?,
        })
    }
}

/// Issue #62 incremental mode: when a prior local graph AND a readable file
/// manifest exist and the caller did not force `full`, re-index only the changed
/// files. `None` means "not applicable, or it failed" — a failure logs loudly
/// and the caller falls through to a full rebuild (§13 — no silent path).
fn try_incremental_index(req: &IndexRequest) -> Option<Value> {
    if req.want_full || !req.graph_dir.exists() {
        return None;
    }
    let prior = indexer::manifest::load(&req.manifest_path)?;
    match indexer::index_incremental(
        &req.codebase,
        &req.graph_dir,
        &req.manifest_path,
        &req.options,
        &prior,
    ) {
        Ok(inc) => {
            // `index_incremental` has already saved the refreshed manifest, so
            // `meta.json` lands last and names it (see write_graph_meta).
            let meta_err = write_graph_meta(&req.output_dir, &req.codebase).err();
            let mut resp = finish_incremental_response(
                inc,
                &req.graph_dir,
                &req.codebase,
                &req.manifest_path,
                req.want_export,
                req.want_cochange,
            );
            report_meta_error(&mut resp, meta_err);
            Some(resp)
        }
        Err(e) => {
            eprintln!("[ap] incremental index failed ({e}); falling back to a full re-index");
            None
        }
    }
}

/// Surfaces a failed `meta.json` write on the response instead of leaving the
/// caller believing a complete index landed.
///
/// The index itself DID succeed — the graph is the product — so this is a note
/// on an `ok` response rather than a failure. But the sidecar is what the
/// query-time staleness receipt reads, so a caller that does not learn it is
/// missing would go on trusting a receipt that has nothing to stand on
/// (fleet-watch#112 review round 5).
fn report_meta_error(response: &mut Value, err: Option<String>) {
    let Some(err) = err else { return };
    eprintln!("[ap] graph meta sidecar write failed (index succeeded): {err}");
    response["meta_write_error"] = json!(err);
}

/// Writes the three sidecars a completed full index leaves beside the graph,
/// and mines temporal coupling. (Its doc sat on `report_meta_error` until the
/// review of #478.)
///
/// Coverage goes first, as on analyze's full path (Claude review of #478): a
/// manifest saved after a failed coverage write carries no scope, so no
/// `analyze_codebase` reuses a graph whose report is missing, and no later
/// incremental pass can turn that missing report into a clean one.
///
/// ORDER IS LOAD-BEARING (fleet-watch#112 review round 4): the manifest is
/// written BEFORE `meta.json`, matching the incremental path, so `meta.json` is
/// the single commit point of an index and can record which manifest it
/// accompanies. Written the other way round — as this path did — a query-time
/// reader landing between the two got a fresh commit sha paired with the
/// previous manifest and called a just-rebuilt graph stale, in a plain
/// single-process run with no concurrent writer.
///
/// All three writes are best-effort: a failed sidecar costs the next run its
/// incremental baseline or an honesty signal, never this index.
fn persist_full_index_sidecars(
    req: &IndexRequest,
    result: &indexer::IndexResult,
    mut snapshot: indexer::manifest::FileManifest,
) -> (std::path::PathBuf, Value, Option<String>) {
    // Issue #57: the coverage-honesty sidecar (parse-incomplete, skipped, and
    // quarantined files).
    let coverage_path = indexer::coverage::coverage_path(&req.output_dir);
    let coverage_saved = match indexer::coverage::save(&coverage_path, &result.coverage) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("[ap] coverage sidecar write failed (index succeeded): {e}");
            false
        }
    };
    if !coverage_saved {
        snapshot.scope = None;
    }
    if let Err(e) = indexer::manifest::save(&req.manifest_path, &snapshot) {
        eprintln!("[ap] file manifest write failed (index succeeded): {e}");
    }
    // Records the absolute source root beside the graph; relative file paths
    // stay in the graph, and the root lets consumers rebuild absolute ones.
    let meta_err = write_graph_meta(&req.output_dir, &req.codebase).err();
    // Issue #58: full index → full re-mine of the co-change window.
    let cochange_summary = if req.want_cochange {
        run_cochange(
            &req.graph_dir,
            &req.codebase,
            &req.output_dir,
            cochange::Mode::Full,
        )
    } else {
        Value::Null
    };
    (coverage_path, cochange_summary, meta_err)
}

/// Issue #55: an explicit index is the single (best-ratio, zstd-9) export tier.
/// Failure to export is LOUD but non-fatal — the index itself succeeded.
fn attach_artifact_export(
    response: &mut Value,
    req: &IndexRequest,
    result: &indexer::IndexResult,
    coverage_path: &Path,
) {
    match artifact::export_artifact(
        &req.graph_dir,
        &req.codebase,
        result.node_count,
        result.edge_count,
        Some(&req.manifest_path),
        Some(coverage_path),
    ) {
        Ok(stats) => {
            response["artifact_path"] = json!(stats.artifact_path.to_string_lossy());
            response["artifact_compressed_bytes"] = json!(stats.compressed_bytes);
            response["artifact_original_bytes"] = json!(stats.original_bytes);
        }
        Err(e) => {
            eprintln!("[ap] artifact export failed (index succeeded): {e}");
            response["artifact_error"] = json!(e);
        }
    }
}

pub(crate) fn do_index_codebase(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let req = IndexRequest::prepare(args)?;

    // Issue #55/#62 bootstrap: when the caller opts in AND there is no local
    // graph yet, import the committed snapshot instead of cold-indexing. The
    // staleness contract lives in `attempt_bootstrap`; any path that does NOT
    // import falls through below carrying an assertable `bootstrap_skipped`.
    let mut bootstrap_skipped: Option<Value> = None;
    // A bootstrap that gave up leaves no graph to refresh (review of #543):
    // whatever it could not remove is never read as a prior local graph.
    let mut bootstrap_gave_up = false;
    if req.want_bootstrap && !req.graph_dir.exists() {
        match attempt_bootstrap(
            &req.codebase,
            &req.output_dir,
            &req.graph_dir,
            &req.manifest_path,
            req.accept_stale,
            &req.options,
        ) {
            BootstrapOutcome::Imported(resp) => return Ok(resp),
            BootstrapOutcome::Reindex(note) => {
                bootstrap_skipped = note;
                bootstrap_gave_up = true;
            }
        }
    }
    if !bootstrap_gave_up {
        if let Some(resp) = try_incremental_index(&req) {
            return Ok(resp);
        }
    }

    // lbug creates the database itself; a stale artifact from a prior run (a
    // directory OR a single-file db) must go first so it can initialise cleanly.
    // Review of #478: snapshot, release, forget the old sidecars, then remove
    // the old graph (`prepare_full_rebuild`), as analyze does.
    let snapshot =
        prepare_full_rebuild(&req.codebase, &req.output_dir, &req.graph_dir, &req.options)?;
    let result =
        indexer::index_codebase_with_language(&req.codebase, &req.graph_dir, &req.options)?;
    Ok(full_index_response(
        &req,
        &result,
        bootstrap_skipped,
        persist_full_index_sidecars(&req, &result, snapshot),
    ))
}

/// The `index_codebase` response for a completed full index, with the optional
/// sections a given call earns.
fn full_index_response(
    req: &IndexRequest,
    result: &indexer::IndexResult,
    bootstrap_skipped: Option<Value>,
    sidecars: (std::path::PathBuf, Value, Option<String>),
) -> Value {
    let (coverage_path, cochange_summary, meta_err) = sidecars;
    let mut response = json!({
        "stage": 3,
        "status": "ok",
        "tool": "index_codebase",
        "graph_path": result.graph_path.to_string_lossy(),
        "node_count": result.node_count,
        "edge_count": result.edge_count,
        "files_indexed": result.files_indexed,
        "elapsed_ms": result.elapsed_ms,
    });
    if !cochange_summary.is_null() {
        response["cochange"] = cochange_summary;
    }
    response["coverage"] = coverage_summary(&result.coverage);
    if let Some(note) = bootstrap_skipped {
        response["bootstrap_skipped"] = note;
    }
    if req.want_export {
        attach_artifact_export(&mut response, req, result, &coverage_path);
    }
    report_meta_error(&mut response, meta_err);
    response
}

/// Max example files listed per coverage kind in a tool response. The counts are
/// always exact; the example lists are capped so a repo with thousands of
/// parse-incomplete files cannot blow the MCP tool-result budget. The full lists
/// live in the `index_coverage.json` sidecar and are queryable via index_status.
// source: DeusData/codebase-memory-mcp mcp.c — coverage responses carry "counts
// plus a FEW EXAMPLES only", the complete lists queryable separately.
pub(crate) const COVERAGE_LIST_CAP: usize = 50;

/// The coverage-honesty caveat repeated on every surface that reports coverage
/// (issue #57), mirroring the reference's wording so agents never overtrust it.
// source: DeusData/codebase-memory-mcp mcp.c — "absence of a flag is NOT a
// completeness guarantee; prefer grep inside flagged ranges".
pub(crate) const COVERAGE_CAVEAT: &str = "Best-effort signal, NOT a completeness guarantee: \
    absence of a flag only means the indexer detected no gap (a file keyed to a \
    subtly wrong grammar can still parse 'clean'). 'parse_incomplete' files WERE \
    indexed but constructs inside the flagged line ranges MAY be missing from the \
    graph — prefer grep there. 'skipped'/'quarantined' files are NOT in the graph \
    at all. 'outside_build_targets' files (issue #284) WERE indexed — declarations \
    are in the graph — but sit outside every compiled Cargo target, so calls out of \
    them cannot be resolved by the language server. 'unlinked_file' files (issue \
    #292) are ones rust-analyzer itself reported as in no crate, checked only for \
    files an LSP pass opened. 'feature_gated' files (issue #291) WERE indexed and \
    sit inside a compiled target, but every `mod` declaration reaching them is \
    behind a `#[cfg]` false under the package's default features, so the default \
    build and the language server compile them out; the reason names the gate. \
    'cargo_attribution' (issue #316) says whether those two Cargo-derived buckets \
    carry information: 'known' (cargo metadata answered; empty means none found), \
    'unknown' (a Cargo.toml exists but cargo metadata failed or cargo is not on \
    PATH; empty means NOT DETERMINED, and 'detail' says why), 'not_applicable' \
    (no root Cargo.toml or no .rs file), or 'not_recorded' (a record older than \
    the field). \
    source: DeusData/codebase-memory-mcp coverage wording.";

// ---------------------------------------------------------------------------
// Stage 3a — index_status (issue #57 coverage surface)
// ---------------------------------------------------------------------------

pub(crate) fn run_index_status(arguments: &Value) -> Value {
    match do_index_status(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "stage": 3, "status": "error", "reason": "index_status_failed", "message": msg
        }),
    }
}

/// Reports a graph's indexing status: node/edge counts plus the coverage-honesty
/// report (issue #57) — files indexed, parse-incomplete (count + capped list with
/// ranges), and skipped/quarantined (count + list with reasons). This is the
/// authoritative coverage surface; the caveat states that absence of a flag is
/// not a completeness guarantee.
pub(crate) fn do_index_status(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let graph_str = args
        .get("graph_path")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'graph_path'")?;
    let graph_path = Path::new(graph_str);
    if !graph_path.exists() {
        return Err(format!("graph_path does not exist: {graph_str}"));
    }
    // index_status only reads (counts and cfg twin summary are MATCH queries),
    // so it reads through the cache's handle like the other read tools: a
    // handle held by a running request neither refuses it nor is evicted by it
    // (issue #379). A total that cannot be read is still an error, never zeros
    // that read as an empty graph (issue #361).
    let store = crate::graph_cache::open_cached(graph_path)
        .map_err(|e| format!("counts unavailable for {graph_str}: {e}"))?;
    let counts = store
        .graph_counts()
        .map_err(|e| format!("counts unavailable for {graph_str}: {e}"))?;
    let mut coverage = coverage_summary_for_graph(graph_path);
    let twins = crate::indexing_handlers_coverage::cfg_twin_status(&store);
    if let (Some((_, items)), Some(gated)) = (&twins, coverage.get_mut("feature_gated")) {
        gated["items"] = items.clone();
    }
    Ok(json!({
        "stage": 3,
        "status": "ok",
        "tool": "index_status",
        "graph_path": graph_str,
        "node_count": counts.nodes,
        "edge_count": counts.edges,
        "call_site_target_count": counts.call_site_targets,
        "coverage": coverage,
        "cfg_twins": twins.map(|(t, _)| t),
        "unresolved_call_sites": crate::indexing_handlers_coverage::unresolved_call_sites(&store),
    }))
}

#[cfg(test)]
#[path = "index_status_counts_tests.rs"]
mod index_status_counts_tests;

#[cfg(all(test, unix))]
mod read_only_symlink_tests {
    use super::*;

    #[test]
    fn handlers_refuse_symlinked_graph_or_search_index_pointing_into_repo() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let repo = tmp.path().join("repo");
        let out = tmp.path().join("external-out");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&out).unwrap();
        let inside = repo.join("target-dir");
        fs::create_dir_all(&inside).unwrap();

        let _guard = crate::runtime_policy::PolicyGuard::install(
            crate::runtime_policy::RuntimePolicy::from_args(&["--read-only-repo".to_string()])
                .expect("policy"),
        );

        let graph_link = out.join("graph");
        std::os::unix::fs::symlink(&inside, &graph_link).unwrap();
        let args = json!({
            "path": repo.to_string_lossy(),
            "output_dir": out.to_string_lossy(),
        });
        let err = do_index_codebase(&args).expect_err("index_codebase must refuse symlinked graph");
        assert!(err.contains("read_only_repo"), "got: {err}");
        let err = crate::analyze_handlers::do_analyze_codebase(&args)
            .expect_err("analyze_codebase must refuse symlinked graph");
        assert!(err.contains("read_only_repo"), "got: {err}");
        fs::remove_file(&graph_link).unwrap();

        let search_link = out.join("search_index");
        std::os::unix::fs::symlink(&inside, &search_link).unwrap();
        let err = crate::analyze_handlers::do_analyze_codebase(&args)
            .expect_err("analyze_codebase must refuse symlinked search_index");
        assert!(err.contains("read_only_repo"), "got: {err}");
    }
}

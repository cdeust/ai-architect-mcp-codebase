// indexer::full — the full index of a codebase: every file of the walk is read, parsed and stored, then the passes that
// need every File node run (loose links, infrastructure as code, Cargo facts), and the markers say what the graph
// covers.

use super::batch::SymbolBatch;
use super::coverage::{self, no_extraction_by_extension, CoverageCollector, CoverageReport};
use super::java_fact_coverage::java_facts_complete;
use super::pass_coverage::{
    iac_extracted_files, record_cargo_attributions, record_iac_gaps, record_outcome,
    record_unlinked,
};
use super::path_identity::{self, relative_path, require_path_identity};
use super::persist::{
    index_single_file, insert_ancestor_dirs, insert_dir_file_edge, insert_file_node, FileScope,
};
use super::walk::{collect_source_files, WalkOptions};
use super::{incremental, light_link, python_import_coverage, ts_import_coverage};
use super::{IndexOptions, IndexResult};
use crate::graph_store::GraphStore;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Indexes source files under `codebase_path` into a LadybugDB graph
/// at `graph_path`. Continues on per-file parse errors.
/// Convenience wrapper that auto-detects language by file extension.
#[allow(dead_code)]
pub fn index_codebase(codebase_path: &Path, graph_path: &Path) -> Result<IndexResult, String> {
    index_codebase_with_language(codebase_path, graph_path, &IndexOptions::default())
}

/// Indexes source files per `options` (language filter, dependency scope,
/// user directory exclusions — see `IndexOptions`).
///
/// `options.dependency_scope` controls dependency-directory ingestion (see
/// `DependencyScope`): `None` prunes build/dependency dirs; `PublicApi`
/// descends into them but persists only publicly visible symbols from files
/// under them; `Full` descends and persists everything. `options.exclude_dirs`
/// (issue #249) prunes user-specified directories independent of, and prior
/// to, that tier — it wins even under `Full`.
pub fn index_codebase_with_language(
    codebase_path: &Path,
    graph_path: &Path,
    options: &IndexOptions,
) -> Result<IndexResult, String> {
    let start = Instant::now();
    let store = GraphStore::open_or_create(graph_path)?;
    // An old graph directory keeps its tables (IF NOT EXISTS): refuse it with the
    // remedy up front (#353). A new directory has no `Function` table yet.
    let existing = store.has_node_table("Function")?;
    if existing {
        require_path_identity(&store)?;
    }
    store.create_schema()?;
    if existing {
        store.require_cfg_gate_metadata()?;
        store.require_code_context_metadata()?;
        store.require_body_kind_metadata()?;
        store.require_java_fact_columns()?;
        store.require_python_import_columns()?;
        store.require_ts_import_columns()?;
        store.require_value_read_column()?;
        store.require_http_contract_columns()?;
        store.require_crate_evidence_metadata()?;
    }
    // No current marker while this index runs: a failure leaves a graph that the
    // next incremental refresh refuses (#353).
    store.clear_canonical_marker()?;
    store.set_java_fact_form(false)?;
    store.set_java_fact_coverage(false)?;
    store.set_python_import_coverage(None)?;
    store.set_ts_import_coverage(None)?;
    // Likewise the call sites an earlier index left here: the rows marker written
    // at the end covers every row of the graph, so none may predate this index.
    store.clear_callsite_rows()?;

    // Coverage-honesty accounting (issue #57): note every File node, and record
    // the parse-incomplete / skipped / quarantined gaps as they occur. Created
    // before the walk so directories pruned by `exclude_dirs`/unreadable
    // permissions (issue #249) fold in immediately.
    let mut collector = CoverageCollector::default();
    let walk_opts = WalkOptions {
        language_filter: options.language_filter,
        dependency_scope: options.dependency_scope,
        exclude_dirs: options.exclude_dirs.clone(),
    };
    let walk_outcome = collect_source_files(codebase_path, walk_opts)?;
    for rel in &walk_outcome.excluded_dirs {
        collector.record_skipped(rel, coverage::USER_EXCLUDED.to_owned());
    }
    for rel in &walk_outcome.unreadable_dirs {
        collector.record_skipped(rel, coverage::UNREADABLE_WALK_DETAIL.to_owned());
    }
    // A directory the built-in policy refused to enter is recorded, not
    // forgotten. It is NOT a gap: `.git` and `target/` are declared policy, and
    // counting them would make every graph incomplete forever. It IS reported,
    // so a reader can see what the walk never read. source: ADR-9841.
    for (rel, reason) in &walk_outcome.pruned_dirs {
        collector.record_pruned(rel, reason);
    }
    let source_files = walk_outcome.files;
    let policy = options.parse_policy();
    // label_by_qn: qualified_name/id -> label, populated as nodes are created.
    // Used to resolve edge tables without probing the database.
    // source: Fermi audit — probe_node_label was firing up to 9 MATCH queries
    // per edge; the indexer already knows every node's label in memory.
    let mut label_by_qn: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    let mut dir_nodes_inserted = std::collections::HashSet::<PathBuf>::new();

    // Symbol nodes + edges accumulate here and flush in large batches; the
    // global id set dedups across the whole run so one duplicate id can never
    // abort a flush (it would take the whole batch down, not one file).
    let mut batch = SymbolBatch::default();
    let mut seen_node_ids = std::collections::HashSet::<(String, String)>::new();
    for file_path in &source_files {
        let rel = relative_path(codebase_path, file_path);
        let rel_str = path_identity::file_key(&rel);
        insert_ancestor_dirs(
            &store,
            &mut batch,
            codebase_path,
            file_path,
            &mut dir_nodes_inserted,
            &mut label_by_qn,
        )?;
        insert_file_node(&store, file_path, &rel_str)?;
        label_by_qn
            .entry(rel_str.to_string())
            .or_default()
            .insert("File".into());
        insert_dir_file_edge(&mut batch, &rel);
        // PublicApi tier: filter to public-visibility symbols only for files
        // under dependency directories. Project files are never restricted.
        // source: ADR-4253701 §Decision 1.
        let outcome = index_single_file(
            &store,
            &mut batch,
            file_path,
            &rel_str,
            &mut label_by_qn,
            &mut seen_node_ids,
            FileScope::of(policy, codebase_path, file_path),
        );
        record_outcome(&mut collector, &rel_str, outcome);
        // Flush once the batch is large enough to amortize the per-call cost,
        // bounding peak memory on large codebases.
        if batch.reaches_flush_threshold() {
            batch.flush(&store)?;
        }
    }
    batch.flush(&store)?;
    let files_indexed = collector.files_indexed();

    // All-file indexing post-pass: now that every File node exists, recover
    // the import/reference graph of files the AST parsers don't cover — .js
    // family (Imports_File_File) and markdown/shell doc/script cross-
    // references (References_File_File, issue #205). Forward-reference safe
    // (all File nodes present); best-effort (unresolved specifiers skipped).
    // source: all-file indexing.
    match light_link::link_loose_file_imports(&store, codebase_path, &source_files) {
        Ok(pass) => {
            if pass.edges > 0 {
                eprintln!(
                    "indexer: light-linked {} loose file imports/references (.js/.md/.sh)",
                    pass.edges
                );
            }
            record_unlinked(&mut collector, pass);
        }
        Err(e) => eprintln!("indexer: light-link pass skipped: {e}"),
    }

    // Infrastructure-as-code pass (issue #63): enrich the deployment surface with
    // IacResource/IacModule/IacImage nodes and their reference edges. Runs after
    // every File node exists (like light_link), so a manifest can point at
    // another file's node. Parse gaps flow into the same coverage sidecar as code
    // (issue #57 integration). A pass error is logged, never fatal — the code
    // graph is already complete.
    record_iac_gaps(&mut collector, &store, codebase_path, &source_files);

    // Cargo-target attribution pass (issue #284): flags every indexed `.rs`
    // file that sits outside every compiled Cargo target (a Kani proof
    // harness, a `fuzz/` dir excluded from the workspace, …). Runs last so a
    // stronger existing gap (parse_partial/skipped/quarantined, including one
    // the IaC pass just added) is never downgraded — `record_outside_targets`
    // is `or_insert`, see `coverage.rs`. The same `cargo metadata` map also
    // drives the feature-gated attribution (issue #291).
    let facts = record_cargo_attributions(&mut collector, codebase_path, &source_files);
    // The workspace's crate names, read by the resolver to accept a receiver
    // type named through a `use` (issues #348, #349 and #358); every `#[cfg]`
    // twin learns whether the default build compiles it (issue #353).
    let cargo_facts_digest = incremental::apply_cargo_facts(&store, &facts);

    store.write_canonical_marker()?;
    store.write_code_context_marker()?;
    store.write_body_kind_marker()?;
    store.write_callsite_rows_marker()?;
    store.write_crate_evidence_marker()?;
    store.write_value_reads_marker()?;
    let node_count = store.node_count()?;
    let edge_count = store.edge_count()?;
    let elapsed_ms = start.elapsed().as_millis() as u64;

    let mut coverage = CoverageReport::new("full", files_indexed);
    coverage.pruned_dirs = collector.pruned_dirs().clone();
    coverage.cargo_attribution = collector.cargo_attribution();
    coverage.files = collector.into_files();
    // Issue #447: which files got a File node and nothing else, by extension.
    let walked_rels: Vec<String> = source_files
        .iter()
        .map(|f| path_identity::repo_key(codebase_path, f))
        .collect();
    // Not recorded under a `language` filter: see `CoverageReport::no_extraction`.
    if options.language_filter.is_none() {
        let iac_extracted = iac_extracted_files(&store);
        coverage.no_extraction = Some(no_extraction_by_extension(
            walked_rels.iter().map(String::as_str),
            &iac_extracted,
        ));
    }

    store.set_java_fact_coverage(java_facts_complete(options, &coverage))?;
    store.set_python_import_coverage(
        python_import_coverage::unavailable_paths(options, &coverage)?.as_ref(),
    )?;
    store.set_ts_import_coverage(
        ts_import_coverage::unavailable_paths(options, &coverage)?.as_ref(),
    )?;
    store.set_java_fact_form(true)?;
    path_identity::write_marker(&store)?;

    Ok(IndexResult {
        graph_path: graph_path.to_path_buf(),
        node_count,
        edge_count,
        files_indexed,
        elapsed_ms,
        coverage,
        cargo_facts_digest,
    })
}

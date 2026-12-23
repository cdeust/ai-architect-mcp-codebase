// search::bm25 — Tantivy-backed BM25 full-text search index.
//
// Builds a Tantivy index over all symbol nodes extracted from the graph, PLUS
// (fleet-watch#112) the raw text of doc/prose files the parser does not turn
// into symbols at all (markdown, plain text, …) — those get a File-labeled
// document instead, carrying their content in `body`.
// Documents: qualified_name (stored+indexed — the KEY, stored verbatim),
// name (indexed, boosted 2x), label (stored), file_path (stored), body
// (indexed, never stored — a doc file's prose, or a symbol's tokenized
// qualified name).
//
// Field handles are resolved BY NAME from whichever schema is actually on
// disk, never by the ordinals `build_schema` assigns today — see
// `OpenedFields`. Ordinals are not stable across versions, and tantivy
// resolves them unchecked.
//
// Source: Tantivy 0.26 (quickwit-oss, MIT). BM25 scoring is Tantivy's
// default ranking model.

use std::path::Path;
use tantivy::{doc, Index, IndexWriter};

use super::qualified_name::file_path_of;
use crate::graph_store::{GraphStore, NODE_FILE};
use crate::indexer::source_text::{self, SourceText};

#[path = "bm25_schema.rs"]
mod schema;
#[cfg(test)]
pub(super) use schema::build_legacy_index;
pub use schema::indexes_doc_bodies;
// Re-exported, not merely imported: `search::bm25::build_schema` and
// `search::bm25::Bm25Fields` were `pub` before this PR, and Cargo.toml's
// [lib] section promises to "keep the Rust import path stable for workspace
// consumers and downstream users". Splitting this file into a private
// submodule narrowed both to crate-internal without anyone deciding to —
// a silent breaking change to a published path, inside a feature PR that
// had no business making one. The re-export restores the exact pre-PR
// surface; `tests/public_api_paths.rs` pins it from OUTSIDE the crate,
// where `pub(crate)` would not resolve.
use schema::OpenedFields;
pub use schema::{build_schema, Bm25Fields};

#[path = "bm25_query.rs"]
mod query;
#[cfg(test)]
pub(super) use query::query_index;
pub(super) use query::OpenIndex;

// ---------------------------------------------------------------------------
// Schema fields
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Index building
// ---------------------------------------------------------------------------

// The label set + probe ORDER both come from `search::SEARCHABLE_LABELS`. This
// file used to keep a verbatim copy, which the drift guard could not see: a
// label added to the shared const would silently stop being indexed here while
// every set-equality assertion still passed.
use super::SEARCHABLE_LABELS;

/// Builds a Tantivy BM25 index from all symbol nodes in the graph, plus
/// (fleet-watch#112) the content of doc/prose files under `codebase_root`
/// that carry no symbols at all — the parser never turns a README or a skill
/// definition into a Function/Struct/…, so without this pass their content
/// was simply absent from BM25, and a query whose only evidence lives in doc
/// prose returned nothing a code-symbol match could ever satisfy.
/// Writes the index to `index_dir`.
///
/// Idempotent: any prior contents of ``index_dir`` are removed before
/// the new index is created. Tantivy's ``Index::create_in_dir`` rejects
/// a directory that already holds an index (`Index already exists`),
/// so re-runs (e.g., ``analyze_codebase`` invoked with
/// ``force_reindex=true``) would otherwise fail. The BM25 index is a
/// derived artifact rebuilt from the live graph, so wiping is safe.
pub fn build_index(
    store: &GraphStore,
    index_dir: &Path,
    codebase_root: &Path,
) -> Result<usize, String> {
    crate::runtime_policy::check_write_allowed(index_dir)?;
    if index_dir.exists() {
        std::fs::remove_dir_all(index_dir).map_err(|e| format!("remove stale index dir: {e}"))?;
    }
    std::fs::create_dir_all(index_dir).map_err(|e| format!("create index dir: {e}"))?;

    let (schema, fields) = build_schema();
    let index = Index::create_in_dir(index_dir, schema)
        .map_err(|e| format!("tantivy create index: {e}"))?;
    let mut writer: IndexWriter = index
        .writer(50_000_000)
        .map_err(|e| format!("tantivy writer: {e}"))?;

    let mut doc_count = index_symbol_docs(store, &mut writer, &fields)?;
    doc_count += index_file_docs(store, &mut writer, &fields, codebase_root)?;

    writer
        .commit()
        .map_err(|e| format!("tantivy commit: {e}"))?;
    Ok(doc_count)
}

/// Indexes one document per symbol node, keyed by its `qualified_name` exactly
/// as the graph stores it. Returns how many were added.
///
/// Split out of [`build_index`] when fleet-watch#112's doc/prose pass made that
/// function two phases rather than one: symbol indexing reads the graph alone,
/// doc indexing reads the working tree, and they fail for different reasons.
///
/// `qualified_name` is STORED VERBATIM, and that is load-bearing rather than
/// cosmetic (review round 2, finding 2). What this field stores is the key
/// `query_index` returns, which `hybrid` uses as the RRF fusion key and
/// `enrich_symbol_hit` binds with `WHERE n.qualified_name = <key>`. Storing
/// `tokenize_symbol(qn)` here — as this file did — meant the key came back as
/// `"main rs handle tool call"`, which matches no row in the graph and equals
/// no key the vector retriever emits: BM25-only symbol hits silently failed to
/// enrich, and RRF could not fuse the two retrievers' lists because they were
/// keyed differently. Proven by execution, not inferred.
///
/// Recall does not pay for it. What the field INDEXES is still split: tantivy's
/// default tokenizer breaks on every non-alphanumeric character, so
/// `src/main.rs::handle_tool_call` yields the same terms `tokenize_symbol`
/// produced for it. The one thing that tokenizer cannot split is a camelCase
/// run, and that is covered twice over — `name` still carries the tokenized
/// symbol name on the 2x-boosted field, and `body` carries the tokenized
/// qualified name.
fn index_symbol_docs(
    store: &GraphStore,
    writer: &mut IndexWriter,
    fields: &Bm25Fields,
) -> Result<usize, String> {
    let mut doc_count = 0usize;
    for &label in SEARCHABLE_LABELS {
        let cypher = format!("MATCH (n:{label}) RETURN n.qualified_name, n.name, n.id");
        let qr = match store.execute_query(&cypher) {
            Ok(qr) => qr,
            Err(_) => continue,
        };
        for row in &qr.rows {
            if row.len() < 3 {
                continue;
            }
            let qn = &row[0];
            let name_val = &row[1];
            let file_path = file_path_of(qn).to_string();

            writer
                .add_document(doc!(
                    fields.qualified_name => qn.clone(),
                    fields.name => tokenize_symbol(name_val),
                    fields.label => label.to_string(),
                    fields.file_path => file_path,
                    fields.body => tokenize_symbol(qn),
                ))
                .map_err(|e| format!("tantivy add doc: {e}"))?;
            doc_count += 1;
        }
    }
    Ok(doc_count)
}

/// Indexes the full text of every `File` node of prose, read under the bound of
/// one source file (`indexer::source_text`, 1 MiB): the coverage report names a
/// file past it. Returns how many were added.
///
/// Two failure modes, deliberately separated (they used to share one
/// catch-all that reported a normal-looking zero):
///   * The `File` query itself failing — a schema rename, a database error —
///     is NOT a doc-coverage question and is propagated. Reporting "0 docs
///     indexed" for a broken query hides a broken index behind a plausible
///     number.
///   * One file being unreadable on disk (deleted, moved, permissions) does
///     not fail the whole build; it is skipped, and [`read_doc_body`] reports
///     it on stderr: an unreported skip would be indistinguishable from a doc
///     that simply did not match the query.
///
/// Fields follow the SAME convention as a symbol document, not a different one:
/// `qualified_name` stores the key verbatim — here the repo-relative path,
/// which is what `hybrid::enrich_file_hit` binds back to `File.id`. An earlier
/// revision of this comment described the raw-vs-tokenized split as a
/// deliberate File-only convention; it was not. Storing a tokenized key was a
/// defect on the symbol side (see [`index_symbol_docs`]), and describing it as
/// a convention documented that defect as intended. Both sides now store the
/// key verbatim and put the tokenized form in `body`.
fn index_file_docs(
    store: &GraphStore,
    writer: &mut IndexWriter,
    fields: &Bm25Fields,
    codebase_root: &Path,
) -> Result<usize, String> {
    let cypher = format!("MATCH (n:{NODE_FILE}) RETURN n.path, n.name, n.extension");
    let qr = store
        .execute_query(&cypher)
        .map_err(|e| format!("bm25 doc pass: query {NODE_FILE} nodes: {e}"))?;

    let mut doc_count = 0usize;
    for row in &qr.rows {
        if row.len() < 3 {
            continue;
        }
        let (path, name, extension) = (&row[0], &row[1], &row[2]);
        if !source_text::is_prose(extension) {
            continue;
        }
        let Some(body) = read_doc_body(&codebase_root.join(path), path) else {
            continue;
        };
        if body.trim().is_empty() {
            continue;
        }

        writer
            .add_document(doc!(
                fields.qualified_name => path.clone(),
                fields.name => tokenize_symbol(name),
                fields.label => NODE_FILE.to_string(),
                fields.file_path => path.clone(),
                fields.body => format!("{}\n{body}", tokenize_symbol(path)),
            ))
            .map_err(|e| format!("tantivy add doc (file body): {e}"))?;
        doc_count += 1;
    }
    Ok(doc_count)
}

/// The text of `abs_path`, or `None` when it is past the bound of one file or cannot be read. The bytes on disk
/// decide, never the `File.size_bytes` of the graph, which dates from the index: a document may have grown since.
fn read_doc_body(abs_path: &Path, rel_path: &str) -> Option<String> {
    let why = match source_text::read_prose(abs_path) {
        SourceText::Text(text) => return Some(text),
        SourceText::Oversized(size) => format!("{size} bytes"),
        SourceText::Unreadable(why) => why,
    };
    eprintln!("[ap] bm25: doc file not indexed ({rel_path}): {why}");
    None
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Tokenizes a symbol name for BM25 indexing/querying.
/// Splits on `_`, `::`, `/`, `.`, and camelCase boundaries.
/// "handle_tool_call" → "handle tool call"
/// "GraphStore" → "graph store"
/// "src/main.rs::handle_tool_call" → "src main rs handle tool call"
pub fn tokenize_symbol(s: &str) -> String {
    let mut tokens = Vec::new();
    // First split on :: / _ . /
    for part in s.split([':', '_', '/', '.']) {
        if part.is_empty() {
            continue;
        }
        // Split camelCase
        let mut current = String::new();
        for ch in part.chars() {
            if ch.is_uppercase() && !current.is_empty() {
                tokens.push(current.to_lowercase());
                current = String::new();
            }
            current.push(ch);
        }
        if !current.is_empty() {
            tokens.push(current.to_lowercase());
        }
    }
    tokens.join(" ")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "bm25_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "bm25_compat_tests.rs"]
mod compat_tests;

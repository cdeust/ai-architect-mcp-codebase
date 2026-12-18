//! Skipping resolve, cluster and the search index on an `analyze_codebase`
//! whose refresh changed nothing (issue #443).
//!
//! # Why
//!
//! A second `analyze_codebase` on an unchanged tree re-parsed nothing but
//! still resolved and clustered the whole graph: 4.76x faster than the first
//! call on ripgrep and 2.28x on this repository's `src/`, against the issue's
//! 5x (`benchmarks/incremental_speed`, `second_call`, #579). Resolve and
//! cluster were 65% and 98% of those second calls.
//!
//! # When the previous phases are reused
//!
//! A finished analysis writes a seal beside the graph (`graph_store::seal`)
//! recording what it ran over. The next call reads it before it opens the
//! graph, and reuses the resolve, cluster and search-index results only when
//! all of these hold:
//! 1. the seal is there: no tool opened the graph for writing since it was
//!    written (`GraphStore::open_or_create` withdraws it), and the analysis
//!    that wrote it finished every phase (it is written last);
//! 2. it was written by this server version, for the same `resolution_param`,
//!    and neither call is `lsp: true` nor this one `full: true`;
//! 3. `file_manifest.json` is byte for byte the one the seal names;
//! 4. this call's index phase reused the graph and its refresh touched no
//!    file (changed, added, deleted or renamed);
//! 5. that refresh wrote the same Cargo facts the sealed resolve ran against,
//!    and every write landed: a `Cargo.toml` edit moves them without moving a
//!    file the walk lists (`CargoFacts::digest`);
//! 6. the refreshed Python and TypeScript import coverage witnesses match the sealed ones:
//!    a competing package path can become unavailable without ever listing
//!    a changed source file;
//! 7. the search index still has the same files and bytes. Unlike graph
//!    writers, a moved or edited search index does not withdraw the seal.
//!
//! Otherwise the phases run as before. The seal is taken (read, then removed)
//! before phase 1, so an analysis that fails or is killed leaves none.

use super::index_phase::IndexPhase;
use super::AnalyzeRequest;
use crate::graph_store::seal::{seal_path, withdraw};
use crate::indexer::manifest::{
    hash_bytes, manifest_path, read_regular_capped, MAX_MANIFEST_BYTES,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

/// The seal's format; a seal of another version is not read.
// Revision 7 invalidates older caller import-context claims.
// Revision 8 also binds reuse to the independent TypeScript import witness.
// Revision 9 retires results before module-initialization proofs (#623).
// Revision 10 also refreshes old TypeScript module-decline reasons.
const SCHEMA: u64 = 10;

/// A seal holds five digests and three small blocks of counts: well under a
/// kilobyte. Over this bound it is not read, and the phases run.
const SEAL_MAX_BYTES: u64 = 64 << 10;

/// The results of the three derived phases, as the response reports them.
pub(super) struct Derived {
    pub(super) resolve: Value,
    pub(super) cluster: Value,
    pub(super) search_index: Value,
    /// Present only on reuse, after validation. Do not reread the same files
    /// on the final write, or bless a change since the validation.
    search_sha256: Option<String>,
}

impl Derived {
    /// The three phases' results, as the response reports them and the seal
    /// records them.
    pub(super) fn from_results(
        resolve_result: &crate::resolver::ResolutionResult,
        cluster_result: &crate::clustering::ClusteringResult,
        search_index_result: &crate::search::SearchIndexResult,
    ) -> Self {
        Derived {
            search_sha256: None,
            resolve: json!({
                "phase": "static",
                "total_edges": resolve_result.total_edges,
                "no_call_macro_sites": resolve_result.no_call_macro_sites,
                "resolution_rate": format!("{:.2}",
                    if resolve_result.total_refs > 0 {
                        resolve_result.total_edges as f64 / resolve_result.total_refs as f64
                    } else { 0.0 }),
            }),
            cluster: json!({
                "community_count": cluster_result.communities,
                "modularity": format!("{:.6}", cluster_result.modularity),
                "process_count": cluster_result.processes,
            }),
            search_index: json!({
                "bm25_doc_count": search_index_result.bm25_doc_count,
                "vector_doc_count": search_index_result.vector_doc_count,
                "elapsed_ms": search_index_result.elapsed_ms,
            }),
        }
    }
}

/// A seal that passed conditions 1 to 3; `reuse` checks 4 to 7.
pub(super) struct Prior {
    cargo_facts_sha256: String,
    python_import_coverage_sha256: String,
    ts_import_coverage_sha256: String,
    derived: Derived,
}

/// Reads the seal and removes it, before anything opens the graph. `Ok(None)`
/// when there is none or it does not match this call (conditions 1 to 3).
/// `Err` only when it cannot be removed: it would then outlive this call's
/// writes.
pub(super) fn take(req: &AnalyzeRequest) -> Result<Option<Prior>, String> {
    let bytes = read_regular_capped(&seal_path(&req.graph_dir), SEAL_MAX_BYTES);
    withdraw(&req.graph_dir)?;
    if req.want_full || req.enable_lsp {
        return Ok(None);
    }
    let Some(seal) = bytes.and_then(|(b, _)| serde_json::from_slice::<Value>(&b).ok()) else {
        return Ok(None);
    };
    let matches = seal["schema"].as_u64() == Some(SCHEMA)
        && seal["server_version"].as_str() == Some(env!("CARGO_PKG_VERSION"))
        && seal["resolution_param_bits"].as_u64() == Some(req.gamma.to_bits())
        && seal["manifest_sha256"].as_str().is_some()
        && seal["manifest_sha256"].as_str() == manifest_digest(req).as_deref();
    let facts = seal["cargo_facts_sha256"].as_str();
    let python = seal["python_import_coverage_sha256"].as_str();
    let ts = seal["ts_import_coverage_sha256"].as_str();
    let derived = derived_from(&seal);
    Ok(match (matches, facts, python, ts, derived) {
        (true, Some(facts), Some(python), Some(ts), Some(derived)) => Some(Prior {
            cargo_facts_sha256: facts.to_string(),
            python_import_coverage_sha256: python.to_string(),
            ts_import_coverage_sha256: ts.to_string(),
            derived,
        }),
        _ => None,
    })
}

/// Conditions 4 to 7: the sealed results, marked reused, or `None`.
pub(super) fn reuse(
    req: &AnalyzeRequest,
    prior: Option<Prior>,
    index: &IndexPhase,
) -> Option<Derived> {
    let prior = prior?;
    let unchanged = index.touched == Some(0);
    let same_facts = index.cargo_facts_digest.as_deref() == Some(&*prior.cargo_facts_sha256);
    let mut d = prior.derived;
    if !unchanged
        || !same_facts
        || python_import_coverage_digest(req, index)? != prior.python_import_coverage_sha256
        || ts_import_coverage_digest(req, index)? != prior.ts_import_coverage_sha256
        || d.search_sha256.as_ref()? != &search_digest(&index.graph_path)?
    {
        return None;
    }
    for block in [&mut d.resolve, &mut d.cluster, &mut d.search_index] {
        block["reused"] = json!(true);
    }
    Some(d)
}

fn python_import_coverage_digest(req: &AnalyzeRequest, index: &IndexPhase) -> Option<String> {
    let witness =
        crate::indexer::python_import_coverage::unavailable_paths(&req.options, &index.coverage);
    // The witness is already sorted, and JSON keeps disabled (null) separate
    // from complete with no unavailable paths ([]).
    serde_json::to_vec(&witness)
        .ok()
        .map(|bytes| hash_bytes(&bytes))
}

fn ts_import_coverage_digest(req: &AnalyzeRequest, index: &IndexPhase) -> Option<String> {
    let witness =
        crate::indexer::ts_import_coverage::unavailable_paths(&req.options, &index.coverage);
    serde_json::to_vec(&witness)
        .ok()
        .map(|bytes| hash_bytes(&bytes))
}

/// Writes the seal for a finished analysis. Call it last, once every handle on
/// the graph is closed. It writes nothing when the analysis cannot vouch for
/// what it ran over: an LSP pass, a sidecar that did not land, or Cargo facts
/// that were not all written. A failed write is logged: it only costs the next
/// call its reuse.
pub(super) fn write(
    req: &AnalyzeRequest,
    index: &IndexPhase,
    derived: &Derived,
    wrote_sidecars: bool,
) {
    if req.enable_lsp || !wrote_sidecars {
        return;
    }
    let (Some(facts), Some(manifest)) = (&index.cargo_facts_digest, manifest_digest(req)) else {
        return;
    };
    let Some(python) = python_import_coverage_digest(req, index) else {
        return;
    };
    let Some(ts) = ts_import_coverage_digest(req, index) else {
        return;
    };
    let Some(search) = derived
        .search_sha256
        .clone()
        .or_else(|| search_digest(&index.graph_path))
    else {
        return;
    };
    let strip = |v: &Value| {
        let mut v = v.clone();
        if let Some(o) = v.as_object_mut() {
            o.remove("reused");
        }
        v
    };
    let seal = json!({
        "schema": SCHEMA,
        "server_version": env!("CARGO_PKG_VERSION"),
        "resolution_param_bits": req.gamma.to_bits(),
        "manifest_sha256": manifest,
        "search_sha256": search,
        "cargo_facts_sha256": facts,
        "python_import_coverage_sha256": python,
        "ts_import_coverage_sha256": ts,
        "resolve": strip(&derived.resolve),
        "cluster": strip(&derived.cluster),
        "search_index": strip(&derived.search_index),
    });
    let path = seal_path(&req.graph_dir);
    if let Err(e) = crate::atomic_file::write_json_atomic(&path, &seal) {
        eprintln!("[ap] analysis seal {} not written: {e}", path.display());
    }
}

/// SHA-256 of `file_manifest.json`, under the bound `manifest::load` applies:
/// a manifest it would not load never seals.
fn manifest_digest(req: &AnalyzeRequest) -> Option<String> {
    read_regular_capped(&manifest_path(&req.output_dir), MAX_MANIFEST_BYTES)
        .map(|(bytes, _)| hash_bytes(&bytes))
}

/// The graph store already withdraws the seal before every graph write.
/// Only the separately persisted search index needs a content fingerprint.
/// Use raw path bytes, sorted and length-prefixed, plus a fixed-size digest
/// per file. Missing, unreadable or non-regular entries preclude reuse.
fn search_digest(graph: &Path) -> Option<String> {
    let root = crate::search::resolve_search_index_dir(graph)?;
    let mut pending = vec![root.clone()];
    let mut files = Vec::new();
    while let Some(path) = pending.pop() {
        let kind = std::fs::symlink_metadata(&path).ok()?.file_type();
        if kind.is_dir() {
            for entry in std::fs::read_dir(path).ok()? {
                pending.push(entry.ok()?.path());
            }
        } else if kind.is_file() {
            files.push(path);
        } else {
            return None;
        }
    }
    if files.is_empty() {
        return None;
    }
    files.sort_unstable();
    let mut records = Vec::new();
    let mut buffer = vec![0_u8; 1 << 16];
    for path in files {
        let name = path
            .strip_prefix(&root)
            .ok()?
            .as_os_str()
            .as_encoded_bytes();
        records.extend_from_slice(&(name.len() as u64).to_le_bytes());
        records.extend_from_slice(name);
        let mut file = std::fs::File::open(path).ok()?;
        let mut hasher = Sha256::new();
        loop {
            let n = file.read(&mut buffer).ok()?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        records.extend_from_slice(&hasher.finalize());
    }
    Some(hash_bytes(&records))
}

fn derived_from(seal: &Value) -> Option<Derived> {
    let block = |key: &str| seal.get(key).filter(|v| v.is_object()).cloned();
    Some(Derived {
        search_sha256: Some(seal["search_sha256"].as_str()?.to_owned()),
        resolve: block("resolve")?,
        cluster: block("cluster")?,
        search_index: block("search_index")?,
    })
}

#[cfg(test)]
#[path = "seal_tests.rs"]
mod tests;

// prd_input — Stage 4: bundle verified finding + graph intel into a single
// artifact for the PRD generator (TypeScript) to consume.
//
// Read-only with respect to the graph. Writes one JSON artifact under
// <output_dir>/runs/<run_id>/findings/<finding_id>/stage-4.prd_input.json
// and updates <output_dir>/runs/<run_id>/index.json with stage4 markers.
//
// Pipeline:
//   1. Load stage-2.verified.json   (must have verified:true) — finding mode
//      only; feature mode has no stage-2 gate (see `matching` module note).
//   2. Load stage-1.refined.json    (for title/description — the verified
//      receipt intentionally omits the finding body per stage-2.md §5.3)
//   3. Extract backtick-verbatim identifiers + tokenize the remaining text
//      (see `matching` module for the exact/lexical classification that
//      fixes issue #14's false-positive grounding).
//   4. Search + classify → `matched_symbols` (verbatim/exact-name, verified
//      grounding) and `candidate_symbols` (lexical-only, exposed with score,
//      never treated as verified).
//   5. For each matched/candidate symbol load 1-hop context (community,
//      procs, calls, called_by, uses).
//   6. Write artifact + update index.
//
// source: stages/stage-2.md §5.3 (verified schema), stage-1.md §4.2
// (refined schema). The symbol-search-from-description pattern is the
// explicit spec for stage 4 (see the architect's brief embedded in
// docs/stage-4-spec when it lands). Match-mode classification: issue #14
// root-cause discussion, see `matching` module doc comment.

mod artifact;
pub mod matching;
mod page;
mod paths;
mod references;
mod resolution;

use crate::graph_store::GraphStore;
use crate::search;
use artifact::{build_artifact, ArtifactInputs};
pub use page::{for_page, page, ContextPage};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

// source: stage-4 brief — preparer schema version. "1.0.0" = first release.
// Bumped to "1.1.0" by issue #14: matched_symbols now carries match_mode +
// confidence (additive fields, old consumers unaffected), and a new
// candidate_symbols array separates lexical-only hits from verified
// grounding. Bumped to "1.2.0" by issue #18: prd_context now carries
// `search_backend` ("hybrid" | "substring_fallback"), additive, reporting
// whether the hybrid BM25/vector index was actually used for this run — no
// field was removed or renamed either time. Bumped to "1.3.0": prd_context
// carries `matched_paths` and `unresolved_references`, additive, so that each
// explicit reference is either proven or named with its reason. Bumped to
// "1.4.0" (ADR-0061): every reference is resolved whatever their number, so
// the reasons `over_limit` and `too_many_references` are gone; `candidate_terms`
// is added; the answer goes out in pages.
pub const PREPARER_VERSION: &str = "1.4.0";

// source: stage-4 brief — artifact filename (mirrors stage-1/2 conventions).
pub const PRD_INPUT_FILE_NAME: &str = "stage-4.prd_input.json";

// ---------------------------------------------------------------------------
// Public result types
// ---------------------------------------------------------------------------

/// Outcome of a successful prepare_prd_input run. Drives the MCP receipt.
pub struct PrdInputOutcome {
    pub artifact_path: PathBuf,
    pub prepared_at: String,
    /// Count of trustworthy (verbatim/exact-name) matches — the same set
    /// written to `prd_context.matched_symbols`.
    pub matched_symbol_count: usize,
    /// Count of lexical-only hits — the same set written to
    /// `prd_context.candidate_symbols`. Never counted as verified grounding.
    pub candidate_symbol_count: usize,
    pub impacted_community_count: usize,
    pub impacted_process_count: usize,
    /// The whole grounding payload (matched_symbols / candidate_symbols /
    /// impacted_communities / impacted_processes / graph_stats), as the
    /// artifact holds it. [`page`] cuts it to the size of an MCP answer.
    pub prd_context: Value,
}

/// Arguments already validated by the handler in main.rs.
///
/// Two modes:
///  * Finding mode  — `finding_id: Some` → bundle a VERIFIED stage-2 finding
///    (the original Stage-4 contract; enforces the verified gate).
///  * Feature mode  — `finding_id: None` + `feature_description: Some` → ground
///    a free-text feature directly on the code graph (no stage-2 gate), so the
///    PRD generator can prepare input from intent alone. Same search/enrich
///    path; writes under `runs/<run_id>/features/<slug>/`.
pub struct PrdInputArgs {
    pub run_id: String,
    pub finding_id: Option<String>,
    pub feature_description: Option<String>,
    pub output_dir: PathBuf,
    pub graph_path: PathBuf,
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

/// Resolves the working dir + summary + verified receipt for whichever mode
/// `args` selects. Both modes converge on the SAME search/enrich/artifact
/// path in `prepare` below — this function's only job is to produce the
/// three pieces that path needs, however each mode obtains them.
fn resolve_mode(
    args: &PrdInputArgs,
    prepared_at: &str,
) -> Result<(PathBuf, FindingSummary, VerifiedReceipt), String> {
    match (&args.finding_id, &args.feature_description) {
        (Some(_), _) => {
            // Finding mode — enforce the verified stage-2 gate.
            let finding_dir = finding_dir_for(args);
            let verified = load_verified(&finding_dir)?;
            let summary = load_finding_summary(&finding_dir)?;
            Ok((finding_dir, summary, verified))
        }
        (None, Some(desc)) => {
            // Feature mode — synthesize a summary from intent, no stage-2 gate.
            let desc = desc.trim();
            if desc.is_empty() {
                return Err("feature_description_empty".into());
            }
            let summary = synth_summary_from_description(desc);
            let verified = VerifiedReceipt {
                finalized_at: prepared_at.to_string(),
                stage1_refined_path: String::new(),
                verified: true,
            };
            Ok((
                feature_dir_for(args, &summary.finding_id),
                summary,
                verified,
            ))
        }
        (None, None) => Err(
            "prepare_prd_input: provide either finding_id (finding mode) \
             or feature_description (feature mode)"
                .into(),
        ),
    }
}

/// Runs stage 4 end to end (finding mode OR feature-description mode).
pub fn prepare(args: &PrdInputArgs, prepared_at: String) -> Result<PrdInputOutcome, String> {
    let (out_dir, summary, verified) = resolve_mode(args, &prepared_at)?;

    let store = GraphStore::open_or_create(&args.graph_path)?;
    let stats = collect_graph_stats(&store);
    let (found, search_backend) = resolve_and_match(&store, args, &summary)?;
    // Impacted communities/processes are derived ONLY from trustworthy
    // matches — folding in lexical-only candidates would leak the same
    // false-positive grounding into the impact-analysis fields (issue #14).
    let impacted_communities = matching::dedup_keys(&found.matched, |s| s.community_id.clone());
    let impacted_processes = matching::impacted_processes_from_symbols(&found.matched);
    let artifact = build_artifact(&ArtifactInputs {
        args,
        verified: &verified,
        summary: &summary,
        prepared_at: &prepared_at,
        found: &found,
        impacted_communities: &impacted_communities,
        impacted_processes: &impacted_processes,
        stats: &stats,
        search_backend,
    });
    let artifact_path = out_dir.join(PRD_INPUT_FILE_NAME);
    write_json(&artifact_path, &artifact)?;
    // index.json is a finding-run artifact; only update it in finding mode.
    if args.finding_id.is_some() {
        update_index(args, &prepared_at)?;
    }
    let prd_context = artifact.get("prd_context").cloned().unwrap_or(Value::Null);
    Ok(PrdInputOutcome {
        artifact_path,
        prepared_at,
        matched_symbol_count: found.matched.len(),
        candidate_symbol_count: found.candidates.len(),
        impacted_community_count: impacted_communities.len(),
        impacted_process_count: impacted_processes.len(),
        prd_context,
    })
}

/// Resolves the search-index directory for `graph_path` and the label that
/// describes which scorer `match_text` will use as a result
/// (issue #18: resolve the SAME directory Stage 3d's `search_codebase`
/// resolves — `search::resolve_search_index_dir` — instead of always
/// passing `index_dir: None`, which made prepare_prd_input run the
/// substring-fallback scorer even when a hybrid BM25/vector index existed
/// next to `graph_path`, capping recall at the weakest matcher
/// unconditionally). The fallback is deliberate and always logged — never
/// silent (an unlogged silent fallback is the same class of bug as the
/// FlashRank incident: a degraded path masquerading as the real one).
fn resolve_search_backend(graph_path: &Path) -> (Option<PathBuf>, &'static str) {
    let search_index_dir = search::resolve_search_index_dir(graph_path);
    if search_index_dir.is_some() {
        (search_index_dir, "hybrid")
    } else {
        eprintln!(
            "[ap] prepare_prd_input: no search_index found next to {} — \
             falling back to substring search (run analyze_codebase, which \
             builds the index after clustering, to enable hybrid BM25/vector \
             ranking)",
            graph_path.display()
        );
        (None, "substring_fallback")
    }
}

/// Resolves the search backend for `args.graph_path` and runs
/// `match_text` against it, returning the match outcome alongside
/// the backend label `build_artifact` reports. Bundled into one helper
/// (review follow-up on issue #18) so `prepare` stays under
/// coding-standards.md §4.2's 50-line function cap.
fn resolve_and_match(
    store: &GraphStore,
    args: &PrdInputArgs,
    summary: &FindingSummary,
) -> Result<(matching::MatchOutcome, &'static str), String> {
    let (search_index_dir, search_backend) = resolve_search_backend(&args.graph_path);
    // A feature title is a truncated copy and can cut an identifier in half.
    let title = if args.feature_description.is_some() {
        ""
    } else {
        &summary.title
    };
    let outcome = matching::match_text(
        store,
        title,
        &summary.description,
        search_index_dir.as_deref(),
    )?;
    Ok((outcome, search_backend))
}

fn finding_dir_for(args: &PrdInputArgs) -> PathBuf {
    args.output_dir
        .join("runs")
        .join(&args.run_id)
        .join("findings")
        .join(args.finding_id.as_deref().unwrap_or("unknown"))
}

/// Feature-mode working dir: runs/<run_id>/features/<slug>/.
fn feature_dir_for(args: &PrdInputArgs, slug: &str) -> PathBuf {
    args.output_dir
        .join("runs")
        .join(&args.run_id)
        .join("features")
        .join(slug)
}

/// Builds a synthetic finding summary from a free-text feature description.
/// finding_id is a stable slug of the description; title is its first line.
fn synth_summary_from_description(desc: &str) -> FindingSummary {
    let title_line = desc.lines().next().unwrap_or(desc).trim();
    let title: String = title_line.chars().take(80).collect();
    FindingSummary {
        finding_id: slugify(desc),
        title,
        description: desc.to_string(),
        relevance_category: "feature".to_string(),
    }
}

/// The length of a readable slug, well under the 255 bytes of a file name.
/// source: getconf NAME_MAX on Linux and macOS, 255.
const SLUG_CHARS: usize = 48;

/// Filesystem-safe, deterministic slug for a feature description. Two texts never share one: a slug that says less
/// than its text ends with the start of the text's SHA-256.
fn slugify(text: &str) -> String {
    let words = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty());
    let slug = words.collect::<Vec<_>>().join("-").to_ascii_lowercase();
    if slug == text && slug.len() <= SLUG_CHARS {
        return format!("feature-{slug}");
    }
    let digest = Sha256::digest(text.as_bytes());
    let digest: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let start: String = slug.chars().take(SLUG_CHARS).collect();
    format!("feature-{}-{digest}", start.trim_matches('-')).replace("--", "-")
}

// ---------------------------------------------------------------------------
// Stage-2 verified loader — enforces `verified: true` gate
// ---------------------------------------------------------------------------

struct VerifiedReceipt {
    finalized_at: String,
    stage1_refined_path: String,
    verified: bool,
}

fn load_verified(finding_dir: &Path) -> Result<VerifiedReceipt, String> {
    let path = finding_dir.join("stage-2.verified.json");
    if !path.exists() {
        return Err("stage_2_not_verified: stage-2.verified.json missing".into());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("stage_2_not_verified: read {:?}: {}", path, e))?;
    let v: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("stage_2_not_verified: parse {:?}: {}", path, e))?;
    let verified = v.get("verified").and_then(|x| x.as_bool()).unwrap_or(false);
    if !verified {
        return Err("stage_2_not_verified: verified flag is false".into());
    }
    Ok(VerifiedReceipt {
        finalized_at: v
            .get("finalized_at")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        stage1_refined_path: v
            .get("stage1_refined_path")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        verified,
    })
}

// ---------------------------------------------------------------------------
// Stage-1 refined loader — pulls title/description for summary+tokenization
// ---------------------------------------------------------------------------

struct FindingSummary {
    finding_id: String,
    title: String,
    description: String,
    relevance_category: String,
}

fn load_finding_summary(finding_dir: &Path) -> Result<FindingSummary, String> {
    let path = finding_dir.join("stage-1.refined.json");
    if !path.exists() {
        return Err(format!(
            "stage_1_refined_missing: {} not found",
            path.display()
        ));
    }
    let raw =
        fs::read_to_string(&path).map_err(|e| format!("stage_1_refined_unreadable: {}", e))?;
    let v: Value =
        serde_json::from_str(&raw).map_err(|e| format!("stage_1_refined_corrupt: {}", e))?;
    let extracted = v.get("extracted").cloned().unwrap_or(Value::Null);
    let finding_id = str_field(&extracted, "finding_id");
    let title = str_field(&extracted, "title");
    let description = str_field(&extracted, "description");
    let relevance_category = str_field(&extracted, "relevance_category");
    Ok(FindingSummary {
        finding_id,
        title,
        description,
        relevance_category,
    })
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

// ---------------------------------------------------------------------------
// Graph stats — cheap sanity counts for the PRD generator
// ---------------------------------------------------------------------------

struct GraphStats {
    nodes: u64,
    edges: u64,
    communities: u64,
    processes: u64,
}

fn collect_graph_stats(store: &GraphStore) -> GraphStats {
    let nodes = store.node_count().unwrap_or(0);
    let edges = store.edge_count().unwrap_or(0);
    let communities = count_label(store, "Community");
    let processes = count_label(store, "Process");
    GraphStats {
        nodes,
        edges,
        communities,
        processes,
    }
}

fn count_label(store: &GraphStore, label: &str) -> u64 {
    let cypher = format!("MATCH (n:{label}) RETURN count(n)");
    match store.execute_query(&cypher) {
        Ok(qr) => qr
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0),
        Err(_) => 0,
    }
}

// ---------------------------------------------------------------------------
// Filesystem writes
// ---------------------------------------------------------------------------

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    crate::atomic_file::write_json_atomic(path, value)?;
    Ok(())
}

/// Updates `<output_dir>/runs/<run_id>/index.json` with stage-4 markers.
/// Preserves all existing fields — stage-4 only appends two top-level keys.
fn update_index(args: &PrdInputArgs, prepared_at: &str) -> Result<(), String> {
    let index_path = args
        .output_dir
        .join("runs")
        .join(&args.run_id)
        .join("index.json");
    if !index_path.exists() {
        return Ok(());
    }
    let raw = fs::read_to_string(&index_path).map_err(|e| format!("read index: {}", e))?;
    let mut v: Value = serde_json::from_str(&raw).map_err(|e| format!("parse index: {}", e))?;
    if let Some(obj) = v.as_object_mut() {
        obj.insert(
            "stage4_prepared_at".into(),
            Value::String(prepared_at.to_string()),
        );
        let rel = format!(
            "findings/{}/{}",
            args.finding_id.as_deref().unwrap_or("unknown"),
            PRD_INPUT_FILE_NAME
        );
        obj.insert("stage4_path".into(), Value::String(rel));
    }
    crate::atomic_file::write_json_atomic(&index_path, &v)
        .map_err(|e| format!("write index: {}", e))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Tests — pure helpers that don't need a graph
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

// runner.rs — black-box MCP invocation + per-query dispatch.
//
// Architecture: harness spawns one MCP process per corpus, drives it over
// stdio JSON-RPC, and keeps it alive across all queries for that corpus.
// Pipeline per corpus:
//   1. indexCodebase into a tempdir graph
//   2. resolveGraph
//   3. clusterGraph
//   4. for each label: call the tool, capture JSON, score
//
// We DO NOT link against the main crate.  The binary is a black-box
// consumer of its own published MCP surface.

use crate::answers::score_response;
use crate::client::McpClient;
use crate::corpora::{CorpusConfig, GroundTruthLabel, FIXTURE_PATH_KEYS};
use crate::queries;
use crate::scoring::{self, ScoreType};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Outcome of running one corpus through the harness.
#[derive(Debug, Clone)]
pub struct CorpusRun {
    pub name: String,
    pub language: String,
    pub per_query_scores: HashMap<String, f64>,
    pub per_query_samples: HashMap<String, usize>,
    pub per_query_elapsed_ms: HashMap<String, u128>,
    pub end_result_score: f64,
    pub index_elapsed_ms: u128,
    pub labels_run: usize,
    pub labels_skipped: usize,
    pub setup_error: Option<String>,
    /// Ground-truth references whose source-file path no longer exists under
    /// the corpus tree (issue #132). Non-empty means the corpus is scoring
    /// against deleted symbols; the harness fails loudly instead of letting
    /// those silently score 0.
    pub stale_ground_truth: Vec<String>,
}

/// Run one full corpus.  Returns a CorpusRun even on failure — the
/// setup_error field explains what happened.
pub fn run_corpus(corpus: &CorpusConfig, binary: &Path) -> CorpusRun {
    let mut run = empty_run(corpus);
    run.stale_ground_truth = report_stale_ground_truth(corpus);
    let mut session = match open_session(corpus, binary) {
        Ok(s) => s,
        Err(e) => {
            run.setup_error = Some(e);
            return run;
        }
    };
    run.index_elapsed_ms = session.index_elapsed_ms;
    score_labels(&mut session, corpus, &mut run);
    let mut weights = queries::weights();
    weights.retain(|query, _| !corpus.not_in_language.contains_key(query));
    for (query, reason) in &corpus.not_in_language {
        eprintln!("[bench] {} leaves {query} out: {reason}", corpus.name);
    }
    run.end_result_score = scoring::weighted_mean(&run.per_query_scores, &weights);
    run
}

fn empty_run(corpus: &CorpusConfig) -> CorpusRun {
    CorpusRun {
        name: corpus.name.clone(),
        language: corpus.language.clone(),
        per_query_scores: HashMap::new(),
        per_query_samples: HashMap::new(),
        per_query_elapsed_ms: HashMap::new(),
        end_result_score: 0.0,
        index_elapsed_ms: 0,
        labels_run: 0,
        labels_skipped: 0,
        setup_error: None,
        stale_ground_truth: Vec::new(),
    }
}

/// Ground-truth staleness guard (issue #132): detect labels that reference
/// deleted source files BEFORE scoring, so their zeros are never mistaken
/// for a retrieval regression. Loud + enumerated, per query.
fn report_stale_ground_truth(corpus: &CorpusConfig) -> Vec<String> {
    let stale = crate::corpora::stale_ground_truth(&corpus.source_path, &corpus.labels);
    for rel in &stale {
        eprintln!(
            "[bench][STALE GROUND TRUTH] corpus={}: references deleted source path {:?} \
             (this expectation silently scores 0 — fix or remove the label)",
            corpus.name, rel
        );
    }
    stale
}

/// One MCP process with the corpus indexed, resolved and clustered. The
/// tempdir is held so the graph outlives every query of the corpus.
struct Session {
    _tmp: tempfile::TempDir,
    client: McpClient,
    graph_path: PathBuf,
    index_elapsed_ms: u128,
}

fn open_session(corpus: &CorpusConfig, binary: &Path) -> Result<Session, String> {
    let tmp = tempfile::tempdir().map_err(|e| format!("tempdir: {e}"))?;
    let output_dir = tmp.path().join("out");
    std::fs::create_dir_all(&output_dir).map_err(|e| format!("create output dir: {e}"))?;
    let graph_path = output_dir.join("graph");
    let mut client = McpClient::spawn(binary).map_err(|e| format!("spawn mcp: {e}"))?;
    client
        .initialize()
        .map_err(|e| format!("initialize: {e}"))?;

    let started = Instant::now();
    index_corpus(&mut client, &corpus.source_path, &output_dir)
        .map_err(|e| format!("index_codebase: {e}"))?;
    let index_elapsed_ms = started.elapsed().as_millis();

    let graph_arg = json!({"graph_path": graph_path.to_string_lossy()});
    for step in ["resolve_graph", "cluster_graph"] {
        let answer = client.answer(step, &graph_arg)?;
        succeeded(&answer).map_err(|e| format!("{step}: {e}"))?;
    }
    Ok(Session {
        _tmp: tmp,
        client,
        graph_path,
        index_elapsed_ms,
    })
}

/// Score every label, then store the per-query mean, sample count and time.
fn score_labels(session: &mut Session, corpus: &CorpusConfig, run: &mut CorpusRun) {
    let mut sums: HashMap<String, f64> = HashMap::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut elapsed: HashMap<String, u128> = HashMap::new();
    for label in &corpus.labels {
        let Some(spec) = queries::lookup(&label.query_id) else {
            run.labels_skipped += 1;
            continue;
        };
        let start = Instant::now();
        let score = score_label(session, corpus, spec.tool, spec.score_type, label);
        let dt = start.elapsed().as_millis();
        *sums.entry(label.query_id.clone()).or_insert(0.0) += score;
        *counts.entry(label.query_id.clone()).or_insert(0) += 1;
        *elapsed.entry(label.query_id.clone()).or_insert(0) += dt;
        run.labels_run += 1;
    }
    for (q, total) in &sums {
        let n = counts.get(q).copied().unwrap_or(1).max(1);
        run.per_query_scores.insert(q.clone(), total / n as f64);
        run.per_query_samples.insert(q.clone(), n);
        if let Some(e) = elapsed.get(q) {
            run.per_query_elapsed_ms.insert(q.clone(), *e);
        }
    }
}

/// One label's score; a dispatch error is reported and scores 0.
fn score_label(
    session: &mut Session,
    corpus: &CorpusConfig,
    tool: &str,
    score_type: ScoreType,
    label: &GroundTruthLabel,
) -> f64 {
    let dispatched = dispatch_label(
        &mut session.client,
        &session.graph_path,
        &corpus.corpus_dir,
        tool,
        score_type,
        label,
    );
    dispatched.unwrap_or_else(|e| {
        eprintln!(
            "[bench] {}/{}: dispatch error: {}",
            corpus.name, label.query_id, e
        );
        0.0
    })
}

/// Index a source tree via MCP.  Returns Err if the tool's response
/// indicates failure.  The output_dir must contain `graph/` on success.
fn index_corpus(client: &mut McpClient, source: &Path, output_dir: &Path) -> Result<(), String> {
    let payload = client.answer(
        "index_codebase",
        &json!({
            "path": source.to_string_lossy(),
            "output_dir": output_dir.to_string_lossy(),
        }),
    )?;
    succeeded(&payload)
}

fn succeeded(payload: &Value) -> Result<(), String> {
    match payload["status"].as_str() {
        Some("ok") => Ok(()),
        _ => Err(format!("the answer is no success: {payload}")),
    }
}

/// Dispatches one label: calls the right tool with the right args, passes
/// the response to the right scorer.
fn dispatch_label(
    client: &mut McpClient,
    graph_path: &Path,
    corpus_dir: &Path,
    tool: &str,
    score_type: ScoreType,
    label: &GroundTruthLabel,
) -> Result<f64, String> {
    let graph = graph_path.to_string_lossy().to_string();
    let args = build_tool_args(tool, &graph, corpus_dir, &label.input)?;
    let payload = match score_type {
        // It reads the first result alone.
        ScoreType::ExactMatch => client.answer(tool, &args)?,
        _ => client.whole_answer(tool, &args)?,
    };
    score_response(tool, score_type, &payload, &label.expected)
}

/// Assemble MCP tool args from the label's `input` plus graph_path.
fn build_tool_args(
    tool: &str,
    graph_path: &str,
    corpus_dir: &Path,
    input: &Value,
) -> Result<Value, String> {
    let mut obj = serde_json::Map::new();
    obj.insert("graph_path".to_string(), json!(graph_path));
    if let Some(input_obj) = input.as_object() {
        for (k, v) in input_obj {
            if FIXTURE_PATH_KEYS.contains(&k.as_str()) {
                if let Some(rel) = v.as_str() {
                    let resolved = resolve_fixture_path(corpus_dir, rel)?;
                    obj.insert(k.clone(), json!(resolved));
                    continue;
                }
            }
            obj.insert(k.clone(), v.clone());
        }
    }
    // Tool-specific: query_graph needs `query`, not `qualified_name`.
    // The label author is responsible for providing `query` when the tool
    // is query_graph; we just pass through.
    let _ = tool;
    Ok(Value::Object(obj))
}

/// Resolve a fixture-file reference against the corpus directory. Absolute
/// paths pass through unchanged (so a caller who genuinely needs one can
/// still supply it); relative paths are joined to `corpus_dir` and must
/// exist on disk — a dangling reference is a stale-label bug and must fail
/// loudly here, not as a downstream tool error with no context.
fn resolve_fixture_path(corpus_dir: &Path, rel: &str) -> Result<String, String> {
    let candidate = Path::new(rel);
    let resolved = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        corpus_dir.join(candidate)
    };
    let canonical = resolved
        .canonicalize()
        .map_err(|e| format!("fixture path {:?} (resolved from {:?}): {e}", resolved, rel))?;
    Ok(canonical.to_string_lossy().to_string())
}

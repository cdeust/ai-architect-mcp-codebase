//! `build_codebase_brief` — MCP tool over `codebase_brief::build`.
//!
//! Strictly read-only: opens the graph via `graph_cache::open_cached`, loads
//! `index_coverage.json` beside it (failing cleanly when absent so missing gap
//! records never masquerade as "zero gaps"), synthesizes a deterministic
//! bounded `codebase_brief_v1` payload, and returns it inline with its exact
//! UTF-8 byte size and SHA-256 digest.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::codebase_brief::{self, BuildOptions, DEFAULT_MAX_BYTES, MAX_MAX_BYTES, MIN_MAX_BYTES};
use crate::git_provenance::is_hex_sha;
use crate::graph_cache;
use crate::graph_freshness;
use crate::handler_util::require_absolute;
use crate::indexer::coverage;

const MAX_INTENT_BYTES: usize = 64 * 1024;

pub(crate) fn run_build_codebase_brief(arguments: &Value) -> Value {
    let mut response = match do_build_codebase_brief(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "status": "error",
            "reason": "codebase_brief_failed",
            "message": msg,
        }),
    };
    graph_freshness::attach_from_arguments(&mut response, arguments);
    response
}

pub(crate) fn do_build_codebase_brief(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let graph_str = args
        .get("graph_path")
        .and_then(Value::as_str)
        .ok_or("missing required field 'graph_path'")?;
    let graph_path_buf = require_absolute(graph_str, "graph_path")?;
    let graph_path = graph_path_buf.as_path();
    if !graph_path.exists() {
        return Err(format!("graph_path does not exist: {graph_str}"));
    }

    let intent = match args.get("intent") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if s.len() > MAX_INTENT_BYTES {
                return Err(format!(
                    "field 'intent' exceeds maximum length of {MAX_INTENT_BYTES} bytes"
                ));
            }
            Some(s.as_str())
        }
        Some(_) => return Err("field 'intent' must be a string".to_string()),
    };

    let commit_sha = match args.get("commit_sha") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if !(4..=64).contains(&trimmed.len()) || !is_hex_sha(trimmed) {
                return Err(format!(
                    "invalid commit_sha '{trimmed}': expected 4..=64 ASCII hex characters"
                ));
            }
            Some(trimmed.to_string())
        }
        Some(_) => return Err("field 'commit_sha' must be a string".to_string()),
    };

    let max_bytes = match args.get("max_bytes") {
        None | Some(Value::Null) => DEFAULT_MAX_BYTES,
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or("field 'max_bytes' must be a positive integer")?;
            usize::try_from(raw)
                .unwrap_or(MAX_MAX_BYTES)
                .clamp(MIN_MAX_BYTES, MAX_MAX_BYTES)
        }
    };

    let output_dir = output_dir_of(graph_path)?;
    let record = coverage_record(&output_dir)?;
    let store = graph_cache::open_cached(graph_path)?;

    let built = codebase_brief::build(
        &store,
        &record,
        &BuildOptions {
            intent,
            commit_sha,
            graph_path: Some(graph_path),
            max_bytes,
        },
    )?;

    let brief_val: Value = serde_json::from_str(&built.canonical_json)
        .map_err(|e| format!("codebase_brief: parse canonical json: {e}"))?;

    Ok(json!({
        "status": "ok",
        "tool": "build_codebase_brief",
        "schema_version": built.brief.schema_version,
        "brief_bytes": built.canonical_json.len(),
        "brief_sha256": built.sha256,
        "truncated": built.brief.provenance.truncated,
        "brief": brief_val,
    }))
}

fn coverage_record(output_dir: &Path) -> Result<coverage::CoverageReport, String> {
    let path = coverage::coverage_path(output_dir);
    coverage::load(&path).ok_or_else(|| {
        format!(
            "no usable coverage record at {}: without it epistemic gaps are unknown, \
             and an empty gap section would read as complete coverage. Re-index the \
             graph (index_codebase or analyze_codebase) to write it",
            path.display()
        )
    })
}

fn output_dir_of(graph_path: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(graph_path)
        .map_err(|e| format!("graph_path {}: {e}", graph_path.display()))?;
    absolute
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("graph_path has no parent: {}", graph_path.display()))
}

#[cfg(test)]
#[path = "brief_handlers_tests.rs"]
mod tests;

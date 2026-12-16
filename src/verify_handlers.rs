//! `verify_codebase_changes` — MCP tool over `simplification::verify`.
//!
//! Strictly read-only: opens both `before_graph_path` and `after_graph_path`
//! via `graph_cache::open_cached`, runs two-snapshot semantic diff, security
//! gates S1..S5, tree-sitter complexity & structural AST clone analysis,
//! epistemically-guarded dead-symbol detection, god-node delta, and optional
//! anchored doc-claim verification, returning one canonical verdict
//! (`pass | simplify_recommended | block`) with its SHA-256 digest.

use serde_json::{json, Value};

use crate::doc_claims::Claim;
use crate::graph_cache;
use crate::handler_util::require_absolute;
use crate::simplification::{self, SimplificationThresholds, VerifyOptions};

/// Upper bound on an inline unified diff payload (10 MiB) to prevent OOM on
/// untrusted stdio inputs.
const MAX_DIFF_BYTES: usize = 10 * 1024 * 1024;
/// Upper bound on anchored doc claims checked in a single verify call.
const MAX_DOC_CLAIMS: usize = 500;

pub(crate) fn run_verify_codebase_changes(arguments: &Value) -> Value {
    match do_verify_codebase_changes(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "status": "error",
            "reason": "codebase_verify_failed",
            "message": msg,
        }),
    }
}

pub(crate) fn do_verify_codebase_changes(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let before_str = req_str(args, "before_graph_path")?;
    let after_str = req_str(args, "after_graph_path")?;
    let codebase_str = req_str(args, "codebase_path")?;

    let before_path_buf = require_absolute(before_str, "before_graph_path")?;
    let after_path_buf = require_absolute(after_str, "after_graph_path")?;
    let codebase_path_buf = require_absolute(codebase_str, "codebase_path")?;
    let before_path = before_path_buf.as_path();
    let after_path = after_path_buf.as_path();
    let codebase_path = codebase_path_buf.as_path();
    if !before_path.exists() {
        return Err(format!("before_graph_path does not exist: {before_str}"));
    }
    if !after_path.exists() {
        return Err(format!("after_graph_path does not exist: {after_str}"));
    }
    if !codebase_path.is_dir() {
        return Err(format!("codebase_path is not a directory: {codebase_str}"));
    }

    let diff_text = opt_str(args, "diff")?;
    if let Some(d) = diff_text {
        if d.len() > MAX_DIFF_BYTES {
            return Err(format!(
                "field 'diff' exceeds maximum length of {MAX_DIFF_BYTES} bytes"
            ));
        }
    }
    let base_ref = opt_str(args, "base_ref")?;
    let head_ref = opt_str(args, "head_ref")?;
    if base_ref.is_some() != head_ref.is_some() {
        return Err("provide both 'base_ref' and 'head_ref', or neither".to_string());
    }
    if diff_text.is_some_and(|d| !d.trim().is_empty()) && base_ref.is_some() {
        return Err("provide either 'diff' or ('base_ref', 'head_ref'), not both".to_string());
    }

    let thresholds = parse_thresholds(args.get("thresholds"))?;
    let doc_claims = parse_claims(args.get("doc_claims"))?;

    let before_store = graph_cache::open_cached(before_path)?;
    let after_store = graph_cache::open_cached(after_path)?;

    let verified = simplification::verify(
        &before_store,
        &after_store,
        &VerifyOptions {
            before_graph_path: before_path,
            after_graph_path: after_path,
            codebase_path,
            diff_text,
            base_ref,
            head_ref,
            doc_claims,
            thresholds,
        },
    )?;

    let report_val: Value = serde_json::from_str(&verified.canonical_json)
        .map_err(|e| format!("codebase_verify: parse canonical json: {e}"))?;

    Ok(json!({
        "status": "ok",
        "tool": "verify_codebase_changes",
        "schema_version": verified.report.schema_version,
        "verdict": verified.report.verdict.as_str(),
        "verify_sha256": verified.sha256,
        "report": report_val,
    }))
}

fn req_str<'a>(args: &'a serde_json::Map<String, Value>, field: &str) -> Result<&'a str, String> {
    args.get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing required field '{field}'"))
}

fn opt_str<'a>(
    args: &'a serde_json::Map<String, Value>,
    field: &str,
) -> Result<Option<&'a str>, String> {
    match args.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("field '{field}' must be a string")),
    }
}

fn parse_thresholds(raw: Option<&Value>) -> Result<SimplificationThresholds, String> {
    let parsed = match raw {
        None | Some(Value::Null) => SimplificationThresholds::default(),
        Some(v) => serde_json::from_value::<SimplificationThresholds>(v.clone())
            .map_err(|e| format!("invalid 'thresholds': {e}"))?,
    };
    parsed.validate()?;
    Ok(parsed)
}

fn parse_claims(raw: Option<&Value>) -> Result<Vec<Claim>, String> {
    let Some(val) = raw.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let arr = val
        .as_array()
        .ok_or("field 'doc_claims' must be an array")?;
    if arr.len() > MAX_DOC_CLAIMS {
        return Err(format!(
            "field 'doc_claims' exceeds maximum of {MAX_DOC_CLAIMS} claims"
        ));
    }
    const ALLOWED_KEYS: &[&str] = &["id", "text", "file", "line", "kind", "subject", "expected"];
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("doc_claims[{idx}] must be an object"))?;
        for key in obj.keys() {
            if !ALLOWED_KEYS.contains(&key.as_str()) {
                return Err(format!("doc_claims[{idx}] has unknown field '{key}'"));
            }
        }
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("c{idx}"));
        let text = req_str(obj, "text")?.to_string();
        let file = req_str(obj, "file")?.to_string();
        let line = obj
            .get("line")
            .and_then(Value::as_u64)
            .filter(|&l| l > 0)
            .ok_or_else(|| format!("doc_claims[{idx}].line must be a positive integer"))?;
        let kind = req_str(obj, "kind")?.to_string();
        let subject = req_str(obj, "subject")?.to_string();
        let expected = obj
            .get("expected")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        out.push(Claim {
            id,
            text,
            file,
            line,
            kind,
            subject,
            expected,
        });
    }
    Ok(out)
}

//! Stage 2a: `start_verification` (spec §7.1, and §12.1 for a restart).

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

use super::stage2_error_response;
use crate::atomic_file::now_unix_seconds_nanos;
use crate::finding_refine::{require_string_arg, RefinedArtifact};
use crate::handler_util::{
    bad_request, format_iso8601_utc, io_err, require_absolute, unsafe_id_err, validate_safe_id,
    StageErr, REFINED_FILE_NAME, VERIFIER_VERSION,
};
use crate::verification_core::{
    can_transition, finding_dir_for, read_session, session_path_for, stage2_err,
    write_session_atomic, SessionFile, SessionState, TransitionEvent,
};

pub(crate) struct StartArgs {
    pub(crate) run_id: String,
    pub(crate) finding_id: String,
    pub(crate) output_dir: PathBuf,
}

pub(crate) fn parse_start_args(arguments: &Value) -> Result<StartArgs, StageErr> {
    let args = arguments
        .as_object()
        .ok_or_else(|| bad_request("arguments must be an object (spec §7.1)"))?;
    let run_id = require_string_arg(args, "run_id")?;
    validate_safe_id("run_id", &run_id).map_err(unsafe_id_err)?;
    let finding_id = require_string_arg(args, "finding_id")?;
    validate_safe_id("finding_id", &finding_id).map_err(unsafe_id_err)?;
    let output_dir_str = require_string_arg(args, "output_dir")?;
    let output_dir = require_absolute(&output_dir_str, "output_dir").map_err(bad_request)?;
    Ok(StartArgs {
        run_id,
        finding_id,
        output_dir,
    })
}

// Spec §7.1 precondition (i): stage-1.refined.json exists and parses. Also
// sets `schema_ok`, which never mutates after start.
pub(crate) fn check_stage1_refined(finding_dir: &Path) -> Result<bool, StageErr> {
    let refined_path = finding_dir.join(REFINED_FILE_NAME);
    if !refined_path.exists() {
        return Err(stage2_err(
            "no_extraction",
            &format!(
                "no {} at {:?} — call refine_finding first (spec §4 schema_ok, §7.1)",
                REFINED_FILE_NAME, refined_path
            ),
        ));
    }
    let raw = fs::read_to_string(&refined_path)
        .map_err(|e| io_err(format!("read {:?}: {}", refined_path, e)))?;
    let _parsed: RefinedArtifact = serde_json::from_str(&raw).map_err(|e| {
        stage2_err(
            "corrupt_extraction",
            &format!("parse {:?}: {}", refined_path, e),
        )
    })?;
    Ok(true)
}

// Pure construction per §12.3 step 3 (never mutate in place).
pub(crate) fn build_new_session(args: &StartArgs, schema_ok: bool, now: String) -> SessionFile {
    SessionFile {
        run_id: args.run_id.clone(),
        finding_id: args.finding_id.clone(),
        state: SessionState::Open,
        turn_count: 0,
        started_at: now.clone(),
        updated_at: now,
        schema_ok,
        verifier_version: VERIFIER_VERSION.to_string(),
        transcript: Vec::new(),
        aborted_at: None,
        abort_reason: None,
    }
}

pub(crate) fn do_start_verification(arguments: &Value) -> Result<Value, StageErr> {
    let args = parse_start_args(arguments)?;
    let finding_dir = finding_dir_for(&args.output_dir, &args.run_id, &args.finding_id);
    let schema_ok = check_stage1_refined(&finding_dir)?;
    let session_path = session_path_for(&args.output_dir, &args.run_id, &args.finding_id);
    if let Some(existing) = read_session(&session_path)? {
        // Spec §7.1 precondition (ii) + §12.1: only aborted is restartable.
        let _ = can_transition(existing.state, TransitionEvent::Start)?;
    }
    let now = format_iso8601_utc(now_unix_seconds_nanos().0);
    let session = build_new_session(&args, schema_ok, now.clone());
    crate::runtime_policy::check_write_allowed(&finding_dir).map_err(io_err)?;
    fs::create_dir_all(&finding_dir)
        .map_err(|e| io_err(format!("mkdir {:?}: {}", finding_dir, e)))?;
    write_session_atomic(&session_path, &session)?;
    Ok(json!({
        "stage": 2,
        "status": "ok",
        "state": session.state.as_str(),
        "run_id": session.run_id,
        "finding_id": session.finding_id,
        "started_at": session.started_at,
        "session_path": session_path.to_string_lossy(),
    }))
}

pub(crate) fn run_start_verification(arguments: &Value) -> Value {
    match do_start_verification(arguments) {
        Ok(v) => v,
        Err((code, msg)) => stage2_error_response(code, msg),
    }
}

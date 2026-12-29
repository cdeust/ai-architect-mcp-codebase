//! Stage 2d: `abort_verification` (spec §12.1).

use serde_json::{json, Value};
use std::path::PathBuf;

use super::stage2_error_response;
use crate::atomic_file::now_unix_seconds_nanos;
use crate::finding_refine::require_string_arg;
use crate::handler_util::{
    bad_request, format_iso8601_utc, require_absolute, unsafe_id_err, validate_safe_id, StageErr,
};
use crate::verification_core::{
    can_transition, read_session, session_path_for, stage2_err, write_session_atomic, SessionFile,
    SessionState, TransitionEvent,
};

pub(crate) struct AbortArgs {
    pub(crate) run_id: String,
    pub(crate) finding_id: String,
    pub(crate) output_dir: PathBuf,
    pub(crate) reason: Option<String>,
}

pub(crate) fn parse_abort_args(arguments: &Value) -> Result<AbortArgs, StageErr> {
    let args = arguments
        .as_object()
        .ok_or_else(|| bad_request("arguments must be an object (spec §12.1)"))?;
    let run_id = require_string_arg(args, "run_id")?;
    validate_safe_id("run_id", &run_id).map_err(unsafe_id_err)?;
    let finding_id = require_string_arg(args, "finding_id")?;
    validate_safe_id("finding_id", &finding_id).map_err(unsafe_id_err)?;
    let output_dir_str = require_string_arg(args, "output_dir")?;
    let output_dir = require_absolute(&output_dir_str, "output_dir").map_err(bad_request)?;
    let reason = args
        .get("reason")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Ok(AbortArgs {
        run_id,
        finding_id,
        output_dir,
        reason,
    })
}

// Pure construction. Transcript is preserved verbatim (spec §12.3 "abort
// does not truncate the transcript; it only flips state and sets aborted_at").
pub(crate) fn build_aborted_session(
    prev: &SessionFile,
    reason: Option<String>,
    now: String,
) -> Result<SessionFile, StageErr> {
    let _ = can_transition(prev.state, TransitionEvent::Abort)?;
    Ok(SessionFile {
        state: SessionState::Aborted,
        updated_at: now.clone(),
        aborted_at: Some(now),
        abort_reason: reason,
        ..prev.clone()
    })
}

pub(crate) fn do_abort_verification(arguments: &Value) -> Result<Value, StageErr> {
    let args = parse_abort_args(arguments)?;
    let session_path = session_path_for(&args.output_dir, &args.run_id, &args.finding_id);
    let prev = read_session(&session_path)?.ok_or_else(|| {
        stage2_err(
            "no_session",
            "no stage-2.session.json to abort (spec §12.1)",
        )
    })?;
    let now = format_iso8601_utc(now_unix_seconds_nanos().0);
    let aborted = build_aborted_session(&prev, args.reason.clone(), now.clone())?;
    write_session_atomic(&session_path, &aborted)?;
    Ok(json!({
        "stage": 2,
        "status": "ok",
        "state": aborted.state.as_str(),
        "run_id": aborted.run_id,
        "finding_id": aborted.finding_id,
        "turn_count": aborted.turn_count,
        "aborted_at": now,
    }))
}

pub(crate) fn run_abort_verification(arguments: &Value) -> Value {
    match do_abort_verification(arguments) {
        Ok(v) => v,
        Err((code, msg)) => stage2_error_response(code, msg),
    }
}

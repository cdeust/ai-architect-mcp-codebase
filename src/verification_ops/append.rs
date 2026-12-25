//! Stage 2b: `append_clarification` (spec §7.2, and §12.3 for the rewrite of the single file).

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
    SessionTurn, TransitionEvent, TurnKind,
};

pub(crate) struct AppendArgs {
    pub(crate) run_id: String,
    pub(crate) finding_id: String,
    pub(crate) output_dir: PathBuf,
    pub(crate) kind: TurnKind,
    pub(crate) content: String,
    pub(crate) meta: Option<Value>,
}

pub(crate) fn parse_append_args(arguments: &Value) -> Result<AppendArgs, StageErr> {
    let args = arguments
        .as_object()
        .ok_or_else(|| bad_request("arguments must be an object (spec §7.2)"))?;
    let run_id = require_string_arg(args, "run_id")?;
    validate_safe_id("run_id", &run_id).map_err(unsafe_id_err)?;
    let finding_id = require_string_arg(args, "finding_id")?;
    validate_safe_id("finding_id", &finding_id).map_err(unsafe_id_err)?;
    let output_dir_str = require_string_arg(args, "output_dir")?;
    let output_dir = require_absolute(&output_dir_str, "output_dir").map_err(bad_request)?;
    let kind_str = require_string_arg(args, "kind")?;
    let kind = match kind_str.as_str() {
        "agent_question" => TurnKind::AgentQuestion,
        "user_answer" => TurnKind::UserAnswer,
        other => {
            return Err(bad_request(format!(
                "kind must be 'agent_question' or 'user_answer' (spec §5.2, §7.2): got {:?}",
                other
            )))
        }
    };
    let content = require_string_arg(args, "content")?;
    if content.is_empty() {
        return Err(bad_request(
            "content must be non-empty (spec §5.2 minLength:1)",
        ));
    }
    let meta = args.get("meta").cloned();
    Ok(AppendArgs {
        run_id,
        finding_id,
        output_dir,
        kind,
        content,
        meta,
    })
}

// Pure construction of the new session from the old one + the incoming turn.
// Spec §12.3 step 3: "never mutate in place" — returns a fresh SessionFile.
pub(crate) fn build_appended_session(
    prev: &SessionFile,
    args: &AppendArgs,
) -> Result<SessionFile, StageErr> {
    let event = match args.kind {
        TurnKind::AgentQuestion => TransitionEvent::AgentQuestion,
        TurnKind::UserAnswer => TransitionEvent::UserAnswer,
    };
    let new_state = can_transition(prev.state, event)?;
    let now = format_iso8601_utc(now_unix_seconds_nanos().0);
    let mut transcript = prev.transcript.clone();
    let new_turn = SessionTurn {
        seq: transcript.len(),
        kind: args.kind,
        timestamp: now.clone(),
        content: args.content.clone(),
        meta: args.meta.clone(),
    };
    transcript.push(new_turn);
    Ok(SessionFile {
        run_id: prev.run_id.clone(),
        finding_id: prev.finding_id.clone(),
        state: new_state,
        turn_count: transcript.len(),
        started_at: prev.started_at.clone(),
        updated_at: now,
        schema_ok: prev.schema_ok,
        verifier_version: prev.verifier_version.clone(),
        transcript,
        aborted_at: None,
        abort_reason: None,
    })
}

pub(crate) fn do_append_clarification(arguments: &Value) -> Result<Value, StageErr> {
    let args = parse_append_args(arguments)?;
    let session_path = session_path_for(&args.output_dir, &args.run_id, &args.finding_id);
    let prev = read_session(&session_path)?.ok_or_else(|| {
        stage2_err(
            "no_session",
            "no stage-2.session.json — call start_verification first (spec §7.2)",
        )
    })?;
    let next = build_appended_session(&prev, &args)?;
    write_session_atomic(&session_path, &next)?;
    let last_seq = next.transcript.len().saturating_sub(1);
    Ok(json!({
        "stage": 2,
        "status": "ok",
        "state": next.state.as_str(),
        "seq": last_seq,
        "turn_count": next.turn_count,
    }))
}

pub(crate) fn run_append_clarification(arguments: &Value) -> Value {
    match do_append_clarification(arguments) {
        Ok(v) => v,
        Err((code, msg)) => stage2_error_response(code, msg),
    }
}

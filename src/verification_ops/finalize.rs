//! Stage 2c: `finalize_verification` (spec §7.3, §12.2 and §12.3).

use serde_json::{json, Value};
use std::path::PathBuf;

use super::stage2_error_response;
use crate::atomic_file::{now_unix_seconds_nanos, write_json_atomic};
use crate::finding_index::{upsert_index_entry, IndexEntry, MergeMode};
use crate::finding_refine::require_string_arg;
use crate::handler_util::{
    bad_request, format_iso8601_utc, io_err, require_absolute, unsafe_id_err, validate_safe_id,
    StageErr, DIGEST_ALGORITHM, EXTRACTOR_VERSION, FINDINGS_DIR_NAME, REFINED_FILE_NAME,
    SESSION_FILE_NAME, VERIFIED_FILE_NAME, VERIFIER_VERSION,
};
use crate::verification_core::{
    can_transition, compute_completeness, compute_transcript_digest, finding_dir_for, read_session,
    session_path_for, stage2_err, write_session_atomic, SessionFile, SessionState, TransitionEvent,
    VerifiedArtifact, VerifiedKind,
};

pub(crate) struct FinalizeArgs {
    pub(crate) run_id: String,
    pub(crate) finding_id: String,
    pub(crate) output_dir: PathBuf,
}

pub(crate) fn parse_finalize_args(arguments: &Value) -> Result<FinalizeArgs, StageErr> {
    let args = arguments
        .as_object()
        .ok_or_else(|| bad_request("arguments must be an object (spec §7.3)"))?;
    let run_id = require_string_arg(args, "run_id")?;
    validate_safe_id("run_id", &run_id).map_err(unsafe_id_err)?;
    let finding_id = require_string_arg(args, "finding_id")?;
    validate_safe_id("finding_id", &finding_id).map_err(unsafe_id_err)?;
    let output_dir_str = require_string_arg(args, "output_dir")?;
    let output_dir = require_absolute(&output_dir_str, "output_dir").map_err(bad_request)?;
    Ok(FinalizeArgs {
        run_id,
        finding_id,
        output_dir,
    })
}

pub(crate) fn load_session_for_finalize(
    args: &FinalizeArgs,
) -> Result<(SessionFile, PathBuf), StageErr> {
    let session_path = session_path_for(&args.output_dir, &args.run_id, &args.finding_id);
    let session = read_session(&session_path)?.ok_or_else(|| {
        stage2_err(
            "no_session",
            "no stage-2.session.json — call start_verification first (spec §7.3)",
        )
    })?;
    Ok((session, session_path))
}

// Spec §12.2: finalize rejects from `open` and `waiting_for_user`. Also
// enforces §7.3 precondition (ii): schema_ok must be true.
pub(crate) fn check_finalize_preconditions(session: &SessionFile) -> Result<(), StageErr> {
    if !session.schema_ok {
        return Err(stage2_err(
            "schema_not_ok",
            "session.schema_ok is false; stage-1 artifact is broken (spec §7.3 (ii))",
        ));
    }
    let _ = can_transition(session.state, TransitionEvent::Finalize)?;
    Ok(())
}

// Spec §12.3: digest over the transcript array only (NOT the whole session
// file — that would include `state: "finalized"` which is circular).
pub(crate) fn build_verified_artifact(
    session: &SessionFile,
    args: &FinalizeArgs,
    now: String,
) -> Result<VerifiedArtifact, StageErr> {
    let (completeness_ok, checklist) = compute_completeness(&session.transcript);
    // §12.2 guarantees this is true if we got past check_finalize_preconditions,
    // but compute it from data anyway — no invented invariants.
    let (digest_hex, digest_input_len) = compute_transcript_digest(&session.transcript)?;
    let user_acknowledged = true; // Spec §4: the finalize tool call itself is the signal.
    let verified = session.schema_ok && completeness_ok && user_acknowledged;
    Ok(VerifiedArtifact {
        run_id: session.run_id.clone(),
        finding_id: session.finding_id.clone(),
        verified,
        verified_kind: VerifiedKind {
            schema_ok: session.schema_ok,
            completeness_ok,
            user_acknowledged,
        },
        finalized_at: now,
        stage1_refined_path: format!(
            "{}/{}/{}",
            FINDINGS_DIR_NAME, args.finding_id, REFINED_FILE_NAME
        ),
        session_path: format!(
            "{}/{}/{}",
            FINDINGS_DIR_NAME, args.finding_id, SESSION_FILE_NAME
        ),
        transcript_digest: digest_hex,
        digest_algorithm: DIGEST_ALGORITHM.to_string(),
        transcript_bytes_at_finalize: digest_input_len,
        turn_count: session.turn_count,
        verifier_version: VERIFIER_VERSION.to_string(),
        completeness_checklist: checklist,
    })
}

// Spec §12.3: write verified artifact, flip session.state to finalized
// atomically (whole-file rewrite), upsert index entry.
//
// Crash window: if we crash between the verified write and the session flip,
// the verified receipt is on disk but the session is still waiting_for_agent.
// Re-running finalize is idempotent (same transcript → same digest).
pub(crate) fn persist_finalize(
    args: &FinalizeArgs,
    session: &SessionFile,
    verified: &VerifiedArtifact,
    now: String,
) -> Result<(PathBuf, usize), StageErr> {
    let finding_dir = finding_dir_for(&args.output_dir, &args.run_id, &args.finding_id);
    let verified_path = finding_dir.join(VERIFIED_FILE_NAME);
    let bytes_written = write_json_atomic(&verified_path, verified).map_err(io_err)?;
    let finalized = SessionFile {
        state: SessionState::Finalized,
        updated_at: now.clone(),
        ..session.clone()
    };
    let session_path = session_path_for(&args.output_dir, &args.run_id, &args.finding_id);
    write_session_atomic(&session_path, &finalized)?;
    upsert_verified_index(args, verified, now)?;
    Ok((verified_path, bytes_written))
}

// Spec §5.4: stage-2 index fields. Preserves the refined_* fields stage 1b
// wrote. artifact_path is taken from the existing entry (refined path).
pub(crate) fn upsert_verified_index(
    args: &FinalizeArgs,
    verified: &VerifiedArtifact,
    now: String,
) -> Result<(), StageErr> {
    let entry = IndexEntry {
        // Will be overridden by PreserveRefinedOnly; put a sentinel here.
        artifact_path: String::new(),
        extractor_version: EXTRACTOR_VERSION.to_string(),
        verified_at: Some(now),
        verified: Some(verified.verified),
        stage2_path: Some(format!(
            "{}/{}/{}",
            FINDINGS_DIR_NAME, args.finding_id, VERIFIED_FILE_NAME
        )),
        ..IndexEntry::default()
    };
    upsert_index_entry(
        &args.output_dir,
        &args.run_id,
        &args.finding_id,
        entry,
        MergeMode::PreserveRefinedOnly,
    )
    .map_err(io_err)
}

pub(crate) fn do_finalize_verification(arguments: &Value) -> Result<Value, StageErr> {
    let args = parse_finalize_args(arguments)?;
    let (session, _session_path) = load_session_for_finalize(&args)?;
    check_finalize_preconditions(&session)?;
    let now = format_iso8601_utc(now_unix_seconds_nanos().0);
    let verified = build_verified_artifact(&session, &args, now.clone())?;
    let (verified_path, bytes_written) = persist_finalize(&args, &session, &verified, now)?;
    Ok(json!({
        "stage": 2,
        "status": "ok",
        "state": SessionState::Finalized.as_str(),
        "verified": verified.verified,
        "verified_kind": {
            "schema_ok": verified.verified_kind.schema_ok,
            "completeness_ok": verified.verified_kind.completeness_ok,
            "user_acknowledged": verified.verified_kind.user_acknowledged,
        },
        "verified_path": verified_path.to_string_lossy(),
        "turn_count": verified.turn_count,
        "transcript_digest": verified.transcript_digest,
        "digest_algorithm": verified.digest_algorithm,
        "transcript_bytes_at_finalize": verified.transcript_bytes_at_finalize,
        "bytes_written": bytes_written,
        "verifier_version": VERIFIER_VERSION,
    }))
}

pub(crate) fn run_finalize_verification(arguments: &Value) -> Value {
    match do_finalize_verification(arguments) {
        Ok(v) => v,
        Err((code, msg)) => stage2_error_response(code, msg),
    }
}

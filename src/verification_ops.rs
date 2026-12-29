//! Stage 2a-2d: the handlers of `start_verification`, `append_clarification`,
//! `finalize_verification` and `abort_verification`, one module for each.
//! Extracted from `main.rs` per issue #151 (Fowler: Extract Class).

use serde_json::{json, Value};

mod abort;
mod append;
mod finalize;
mod start;

pub(crate) use abort::run_abort_verification;
pub(crate) use append::run_append_clarification;
pub(crate) use finalize::run_finalize_verification;
pub(crate) use start::run_start_verification;

pub(crate) fn stage2_error_response(code: String, msg: String) -> Value {
    json!({
        "stage": 2,
        "status": "error",
        "reason": code,
        "message": msg,
    })
}

#[cfg(test)]
#[path = "verification_ops_tests.rs"]
mod tests;

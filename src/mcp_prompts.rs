// mcp_prompts — MCP `prompts/list` + `prompts/get` for ai-architect.
//
// AP's tools are strongly ordered and the order is not guessable:
// `index_codebase` → `resolve_graph` → `query_graph`; the finding lifecycle
// `extract_finding` → `refine_finding` → `start_verification` →
// `append_clarification` → `finalize_verification`; PRD grounding
// `prepare_prd_input` → `validate_prd_against_graph`. A caller that gets the
// order wrong gets an empty or misleading result rather than an error — the
// failure is silent. Tool descriptions carry the ordering in prose; prompts
// carry it as protocol the client can enumerate (issue #65).
//
// SOURCE OF TRUTH (issue #65 criterion 3, §1.2): every step names a tool and
// pulls that tool's one-line summary from `tool_schemas::tool_summary`. The
// prompts here own only the *workflow* — the ordering and the per-step
// guidance — never a hand-copied duplicate of a tool description. Adding or
// renaming a tool therefore cannot leave two descriptions that disagree; the
// `steps_reference_only_real_tools` test fails loudly if a step names a tool
// that `tools_list()` does not register.
//
// PROFILE AWARENESS: a prompt is offered under a profile iff the profile
// registers every tool the prompt's workflow calls — the profile IS the
// registry, exactly as `handle_tool_call` treats tools. So `verify_finding`
// and `ground_prd` (which drive the internal pipeline stages) are hidden
// under `core`, and `explore_codebase` renders its granular
// index→resolve→query path under `full` but the composed `analyze_codebase`
// path under `core`.

mod body;
mod catalog;
mod workflow;

use serde_json::{json, Value};

use crate::tool_profile::ToolProfile;
use body::render_body;
use catalog::{meta_by_name, PromptMeta, ALL_PROMPTS};
use workflow::{is_available, steps_for};

// JSON-RPC error code for invalid parameters (MCP uses this for a bad or
// unknown prompt name and for missing/malformed arguments).
// source: JSON-RPC 2.0 §5.1 — -32602 "Invalid params".
const INVALID_PARAMS: i32 = -32602;

// ---------------------------------------------------------------------------
// prompts/list
// ---------------------------------------------------------------------------

/// The `prompts/list` result for `profile`: every prompt the profile can run,
/// each with its declared arguments (name/title/description/required).
///
/// Precondition: none. Postcondition: returns `{"prompts": [...]}` containing
/// exactly the prompts for which `is_available(name, profile)` holds, in
/// `ALL_PROMPTS` order.
pub fn prompts_list(profile: ToolProfile) -> Value {
    let prompts: Vec<Value> = ALL_PROMPTS
        .into_iter()
        .filter(|meta| is_available(meta.name, profile))
        .map(prompt_descriptor)
        .collect();
    json!({ "prompts": prompts })
}

fn prompt_descriptor(meta: &PromptMeta) -> Value {
    let arguments: Vec<Value> = meta
        .args
        .iter()
        .map(|arg| {
            json!({
                "name": arg.name,
                "title": arg.title,
                "description": arg.description,
                "required": arg.required,
            })
        })
        .collect();
    json!({
        "name": meta.name,
        "title": meta.title,
        "description": meta.description,
        "arguments": arguments,
    })
}

// ---------------------------------------------------------------------------
// prompts/get
// ---------------------------------------------------------------------------

/// The `prompts/get` result for `params` under `profile`.
///
/// Precondition: `params` is the raw JSON-RPC `params` value.
/// Postcondition: `Ok(result)` with a `messages` array carrying the composed
/// workflow text when the prompt exists, is available under the profile, and
/// every required argument is a non-empty string; otherwise
/// `Err((code, message))` with `code == INVALID_PARAMS` for each failure arm:
///   - `params` is not an object, or `name` is missing/not-a-string;
///   - `name` is unknown or not available under the profile;
///   - `arguments` is present but not an object;
///   - a required argument is missing or not a non-empty string.
pub fn prompt_get(params: &Value, profile: ToolProfile) -> Result<Value, (i32, String)> {
    let params_obj = params.as_object().ok_or((
        INVALID_PARAMS,
        "Invalid params: expected an object".to_string(),
    ))?;

    let name = params_obj.get("name").and_then(Value::as_str).ok_or((
        INVALID_PARAMS,
        "Invalid params: 'name' must be a string".to_string(),
    ))?;

    // Distinguish "no such prompt exists" from "exists but this profile does
    // not register the tools it drives" — the advice differs, so the message
    // must too (§8 honesty). Only the latter is fixed by switching to --full.
    let meta = match meta_by_name(name) {
        None => {
            return Err((INVALID_PARAMS, format!("Unknown prompt: {name}")));
        }
        Some(_) if !is_available(name, profile) => {
            return Err((
                INVALID_PARAMS,
                format!(
                    "Prompt '{name}' is not available under the '{}' profile; \
                     restart with --profile full to expose every prompt",
                    profile.name()
                ),
            ));
        }
        Some(meta) => meta,
    };

    // `arguments` may be absent (all-optional prompt) but never a non-object.
    let arguments = match params_obj.get("arguments") {
        None => &Value::Null,
        Some(v) if v.is_object() => v,
        Some(_) => {
            return Err((
                INVALID_PARAMS,
                "Invalid params: 'arguments' must be an object".to_string(),
            ))
        }
    };

    // Validate every required argument is a present, non-empty string.
    for arg in meta.args {
        if arg.required && string_arg(arguments, arg.name).is_none() {
            return Err((
                INVALID_PARAMS,
                format!("Missing required prompt argument: {}", arg.name),
            ));
        }
    }

    let steps = steps_for(name, profile).expect("available prompt always has steps");
    let text = render_body(name, profile, arguments, &steps);

    Ok(json!({
        "description": meta.description,
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": text }
        }]
    }))
}

/// A non-empty string argument by name, or `None` when absent/empty/non-string.
fn string_arg<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests;

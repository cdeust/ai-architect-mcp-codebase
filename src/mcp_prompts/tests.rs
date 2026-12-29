//! JSON-RPC round-trips at the payload level, per issue #65 criteria.

use super::workflow::steps_for;
use super::*;
use crate::tool_schemas;

fn names(payload: &Value) -> Vec<String> {
    payload["prompts"]
        .as_array()
        .expect("prompts array")
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect()
}

// Criterion 3 (source of truth): every tool a step names must be a real
// registered tool. If this fails, a prompt is referencing a tool that
// tools_list() does not publish — the two would silently disagree.
#[test]
fn steps_reference_only_real_tools() {
    for profile in [ToolProfile::Core, ToolProfile::Full] {
        for meta in ALL_PROMPTS {
            if let Some(steps) = steps_for(meta.name, profile) {
                for step in steps {
                    assert!(
                        tool_schemas::tool_summary(step.tool).is_some(),
                        "prompt '{}' step references unknown tool '{}'",
                        meta.name,
                        step.tool
                    );
                }
            }
        }
    }
}

#[test]
fn full_profile_lists_all_four_prompts() {
    let listed = names(&prompts_list(ToolProfile::Full));
    assert_eq!(
        listed,
        vec![
            "explore_codebase",
            "review_change_impact",
            "verify_finding",
            "ground_prd"
        ]
    );
}

#[test]
fn core_profile_hides_pipeline_only_prompts() {
    // verify_finding and ground_prd drive stages the core profile does not
    // register, so they must not be offered.
    let listed = names(&prompts_list(ToolProfile::Core));
    assert_eq!(listed, vec!["explore_codebase", "review_change_impact"]);
}

#[test]
fn every_argument_carries_the_four_fields() {
    // Criterion 2: name/title/description/required on every argument.
    let payload = prompts_list(ToolProfile::Full);
    for prompt in payload["prompts"].as_array().unwrap() {
        for arg in prompt["arguments"].as_array().unwrap() {
            assert!(arg["name"].is_string(), "arg name");
            assert!(arg["title"].is_string(), "arg title");
            assert!(arg["description"].is_string(), "arg description");
            assert!(arg["required"].is_boolean(), "arg required");
        }
    }
}

#[test]
fn get_explore_embeds_arguments_and_canonical_summary() {
    let params = json!({
        "name": "explore_codebase",
        "arguments": { "project": "/repo", "question": "how does auth work?" }
    });
    let result = prompt_get(&params, ToolProfile::Full).expect("ok");
    let text = result["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.contains("/repo"));
    assert!(text.contains("how does auth work?"));
    // Full profile shows the granular index→resolve→query path.
    assert!(text.contains("`index_codebase`"));
    assert!(text.contains("`resolve_graph`"));
    assert!(text.contains("`query_graph`"));
    // The step summary is the canonical one pulled from tool_schemas.
    let canonical = tool_schemas::tool_summary("index_codebase").unwrap();
    assert!(text.contains(&canonical));
}

#[test]
fn get_explore_core_uses_composed_analyze_path() {
    let params = json!({
        "name": "explore_codebase",
        "arguments": { "project": "/repo", "question": "q" }
    });
    let result = prompt_get(&params, ToolProfile::Core).expect("ok");
    let text = result["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.contains("`analyze_codebase`"));
    assert!(!text.contains("`index_codebase`"));
}

#[test]
fn get_review_defaults_base_branch_to_main() {
    let params = json!({
        "name": "review_change_impact",
        "arguments": { "project": "/repo", "change": "rename Foo" }
    });
    let result = prompt_get(&params, ToolProfile::Full).expect("ok");
    let text = result["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.contains("base ref: main"));
    assert!(text.contains("`detect_changes`"));
}

#[test]
fn get_verify_and_ground_available_under_full() {
    for name in ["verify_finding", "ground_prd"] {
        let params = json!({
            "name": name,
            "arguments": { "project": "/repo", "target": "t", "run_id": "r", "finding_id": "f" }
        });
        assert!(prompt_get(&params, ToolProfile::Full).is_ok(), "{name}");
    }
}

// --- Failure arms (criterion 7 / §13 A3) ---

#[test]
fn get_unknown_prompt_name_is_invalid_params() {
    let params = json!({ "name": "no_such_prompt", "arguments": {} });
    let (code, msg) = prompt_get(&params, ToolProfile::Full).unwrap_err();
    assert_eq!(code, INVALID_PARAMS);
    assert_eq!(msg, "Unknown prompt: no_such_prompt");
}

#[test]
fn get_pipeline_prompt_under_core_is_unavailable() {
    let params = json!({
        "name": "verify_finding",
        "arguments": { "run_id": "r", "finding_id": "f" }
    });
    let (code, msg) = prompt_get(&params, ToolProfile::Core).unwrap_err();
    assert_eq!(code, INVALID_PARAMS);
    assert!(msg.contains("not available under the 'core' profile"));
    assert!(msg.contains("verify_finding"));
}

#[test]
fn get_missing_required_argument_is_invalid_params() {
    let params = json!({
        "name": "explore_codebase",
        "arguments": { "project": "/repo" }
    });
    let (code, msg) = prompt_get(&params, ToolProfile::Full).unwrap_err();
    assert_eq!(code, INVALID_PARAMS);
    assert!(msg.contains("question"));
}

#[test]
fn get_empty_required_argument_is_rejected() {
    let params = json!({
        "name": "explore_codebase",
        "arguments": { "project": "/repo", "question": "" }
    });
    let (code, _) = prompt_get(&params, ToolProfile::Full).unwrap_err();
    assert_eq!(code, INVALID_PARAMS);
}

#[test]
fn get_malformed_params_are_rejected() {
    // params not an object
    let (code, _) = prompt_get(&json!("nope"), ToolProfile::Full).unwrap_err();
    assert_eq!(code, INVALID_PARAMS);
    // name not a string
    let (code, _) = prompt_get(&json!({ "name": 7 }), ToolProfile::Full).unwrap_err();
    assert_eq!(code, INVALID_PARAMS);
    // arguments not an object
    let bad_args = json!({ "name": "explore_codebase", "arguments": "x" });
    let (code, _) = prompt_get(&bad_args, ToolProfile::Full).unwrap_err();
    assert_eq!(code, INVALID_PARAMS);
}

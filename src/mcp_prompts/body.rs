//! The text of a prompt: its introduction, its ordered steps with the summaries of `tool_schemas`, and its close.

use serde_json::Value;

use super::string_arg;
use super::workflow::StepSpec;
use crate::tool_profile::ToolProfile;
use crate::tool_schemas;

pub(super) fn render_body(
    name: &str,
    profile: ToolProfile,
    arguments: &Value,
    steps: &[StepSpec],
) -> String {
    let intro = intro_for(name, arguments);
    let closing = closing_for(name);
    let _ = profile; // steps already reflect the profile
    format!(
        "{intro}\n\n\
         AP's tools are strongly ordered — calling them out of order yields an empty or \
         misleading result, not an error. Work them in this order:\n\n\
         {steps}\n\
         {closing}",
        steps = render_steps(steps),
    )
}

fn render_steps(steps: &[StepSpec]) -> String {
    let mut out = String::new();
    for (i, step) in steps.iter().enumerate() {
        // The tool's canonical summary comes from tool_schemas — never copied
        // here. If a tool is renamed out from under a step, the summary lookup
        // returns None and the guarding test fails; we degrade to the raw name
        // rather than emit a stale description.
        let summary =
            tool_schemas::tool_summary(step.tool).unwrap_or_else(|| format!("`{}`", step.tool));
        out.push_str(&format!(
            "{}. `{}` — {} {}\n",
            i + 1,
            step.tool,
            summary,
            step.guidance
        ));
    }
    out
}

fn intro_for(name: &str, arguments: &Value) -> String {
    let arg = |key: &str| string_arg(arguments, key).unwrap_or("");
    match name {
        "explore_codebase" => format!(
            "Explore project \"{}\" to answer: {}",
            arg("project"),
            arg("question")
        ),
        "review_change_impact" => {
            let base = string_arg(arguments, "base_branch").unwrap_or("main");
            format!(
                "Review the impact of \"{}\" in project \"{}\" (base ref: {base}).",
                arg("change"),
                arg("project"),
            )
        }
        "verify_finding" => format!(
            "Run the finding-verification lifecycle for finding \"{}\" in run \"{}\".",
            arg("finding_id"),
            arg("run_id"),
        ),
        "ground_prd" => format!(
            "Ground the PRD input \"{}\" in project \"{}\" against the resolved code graph.",
            arg("target"),
            arg("project"),
        ),
        _ => String::new(),
    }
}

fn closing_for(name: &str) -> &'static str {
    match name {
        "explore_codebase" => {
            "Page any result via next_offset until it is absent. Absence from the graph is \
             NOT proof of absence — a file may be parse-incomplete; verify negatives with \
             query_graph(graph=\"missed\") before concluding a symbol does not exist. Do not \
             modify files."
        }
        "review_change_impact" => {
            "Report affected symbols, callers, tests, communities/processes, and risks. \
             get_impact reports epistemic='lower-bound' when a target is reached via dynamic \
             dispatch — real impact may exceed what is shown. Do not modify files."
        }
        "verify_finding" => {
            "Every step is atomic and persists to disk; append_clarification enforces \
             question/answer alternation and finalize_verification refuses an open or \
             unanswered session. No step calls an LLM — you supply the refined prompt and the \
             clarification turns."
        }
        "ground_prd" => {
            "Only verbatim / exact-name symbol matches count as grounding — cite identifiers \
             in backticks for verbatim priority; an empty matched_symbols is expected and \
             correct when the target cites no real identifiers. Read-only against the graph."
        }
        _ => "",
    }
}

//! The tools that each prompt has the caller run, in order, under a profile, and whether the profile has them all.

use crate::tool_profile::ToolProfile;

/// One step of a prompt's workflow: the tool to call and why/when. The tool's
/// canonical description is NOT stored here — it is pulled from `tool_schemas`.
pub(super) struct StepSpec {
    pub(super) tool: &'static str,
    pub(super) guidance: &'static str,
}

/// The ordered tool workflow for `name` under `profile`, or `None` when no
/// prompt by that name exists. The steps for a real prompt always reference
/// tools; whether the *profile* registers them is checked by `is_available`.
pub(super) fn steps_for(name: &str, profile: ToolProfile) -> Option<Vec<StepSpec>> {
    match name {
        "explore_codebase" => Some(explore_steps(profile)),
        "review_change_impact" => Some(review_steps()),
        "verify_finding" => Some(verify_steps()),
        "ground_prd" => Some(ground_steps()),
        _ => None,
    }
}

fn explore_steps(profile: ToolProfile) -> Vec<StepSpec> {
    // The granular index→resolve→query path exposes internal stages, so it is
    // only offered under `full`. Under `core` the composed `analyze_codebase`
    // (which runs index + resolve + cluster in one call) stands in — the same
    // graph, one call.
    let mut steps = match profile {
        ToolProfile::Full => vec![
            StepSpec {
                tool: "index_codebase",
                guidance: "Parse the tree into a code graph. On a fresh repo you may \
                           instead call analyze_codebase to do index+resolve+cluster at once.",
            },
            StepSpec {
                tool: "resolve_graph",
                guidance: "Resolve cross-file Imports/Calls/Implements/Uses edges before querying.",
            },
        ],
        ToolProfile::Core => vec![StepSpec {
            tool: "analyze_codebase",
            guidance: "One call gives a fully indexed, resolved, clustered graph.",
        }],
    };
    steps.extend([
        StepSpec {
            tool: "query_graph",
            guidance: "Answer structural questions with read-only Cypher; page via next_offset.",
        },
        StepSpec {
            tool: "get_symbol",
            guidance: "Look up an exact qualified name and its immediate edges.",
        },
        StepSpec {
            tool: "get_context",
            guidance: "Get a symbol's grouped 360° relationships before drilling in.",
        },
        StepSpec {
            tool: "search_codebase",
            guidance: "When you have a keyword but not a qualified name, rank symbols first.",
        },
    ]);
    steps
}

fn review_steps() -> Vec<StepSpec> {
    vec![
        StepSpec {
            tool: "detect_changes",
            guidance: "Map the diff to affected symbols, communities, and processes with a risk score.",
        },
        StepSpec {
            tool: "get_impact",
            guidance: "Expand each high-risk symbol's reverse-dependency blast radius; page callers via next_offset.",
        },
        StepSpec {
            tool: "get_symbol",
            guidance: "Inspect an affected symbol's exact definition and edges.",
        },
        StepSpec {
            tool: "query_graph",
            guidance: "Cross-boundary or multi-hop questions the typed tools do not cover.",
        },
    ]
}

fn verify_steps() -> Vec<StepSpec> {
    vec![
        StepSpec {
            tool: "extract_finding",
            guidance: "Normalize the incoming finding to the canonical schema (no LLM).",
        },
        StepSpec {
            tool: "refine_finding",
            guidance:
                "Persist your orchestrator-produced refined prompt over the extracted finding.",
        },
        StepSpec {
            tool: "start_verification",
            guidance: "Open a clarification session against the refined finding.",
        },
        StepSpec {
            tool: "append_clarification",
            guidance: "Append alternating agent_question / user_answer turns until user-ready.",
        },
        StepSpec {
            tool: "finalize_verification",
            guidance: "Consume the user-ready signal and write the verified receipt.",
        },
    ]
}

fn ground_steps() -> Vec<StepSpec> {
    vec![
        StepSpec {
            tool: "prepare_prd_input",
            guidance: "Bundle matched symbols, impacted communities/processes, and graph stats. \
                       Cite identifiers in backticks for verbatim grounding.",
        },
        StepSpec {
            tool: "validate_prd_against_graph",
            guidance: "After the PRD is generated, check it for hallucinated symbols, \
                       community-consistency, and process contradictions.",
        },
    ]
}

/// Whether `name` is a real prompt AND the active profile registers every tool
/// its workflow calls. Mirrors `ToolProfile::allows` for tools: the profile is
/// the registry, so a prompt whose steps the profile cannot run is not offered.
pub(super) fn is_available(name: &str, profile: ToolProfile) -> bool {
    match steps_for(name, profile) {
        Some(steps) => !steps.is_empty() && steps.iter().all(|s| profile.allows(s.tool)),
        None => false,
    }
}

// prd_validator::axis_process — Axis 3: process-impact-contradiction
// findings. Checks whether a resolved claim participates in a process the
// PRD explicitly claimed to be excluded from.
//
// Split out of prd_validator::mod (coding-standards §4.1/§4.2 — see
// verdict.rs's header for the full split rationale).

use super::{ResolvedClaim, ScopeClaim, ValidationFinding};
use crate::graph_store::{GraphStore, Memberships};
use serde_json::json;

/// The processes each resolved claim takes part in, each once, those of its function before those of its method.
pub(super) fn processes_for_resolved(
    store: &GraphStore,
    resolved: &[ResolvedClaim],
) -> Result<Vec<(String, Vec<String>)>, String> {
    let names: Vec<String> = resolved
        .iter()
        .filter_map(|r| r.resolved_qn().cloned())
        .collect();
    let held = [
        Memberships::of_qualified_names(store, "Function", &names)?,
        Memberships::of_qualified_names(store, "Method", &names)?,
    ];
    let processes = |qn: String| {
        let mut out: Vec<String> = Vec::new();
        for name in held.iter().flat_map(|label| label.processes(&qn)) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
        (qn, out)
    };
    Ok(names.into_iter().map(processes).collect())
}

pub(super) fn emit_process_impact(
    scope_claims: &[ScopeClaim],
    processes: &[(String, Vec<String>)],
    findings: &mut Vec<ValidationFinding>,
) {
    for claim in scope_claims {
        let excluded = match claim {
            ScopeClaim::ProcessExclusion { processes: ps } => ps,
            _ => continue,
        };
        for (symbol, actual) in processes {
            for hit in actual.iter().filter(|a| excluded.iter().any(|e| e == *a)) {
                findings.push(ValidationFinding {
                    axis: "process_impact".into(),
                    severity: "critical".into(),
                    message: format!(
                        "PRD claims exclusion of process '{}', but '{}' participates in it",
                        hit, symbol
                    ),
                    symbol: Some(symbol.clone()),
                    details: json!({ "process": hit, "excluded_processes": excluded }),
                });
            }
        }
    }
}

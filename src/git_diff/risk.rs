// git_diff::risk — how far a change reaches: a heuristic score, NOT paper-backed, and how sure the edges are that it
// rests on.

use std::collections::{HashMap, HashSet};

use super::ChangedSymbol;
use crate::clustering;

/// Computes a risk score in [0.0, 1.0] for the set of changed symbols.
///
/// Heuristic formula (not sourced from any published algorithm):
///   risk = 0.6 * avg(processes_per_symbol / max_processes)
///        + 0.4 * (communities_affected / total_communities)
///
/// Rationale: symbols in more processes have higher blast radius (0.6 weight).
/// Changes spanning more communities indicate broader architectural impact
/// (0.4 weight). The weights are arbitrary engineering judgment.
pub(super) fn compute_risk_score(symbols: &[ChangedSymbol], total_communities: u64) -> f64 {
    if symbols.is_empty() {
        return 0.0;
    }

    // Process centrality component
    let max_proc = symbols.iter().map(|s| s.processes.len()).max().unwrap_or(1);
    let max_proc = max_proc.max(1) as f64;
    let avg_proc_ratio: f64 = symbols
        .iter()
        .map(|s| s.processes.len() as f64 / max_proc)
        .sum::<f64>()
        / symbols.len() as f64;

    // Community spread component
    let communities: HashSet<&str> = symbols
        .iter()
        .filter_map(|s| s.community_id.as_deref())
        .collect();
    let total = total_communities.max(1) as f64;
    let community_ratio = communities.len() as f64 / total;

    (0.6 * avg_proc_ratio + 0.4 * community_ratio).min(1.0)
}

/// Qualifies `risk_score` with the epistemic reliability of the graph edges it
/// rests on. For each changed symbol it pulls the depth-1 reverse-dependency
/// edges from `clustering::impact_digests`, then reports the mean edge confidence and why the blast
/// radius of a changed symbol is a lower bound. This SURFACES uncertainty
/// rather than folding invented weights into the risk scalar — `risk_score`'s
/// formula is unchanged. source: epistemic module; checkpoint Phase 1 #2.
pub(super) fn assess_dependency_confidence(
    impacts: &HashMap<String, clustering::ImpactDigest>,
    symbols: &[ChangedSymbol],
) -> (f64, Vec<String>) {
    let mut confidence_sum = 0.0_f64;
    let mut edge_count = 0_usize;
    let mut reasons = Vec::new();

    for sym in symbols {
        let Some(impact) = impacts.get(&sym.qualified_name) else {
            continue;
        };
        confidence_sum += impact.confidences.iter().sum::<f64>();
        edge_count += impact.confidences.len();
        let said = impact.epistemic_reasons.iter();
        reasons.extend(said.map(|reason| format!("{}: {reason}", sym.qualified_name)));
    }

    // No resolved dependents → nothing heuristic to discount; confidence is
    // vacuously full (1.0).
    let mean = if edge_count == 0 {
        1.0
    } else {
        confidence_sum / edge_count as f64
    };
    (mean, reasons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_risk_score_empty() {
        assert_eq!(compute_risk_score(&[], 10), 0.0);
    }

    #[test]
    fn test_compute_risk_score_bounded() {
        let sym = ChangedSymbol {
            qualified_name: "src/main.rs::foo".into(),
            name: "foo".into(),
            label: "Function".into(),
            file_path: "src/main.rs".into(),
            change_type: "modified".into(),
            lines_changed: 5,
            community_id: Some("c0".into()),
            processes: vec!["p1".into(), "p2".into()],
        };
        let score = compute_risk_score(&[sym], 2);
        assert!((0.0..=1.0).contains(&score), "score out of range: {score}");
    }
}

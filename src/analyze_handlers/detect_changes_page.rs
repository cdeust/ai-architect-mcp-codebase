//! The `detect_changes` response: the changed symbols, communities, processes and reasons of one change, and with a
//! base snapshot (issue #319) the symbols of its side, paged as one sequence.

use crate::decisions::graph_boundary::Change;
use crate::git_diff::{ChangedSymbol, DiffAnalysis};
use crate::response_budget::{per_section_chars, ListsPage};
use serde_json::{json, Value};

/// Prefix of every base-side reason in the merged `epistemic_reasons`: the base side's reasons speak of the base
/// graph, not of `graph_path`.
const BASE_REASON_PREFIX: &str = "base snapshot: ";

/// `base` is the base snapshot's side of the change with the path of its graph. A lower-bound base side makes the
/// whole answer one.
pub(super) fn response(
    analysis: &DiffAnalysis,
    base: Option<(&DiffAnalysis, &str)>,
    offset: u64,
) -> Result<Value, String> {
    let base_side = base.map(|(side, _)| side);
    // Two sections' share: the rest of the response is for the envelope.
    let page = ListsPage::of(lists(analysis, base_side), offset, 2 * per_section_chars())?;
    // The analysis has said what it read of its own side.
    let change = Change {
        some_symbol_is_lower: analysis.is_lower_bound(),
        some_part_is_unread: false,
        base_is_lower: base_side.is_some_and(DiffAnalysis::is_lower_bound),
    };
    let mut out = json!({
        "stage": 3,
        "status": "ok",
        "tool": "detect_changes",
        "files_changed": analysis.files_changed,
        "risk_score": format!("{:.4}", analysis.risk_score),
        // Epistemic qualification of risk_score: the mean confidence of the
        // reverse-dependency edges the risk rests on, and whether any changed
        // symbol's blast radius is a lower bound (true risk may exceed score).
        // source: git_diff::risk::assess_dependency_confidence.
        "mean_dependency_confidence": format!("{:.2}", analysis.mean_dependency_confidence),
        "epistemic": change.decide()?.as_str(),
        "next_steps": next_steps(analysis, base_side),
    });
    for list in [
        "symbols_affected",
        "communities_affected",
        "processes_affected",
        "epistemic_reasons",
    ] {
        write_list(&mut out, &page, list, list);
    }
    if let Some((side, graph_path)) = base {
        let mut section = json!({ "graph_path": graph_path, "epistemic": side.epistemic });
        write_list(&mut section, &page, BASE_SYMBOLS, "symbols_affected");
        out["base_snapshot"] = section;
    }
    page.write_cursor(&mut out);
    Ok(out)
}

/// The base snapshot's list, by its path in the response.
const BASE_SYMBOLS: &str = "base_snapshot.symbols_affected";

fn lists(analysis: &DiffAnalysis, base: Option<&DiffAnalysis>) -> Vec<(&'static str, Vec<Value>)> {
    let mut reasons = analysis.epistemic_reasons.clone();
    let of_base = base.iter().flat_map(|side| &side.epistemic_reasons);
    reasons.extend(of_base.map(|reason| format!("{BASE_REASON_PREFIX}{reason}")));
    let texts = |list: &[String]| list.iter().map(|text| json!(text)).collect::<Vec<Value>>();
    let mut lists = vec![("symbols_affected", symbols(&analysis.symbols_affected))];
    lists.extend(base.map(|side| (BASE_SYMBOLS, symbols(&side.symbols_affected))));
    lists.push((
        "communities_affected",
        texts(&analysis.communities_affected),
    ));
    lists.push(("processes_affected", texts(&analysis.processes_affected)));
    lists.push(("epistemic_reasons", texts(&reasons)));
    lists
}

fn symbols(changed: &[ChangedSymbol]) -> Vec<Value> {
    changed.iter().map(|symbol| json!(symbol)).collect()
}

/// The entries of `list` on this page, how many there are in all, and whether the page lacks some.
fn write_list(out: &mut Value, page: &ListsPage, list: &str, key: &str) {
    let items = page.items(list);
    out[key] = json!(items);
    out[format!("{key}_count")] = json!(page.total(list));
    out[format!("{key}_truncated")] = json!(items.len() < page.total(list));
}

/// Suggests follow-up tools after a `detect_changes` result. Graph-grounded:
/// each hint is gated on a present dimension of the analysis.
fn next_steps(analysis: &DiffAnalysis, base: Option<&DiffAnalysis>) -> Value {
    let mut steps = Vec::new();
    if !analysis.symbols_affected.is_empty() {
        steps.push(
            "drill into a changed symbol's blast radius: get_impact on a \
             `symbols_affected[].qualified_name`"
                .to_string(),
        );
    }
    if base.is_some_and(|b| !b.symbols_affected.is_empty()) {
        steps.push(
            "who depended on a removed or rewritten symbol: get_impact with \
             graph_path = `base_snapshot.graph_path` on a \
             `base_snapshot.symbols_affected[].qualified_name`"
                .to_string(),
        );
    }
    // Dependency reasons (dynamic dispatch, heuristic edges) are what
    // lsp_resolve can tighten; a coverage gap (issue #446) is not.
    if analysis.epistemic_reasons.len() > analysis.coverage_gap_count {
        steps.push(
            "risk is a lower bound (see `epistemic_reasons`) — run lsp_resolve to \
             tighten dynamic-dispatch edges before trusting the score"
                .to_string(),
        );
    }
    if analysis.coverage_gap_count > 0 {
        steps.push(
            "some changes reach no indexed symbol (see `epistemic_reasons`) — read \
             those hunks directly: their impact is not in the score"
                .to_string(),
        );
    }
    json!(steps)
}

#[cfg(test)]
mod tests {
    use super::super::do_detect_changes;
    use super::*;
    use crate::response_budget::MAX_RESPONSE_CHARS;

    /// Codex security review of PR #482: a dense file of constants changes
    /// thousands of symbols. Every page is within the response budget, and the
    /// pages together hold every symbol, each with its impact.
    #[test]
    fn the_pages_of_a_huge_change_hold_every_symbol_once() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let line: String = (0..3000)
            .map(|n| format!("pub const C{n}: u32 = {n}; "))
            .collect();
        std::fs::write(src.join("lib.rs"), format!("{line}\n")).unwrap();
        let graph = root.path().join("graph");
        crate::indexer::index_codebase(&src, &graph).unwrap();
        let diff = "diff --git a/lib.rs b/lib.rs\n--- a/lib.rs\n+++ b/lib.rs\n@@ -1,1 +1,1 @@\n-old\n+new\n";
        let (mut names, mut offset) = (Vec::new(), Some(0));
        while let Some(at) = offset {
            let args = json!({"graph_path": graph, "diff_text": diff, "offset": at});
            let out = do_detect_changes(&args).unwrap();
            assert_eq!(out["symbols_affected_count"], 3000);
            assert_eq!(
                out["epistemic"], "no-known-gap",
                "{}",
                out["epistemic_reasons"]
            );
            for told in ["risk_score", "communities_affected", "processes_affected"] {
                assert!(out.get(told).is_some(), "the answer lacks {told}");
            }
            assert!(out.to_string().len() <= MAX_RESPONSE_CHARS);
            let page = out["symbols_affected"].as_array().unwrap().iter();
            names.extend(page.map(|s| s["name"].as_str().unwrap().to_string()));
            offset = out["next_offset"].as_u64();
            assert_eq!(out["truncated"], offset.is_some());
        }
        assert_eq!(names.len(), 3000);
        assert_eq!(
            names
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3000
        );
    }

    fn analysis(reasons: usize, gaps: usize) -> DiffAnalysis {
        DiffAnalysis {
            files_changed: 1,
            symbols_affected: Vec::new(),
            communities_affected: Vec::new(),
            processes_affected: Vec::new(),
            risk_score: 0.0,
            mean_dependency_confidence: 1.0,
            epistemic: "lower-bound",
            epistemic_reasons: vec!["r".to_string(); reasons],
            coverage_gap_count: gaps,
        }
    }

    fn mentions(steps: &Value, needle: &str) -> bool {
        steps
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s.as_str().unwrap().contains(needle))
    }

    /// Issue #446 review: lsp_resolve tightens dependency edges, not coverage.
    #[test]
    fn lsp_resolve_only_for_dependency_reasons() {
        let dep_only = next_steps(&analysis(1, 0), None);
        assert!(mentions(&dep_only, "lsp_resolve"));
        assert!(!mentions(&dep_only, "reach no indexed symbol"));
        let gap_only = next_steps(&analysis(1, 1), None);
        assert!(!mentions(&gap_only, "lsp_resolve"));
        assert!(mentions(&gap_only, "reach no indexed symbol"));
        let both = next_steps(&analysis(2, 1), None);
        assert!(mentions(&both, "lsp_resolve"));
        assert!(mentions(&both, "reach no indexed symbol"));
    }
}

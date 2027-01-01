// git_diff — maps git diff changed lines to affected symbols in the code graph.
//
// Three entry points:
//   1. analyze_diff(store, diff_text) — parse raw unified diff text
//   2. analyze_git_diff(store, codebase_path, base_ref, head_ref) — run git diff
//   3. compare_snapshots(head_store, base_store, refs) — the same git diff read against one graph per ref: lines
//      of the head snapshot go to its symbols, lines the change removes from
//      the base snapshot go to the base graph's symbols (issue #319)
//
// Each changed line is attributed to the innermost graph symbols whose
// [start_line, end_line] range holds it (`symbols`). Each affected symbol is
// enriched with community and process membership. A change no symbol holds (a
// line or a pure removal outside every symbol, blank-only ones excepted; a path
// with no indexed File; an added or deleted file with no symbol; an unreadable
// or binary section; a rename with no hunk; `Only in` lines; diff text with no
// readable section) or a failed symbol load makes the answer `lower-bound`
// (issue #446).

use crate::clustering;
use crate::decisions::git_history::{Extent, Kind, Range};
use crate::decisions::graph_boundary::{Boundary, Change};
use crate::decisions::Answer;
use crate::graph_store::GraphStore;
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::Path;

mod command;
mod coverage;
mod headers;
mod merge;
mod parse;
mod risk;
mod snapshots;
mod symbols;

use command::git_diff_text;
use coverage::{coverage_gap, unread_text};
use merge::merge_by_path;
pub(crate) use parse::{parse_unified_diff, FileHunk};
use risk::{assess_dependency_confidence, compute_risk_score};
pub use snapshots::{compare_snapshots, RefRange, SnapshotComparison};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ChangedSymbol {
    pub qualified_name: String,
    pub name: String,
    pub label: String,
    pub file_path: String,
    pub change_type: String, // "modified", "added", "deleted"
    pub lines_changed: u64,
    pub community_id: Option<String>,
    pub processes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffAnalysis {
    pub files_changed: u64,
    pub symbols_affected: Vec<ChangedSymbol>,
    pub communities_affected: Vec<String>,
    pub processes_affected: Vec<String>,
    pub risk_score: f64,
    /// Mean confidence of the depth-1 reverse-dependency edges of the changed
    /// symbols (stored edge `confidence`, else the per-relation-type floor).
    /// 1.0 when the changed symbols have no resolved dependents. A value < 1.0
    /// means the blast radius `risk_score` is computed over rests partly on
    /// heuristically-resolved edges — read `risk_score` as itself uncertain.
    /// source: epistemic module; clustering::get_impact per-edge confidence.
    pub mean_dependency_confidence: f64,
    /// `lower-bound` (issue #446) when part of a file's diff could not be
    /// read (malformed, truncated or path-less), a section is binary, a path
    /// has no indexed File, an added or deleted file holds no indexed symbol,
    /// a changed line or pure removal of a modified or added file lies in no
    /// indexed symbol (blank-only ones excepted), or the symbol load failed;
    /// or when a changed symbol's impact is itself a lower bound (dynamic
    /// dispatch, heuristic edges, unresolved call sites). `no-known-gap` otherwise.
    /// source: epistemic module.
    pub epistemic: &'static str,
    /// Carriers of epistemic uncertainty (empty when `no-known-gap`): a changed
    /// symbol and why its impact under-counts, a changed file and why some of
    /// its changes reach no symbol, or one diff-level reason when the query
    /// loading the changed files' symbols failed (issue #446).
    pub epistemic_reasons: Vec<String>,
    /// How many of `epistemic_reasons` are coverage gaps (a changed file whose
    /// changes partly or wholly reach no symbol, or a failed symbol load) rather than
    /// dependency uncertainty. Internal: read by `next_steps`, not emitted.
    #[serde(skip)]
    pub coverage_gap_count: usize,
}

impl DiffAnalysis {
    pub(crate) fn is_lower_bound(&self) -> bool {
        self.epistemic == Boundary::LowerBound.as_str()
    }
}

// ---------------------------------------------------------------------------
// Symbol mapping — lines to graph nodes
// ---------------------------------------------------------------------------

/// The changed symbols of one file, plus why the file's changes may be
/// under-counted (none when every changed line lies in a symbol).
fn map_lines_to_symbols(
    loaded: &symbols::DiffSymbols,
    hunk: &FileHunk,
) -> Result<(Vec<ChangedSymbol>, Option<String>), String> {
    let kind = hunk.kind()?;
    let attribution = loaded.attribute(hunk);
    let coverage_gap = coverage_gap(hunk, &attribution);
    let mut changed = Vec::new();
    for c in attribution.candidates {
        let symbol = Range {
            of_a_modified_file: kind == Kind::Modified,
            has_a_changed_line: c.overlap > 0,
        };
        let lines_changed = match symbol.decide()? {
            Extent::Untouched => continue,
            Extent::Lines => c.overlap,
            Extent::Whole => c.end.saturating_sub(c.start).saturating_add(1),
        };
        changed.push(ChangedSymbol {
            lines_changed,
            qualified_name: c.qualified_name,
            name: c.name,
            label: c.label.to_string(),
            file_path: hunk.file_path.clone(),
            change_type: kind.name().to_string(),
            community_id: None,
            processes: Vec::new(),
        });
    }
    Ok((changed, coverage_gap))
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

pub fn analyze_diff(store: &GraphStore, diff_text: &str) -> Result<DiffAnalysis, String> {
    let hunks = merge_by_path(parse_unified_diff(diff_text)?);
    build_analysis(store, &hunks, unread_text(diff_text, hunks.is_empty()))
}

pub fn analyze_git_diff(
    store: &GraphStore,
    codebase_path: &Path,
    base_ref: &str,
    head_ref: &str,
) -> Result<DiffAnalysis, String> {
    let diff_text = git_diff_text(codebase_path, base_ref, head_ref)?;
    analyze_diff(store, &diff_text)
}

/// Every hunk's changed symbols into `out`; returns the coverage gaps.
fn map_all_hunks(
    store: &GraphStore,
    hunks: &[FileHunk],
    out: &mut Vec<ChangedSymbol>,
) -> Result<Vec<String>, String> {
    let mut coverage_gaps: Vec<String> = Vec::new();
    let paths: Vec<&str> = hunks.iter().map(|h| h.file_path.as_str()).collect();
    let loaded = symbols::DiffSymbols::load(store, &paths)?;
    for hunk in hunks {
        let (symbols, gap) = map_lines_to_symbols(&loaded, hunk)?;
        out.extend(symbols);
        coverage_gaps.extend(gap);
    }
    Ok(coverage_gaps)
}

/// `unread` says what the text of the diff leaves out of its hunks.
pub(super) fn build_analysis(
    store: &GraphStore,
    hunks: &[FileHunk],
    unread: Vec<String>,
) -> Result<DiffAnalysis, String> {
    let mut all_symbols: Vec<ChangedSymbol> = Vec::new();
    let mut coverage_gaps = map_all_hunks(store, hunks, &mut all_symbols)?;
    coverage_gaps.extend(unread);
    // One read of the graph for the whole diff: an indexed file can hold tens of thousands of symbols on one line
    // (Codex security review of PR #482), and every one of them gets its community, processes and dependents.
    let names: Vec<String> = all_symbols
        .iter()
        .map(|s| s.qualified_name.clone())
        .collect();
    let impacts = clustering::impact_digests(store, &names)?;
    for symbol in &mut all_symbols {
        if let Some(impact) = impacts.get(&symbol.qualified_name) {
            symbol.community_id = impact.communities.first().cloned();
            symbol.processes = impact.processes.clone();
        }
    }

    // Sorted sets, so that a page of them is the same on every call.
    let communities = all_symbols.iter().filter_map(|s| s.community_id.clone());
    let communities: BTreeSet<String> = communities.collect();
    let processes = all_symbols.iter().flat_map(|s| s.processes.iter().cloned());
    let processes: BTreeSet<String> = processes.collect();

    let total_communities = store.count_label("Community")?;
    let risk_score = compute_risk_score(&all_symbols, total_communities);
    let (mean_dependency_confidence, mut epistemic_reasons) =
        assess_dependency_confidence(&impacts, &all_symbols);
    // A change no symbol carries is a change the risk does not see: the answer
    // is a lower bound, never `no-known-gap` (issue #446).
    let change = Change {
        some_symbol_is_lower: impacts
            .values()
            .any(|impact| impact.epistemic == Boundary::LowerBound),
        some_part_is_unread: !coverage_gaps.is_empty(),
        base_is_lower: false,
    };
    let coverage_gap_count = coverage_gaps.len();
    epistemic_reasons.extend(coverage_gaps);

    Ok(DiffAnalysis {
        files_changed: hunks.len() as u64,
        symbols_affected: all_symbols,
        communities_affected: communities.into_iter().collect(),
        processes_affected: processes.into_iter().collect(),
        risk_score,
        mean_dependency_confidence,
        epistemic: change.decide()?.as_str(),
        epistemic_reasons,
        coverage_gap_count,
    })
}

#[cfg(test)]
mod tests;

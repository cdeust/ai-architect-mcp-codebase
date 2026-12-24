//! `query_graph(graph="missed")` (issue #57): every file, extension and directory the index does not cover,
//! page by page, so an agent can pivot to grep for each one.

use crate::indexer::coverage::{self, CoverageKind, CoverageReport};
use crate::indexing_handlers_coverage::coverage_summary;
use crate::response_budget::{PageFields, MAX_RESPONSE_CHARS};
use serde_json::{json, Value};
use std::path::Path;

/// Line ranges in one entry. A file with more of them has several entries.
/// source: the examples of the summary carry as many, so an entry never outgrows a page.
const RANGES_PER_ENTRY: usize = crate::indexing_handlers::COVERAGE_LIST_CAP;

/// A graph without a coverage record answers `coverage: null`, which is NOT a completeness claim: the
/// index may predate coverage tracking.
pub(crate) fn query_missed_response(graph_path: &Path, offset: u64) -> Result<Value, String> {
    let report = graph_path.parent().map(coverage::coverage_path);
    let Some(report) = report.and_then(|path| coverage::load(&path)) else {
        return Ok(json!({
            "stage": 3,
            "status": "ok",
            "tool": "query_graph",
            "graph": "missed",
            "coverage": Value::Null,
            "note": "No coverage sidecar for this graph (indexed before coverage \
                     tracking, or the sidecar was not carried alongside the graph). \
                     Absence of coverage data is NOT a completeness guarantee — \
                     re-index to generate it.",
        }));
    };
    let mut out = json!({
        "stage": 3,
        "status": "ok",
        "tool": "query_graph",
        "graph": "missed",
        "coverage": coverage_summary(&report),
        "note": "These files/ranges are where the index is known to be incomplete \
                 — prefer grep for them before trusting a negative graph result. \
                 `coverage` shows examples of each kind; `missed` lists every one, \
                 page by page: call again with offset=next_offset until it is null.",
    });
    let page = PageFields {
        offset,
        room: MAX_RESPONSE_CHARS.saturating_sub(out.to_string().len()),
    };
    page.fill(&mut out, "missed", entries(&report))?;
    Ok(out)
}

/// Every gap in one stable order: files by path, then extensions, then pruned directories.
fn entries(report: &CoverageReport) -> Vec<Value> {
    let mut all = Vec::new();
    for (path, file) in &report.files {
        let kind = kind_name(file.kind);
        if file.error_ranges.is_empty() {
            all.push(json!({"kind": kind, "path": path, "reason": file.detail}));
        }
        for ranges in file.error_ranges.chunks(RANGES_PER_ENTRY) {
            all.push(json!({"kind": kind, "path": path, "error_ranges": ranges}));
        }
    }
    for (extension, count) in report.no_extraction.iter().flatten() {
        all.push(json!({"kind": "no_extraction", "extension": extension, "count": count}));
    }
    for (path, reason) in &report.pruned_dirs {
        all.push(json!({"kind": "pruned_dir", "path": path, "reason": reason}));
    }
    all
}

/// The key of this kind in the coverage summary.
fn kind_name(kind: CoverageKind) -> &'static str {
    match kind {
        CoverageKind::ParsePartial => "parse_incomplete",
        CoverageKind::Skipped => "skipped",
        CoverageKind::Quarantined => "quarantined",
        CoverageKind::OutsideBuildTargets => "outside_build_targets",
        CoverageKind::UnlinkedFile => "unlinked_file",
        CoverageKind::FeatureGated => "feature_gated",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indexer::coverage::FileCoverage;

    /// 50 files of each kind were shown, 25 directories, and 64 ranges of a file: the rest had no way out.
    #[test]
    fn every_gap_of_a_large_repository_is_listed_once() {
        let mut report = CoverageReport::new("full", 1);
        let gap = |kind, detail: &str, error_ranges| FileCoverage {
            kind,
            detail: detail.into(),
            error_ranges,
        };
        for i in 0..3_000 {
            let file = gap(CoverageKind::Skipped, "file_too_large", vec![]);
            report.files.insert(format!("src/skipped_{i:04}.rs"), file);
            let reason = "vendored".to_string();
            report.pruned_dirs.insert(format!("dir_{i:04}"), reason);
        }
        let ranges: Vec<(u32, u32)> = (0..1_000).map(|i| (3 * i + 1, 3 * i + 2)).collect();
        let file = gap(CoverageKind::ParsePartial, "", ranges.clone());
        report.files.insert("src/broken.rs".into(), file);
        report.no_extraction = Some((0..200).map(|i| (format!("x{i:03}"), 1)).collect());
        let dir = tempfile::tempdir().unwrap();
        coverage::save(&coverage::coverage_path(dir.path()), &report).unwrap();

        let (mut seen, mut offset) = (Vec::new(), Some(0));
        while let Some(at) = offset {
            let page = query_missed_response(&dir.path().join("graph"), at).unwrap();
            assert!(page.to_string().len() <= MAX_RESPONSE_CHARS);
            seen.extend(page["missed"].as_array().unwrap().clone());
            offset = page["next_offset"].as_u64();
            assert_eq!(page["truncated"], offset.is_some());
        }
        assert_eq!(seen, entries(&report));
        fn of<'a>(seen: &'a [Value], kind: &'a str) -> impl Iterator<Item = &'a Value> {
            seen.iter().filter(move |e| e["kind"] == kind)
        }
        assert_eq!(of(&seen, "skipped").count(), 3_000);
        assert_eq!(of(&seen, "pruned_dir").count(), 3_000);
        assert_eq!(of(&seen, "no_extraction").count(), 200);
        let listed: Vec<Value> = of(&seen, "parse_incomplete")
            .flat_map(|e| e["error_ranges"].as_array().unwrap().clone())
            .collect();
        assert_eq!(json!(listed), json!(ranges));
        assert!(kind_name(CoverageKind::Quarantined) == "quarantined");
    }
}

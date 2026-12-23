//! Coverage witness shared by full and incremental TypeScript import analysis.

use super::{
    coverage::{CoverageKind, CoverageReport, FileCoverage, UNREADABLE_WALK_DETAIL},
    IndexOptions,
};
use std::collections::BTreeSet;

fn unreadable_directory(gap: &FileCoverage) -> bool {
    gap.kind == CoverageKind::Skipped && gap.detail == UNREADABLE_WALK_DETAIL
}

/// Competing sibling modules can have non-TypeScript extensions, so a
/// language-filtered walk cannot attest their absence. A directory not entered
/// is different: keep its exact path rather than hiding unrelated imports.
pub(crate) fn unavailable_paths<'a>(
    options: &IndexOptions,
    coverage: &'a CoverageReport,
) -> Option<BTreeSet<&'a str>> {
    if options.language_filter.is_some()
        || coverage
            .files
            .values()
            .any(|gap| !unreadable_directory(gap) && !gap.content_unread())
    {
        return None;
    }
    let gaps = coverage.files.iter();
    let unreadable = gaps.filter(|(_, gap)| unreadable_directory(gap));
    let unreadable = unreadable.map(|(path, _)| path);
    Some(
        coverage
            .pruned_dirs
            .keys()
            .chain(unreadable)
            .map(String::as_str)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indexer::coverage::CoverageCollector;

    #[test]
    fn ts_coverage_keeps_typed_unreadable_directories_and_prunes() {
        let options = IndexOptions::default();
        for mode in ["full", "incremental"] {
            let mut coverage = CoverageReport::new(mode, 3);
            coverage
                .pruned_dirs
                .insert("nested".into(), "nested repository".into());
            coverage.files.insert(
                "app/worker".into(),
                FileCoverage {
                    kind: CoverageKind::Skipped,
                    detail: UNREADABLE_WALK_DETAIL.into(),
                    error_ranges: Vec::new(),
                },
            );
            assert_eq!(
                unavailable_paths(&options, &coverage),
                Some(BTreeSet::from(["app/worker", "nested"]))
            );
            // The links of a file too large to scan are unknown; the file itself is not.
            let mut collector = CoverageCollector::default();
            collector.record_content_skipped("notes.md", "oversized");
            coverage.files.extend(collector.into_files());
            assert_eq!(
                unavailable_paths(&options, &coverage),
                Some(BTreeSet::from(["app/worker", "nested"]))
            );
            coverage.files.get_mut("app/worker").unwrap().kind = CoverageKind::Quarantined;
            assert_eq!(unavailable_paths(&options, &coverage), None);
        }
    }
}

//! Coverage witness shared by full and incremental TypeScript import analysis.

use super::{coverage::CoverageReport, IndexOptions};
use crate::decisions::source_file::{Gap, Hidden, Scope, Witness};
use std::collections::BTreeSet;

/// Competing sibling modules can have non-TypeScript extensions, so a
/// language-filtered walk cannot attest their absence. A directory not entered
/// is different: keep its exact path rather than hiding unrelated imports.
pub(crate) fn unavailable_paths<'a>(
    options: &IndexOptions,
    coverage: &'a CoverageReport,
) -> Result<Option<BTreeSet<&'a str>>, String> {
    let mut hidden: BTreeSet<&str> = coverage.pruned_dirs.keys().map(String::as_str).collect();
    let mut scope = Scope {
        is_partial: options.language_filter.is_some(),
        some_gap_hides_any: false,
    };
    for (path, gap) in &coverage.files {
        let gap = Gap {
            is_oversized: gap.oversized(),
            is_an_unlisted_directory: gap.unlisted_directory(),
            is_known_by_name: gap.content_unread(),
        };
        match gap.decide()? {
            Hidden::Nothing => {}
            Hidden::ItsPath => {
                hidden.insert(path);
            }
            Hidden::AnyModule => scope.some_gap_hides_any = true,
        }
    }
    Ok((scope.decide()? == Witness::Known).then_some(hidden))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indexer::coverage::{
        CoverageCollector, CoverageKind, FileCoverage, UNREADABLE_WALK_DETAIL,
    };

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
                unavailable_paths(&options, &coverage).unwrap(),
                Some(BTreeSet::from(["app/worker", "nested"]))
            );
            // The links of a file too large to scan are unknown; the file itself is not.
            let mut collector = CoverageCollector::default();
            collector.record_content_skipped("notes.md", "oversized");
            coverage.files.extend(collector.into_files());
            assert_eq!(
                unavailable_paths(&options, &coverage).unwrap(),
                Some(BTreeSet::from(["app/worker", "nested"]))
            );
            let mut collector = CoverageCollector::default();
            let large = crate::indexer::source_text::oversized(u64::MAX);
            collector.record_skipped("app/bundle.js", large);
            coverage.files.extend(collector.into_files());
            assert_eq!(
                unavailable_paths(&options, &coverage).unwrap(),
                Some(BTreeSet::from(["app/bundle.js", "app/worker", "nested"])),
                "one large bundle hides its own path alone",
            );
            coverage.files.get_mut("app/worker").unwrap().kind = CoverageKind::Quarantined;
            assert_eq!(unavailable_paths(&options, &coverage).unwrap(), None);
        }
    }
}

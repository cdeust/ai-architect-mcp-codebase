//! Coverage witness shared by full and incremental Python import analysis.

use super::{
    coverage::{CoverageKind, CoverageReport, UNREADABLE_WALK_DETAIL},
    IndexOptions,
};
use crate::parser::Language;
use std::{collections::BTreeSet, path::Path};

/// The witness is available only for a Python-readable indexing scope.
/// Separately record the exact paths whose contents the walk could not see:
/// a read_dir failure is a Skipped gap keyed by the directory itself, not
/// by a Python filename. A missing package at that path is not a negative.
pub(crate) fn unavailable_paths<'a>(
    options: &IndexOptions,
    coverage: &'a CoverageReport,
) -> Option<BTreeSet<&'a str>> {
    if !matches!(options.language_filter, None | Some(Language::Python))
        || !options.exclude_dirs.canonical_entries().is_empty()
        || coverage.files.keys().any(|path| {
            Path::new(path)
                .extension()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|ext| ext.eq_ignore_ascii_case("py"))
        })
    {
        return None;
    }
    Some(
        coverage
            .pruned_dirs
            .keys()
            .map(String::as_str)
            .chain(coverage.files.iter().filter_map(|(path, gap)| {
                (gap.kind == CoverageKind::Skipped && gap.detail == UNREADABLE_WALK_DETAIL)
                    .then_some(path.as_str())
            }))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indexer::coverage::FileCoverage;

    #[test]
    fn unavailable_python_paths_merge_typed_walk_gaps_with_prunes() {
        let options = IndexOptions::default();
        for mode in ["full", "incremental"] {
            let mut coverage = CoverageReport::new(mode, 3);
            coverage
                .pruned_dirs
                .insert("target".into(), "build directory".into());
            let gap = |kind, detail: &str| FileCoverage {
                kind,
                detail: detail.into(),
                error_ranges: Vec::new(),
            };
            coverage.files.insert(
                "app/vendor".into(),
                gap(CoverageKind::Skipped, UNREADABLE_WALK_DETAIL),
            );
            coverage.files.insert(
                "unrelated.rs".into(),
                gap(CoverageKind::Skipped, "parse timeout"),
            );
            coverage.files.insert(
                "elsewhere".into(),
                gap(CoverageKind::Quarantined, UNREADABLE_WALK_DETAIL),
            );
            assert_eq!(
                unavailable_paths(&options, &coverage),
                Some(BTreeSet::from(["app/vendor", "target"])),
            );
            coverage.files.insert(
                "app/unknown.PY".into(),
                gap(CoverageKind::ParsePartial, "missing syntax"),
            );
            assert_eq!(unavailable_paths(&options, &coverage), None);
        }
    }
}

//! Coverage witness shared by full and incremental Python import analysis.

use super::{coverage::CoverageReport, IndexOptions};
use crate::decisions::source_file::{Hidden, PythonGap, Scope, Witness};
use crate::parser::Language;
use std::{collections::BTreeSet, path::Path};

/// The witness is available only for a Python-readable indexing scope.
/// Separately record the exact paths whose contents the walk could not see:
/// a read_dir failure is a Skipped gap keyed by the directory itself, not
/// by a Python filename. A missing package at that path is not a negative.
/// A Python file past the parser's size is one path as well: one large
/// generated module leaves the imports of the others resolved.
pub(crate) fn unavailable_paths<'a>(
    options: &IndexOptions,
    coverage: &'a CoverageReport,
) -> Result<Option<BTreeSet<&'a str>>, String> {
    let mut hidden: Vec<&str> = coverage.pruned_dirs.keys().map(String::as_str).collect();
    let mut scope = Scope {
        is_partial: !matches!(options.language_filter, None | Some(Language::Python))
            || !options.exclude_dirs.canonical_entries().is_empty(),
        some_gap_hides_any: false,
    };
    for (path, gap) in &coverage.files {
        let gap = PythonGap {
            is_a_module: is_python(path),
            is_oversized: gap.oversized(),
            is_an_unlisted_directory: gap.unlisted_directory(),
        };
        match gap.decide()? {
            Hidden::Nothing => {}
            Hidden::ItsPath => hidden.push(path),
            Hidden::AnyModule => scope.some_gap_hides_any = true,
        }
    }
    let modules = hidden.iter().filter_map(|path| binary_module_stem(path));
    let hidden = modules.chain(hidden.iter().copied()).collect();
    Ok((scope.decide()? == Witness::Known).then_some(hidden))
}

fn is_python(path: &str) -> bool {
    let extension = Path::new(path).extension();
    extension.is_some_and(|ext| ext.eq_ignore_ascii_case("py"))
}

/// A conventional bytecode or extension file that could compete with a .py
/// module, without assuming the target interpreter's platform or ABI suffix.
/// `pkg/mod.<abi>.so` competes at `pkg/mod`, and `pkg/mod/__init__.pyd` at
/// the same package path. This is a conservative name check, not a loader.
pub(crate) fn binary_module_stem(path: &str) -> Option<&str> {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (base, extension) = name.rsplit_once('.')?;
    let stem = if extension.eq_ignore_ascii_case("pyc") {
        base
    } else if extension.eq_ignore_ascii_case("so") || extension.eq_ignore_ascii_case("pyd") {
        base.split('.').next()?
    } else {
        return None;
    };
    if stem.is_empty() || stem.contains('.') {
        return None;
    }
    if stem == "__init__" && !parent.is_empty() {
        return Some(parent);
    }
    Some(&path[..path.len() - name.len() + stem.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indexer::coverage::{CoverageKind, FileCoverage, UNREADABLE_WALK_DETAIL};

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
                unavailable_paths(&options, &coverage).unwrap(),
                Some(BTreeSet::from(["app/vendor", "target"])),
            );
            coverage.files.insert(
                "app/generated.py".into(),
                gap(
                    CoverageKind::Skipped,
                    &crate::indexer::source_text::oversized(u64::MAX),
                ),
            );
            assert_eq!(
                unavailable_paths(&options, &coverage).unwrap(),
                Some(BTreeSet::from(["app/generated.py", "app/vendor", "target"])),
                "one large module hides its own path alone",
            );
            coverage.files.insert(
                "app/unknown.PY".into(),
                gap(CoverageKind::ParsePartial, "missing syntax"),
            );
            assert_eq!(unavailable_paths(&options, &coverage).unwrap(), None);
        }
    }
}

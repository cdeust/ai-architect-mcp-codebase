//! Whether the Java facts of a graph cover its whole codebase, shared by the full and the incremental index.

use super::{coverage::CoverageReport, IndexOptions};
use std::path::Path;

pub(super) fn java_facts_complete(options: &IndexOptions, coverage: &CoverageReport) -> bool {
    matches!(
        options.language_filter,
        None | Some(crate::parser::Language::Java)
    ) && coverage.files.keys().all(|p| !java_source_path(p))
}

fn java_source_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("java"))
}

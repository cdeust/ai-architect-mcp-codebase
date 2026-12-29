//! What the pass reads in each file, or the gap that says why it read nothing.

use std::path::Path;

use super::{dockerfile, k8s, kustomize, IacGaps};
use crate::indexer::source_text::{self, SourceText};

#[derive(Default)]
pub(super) struct ParsedIac {
    pub(super) dockerfiles: Vec<(String, dockerfile::DockerfileInfo)>,
    pub(super) manifests: Vec<(String, Vec<k8s::K8sDoc>)>,
    pub(super) kustomizations: Vec<(String, kustomize::Kustomization)>,
}

pub(super) fn parse_dockerfile(path: &Path, rel: &str, parsed: &mut ParsedIac, gaps: &mut IacGaps) {
    let Some(src) = read_text(path, rel, gaps) else {
        return;
    };
    match dockerfile::parse(&src) {
        Some(info) => parsed.dockerfiles.push((rel.to_string(), info)),
        // A Dockerfile with no FROM is a parse gap: it is IaC we could not
        // interpret (issue #63 criterion 4), not a silent skip.
        None => gaps.partial.push((
            rel.to_string(),
            vec![(1, src.lines().count().max(1) as u32)],
        )),
    }
}

pub(super) fn parse_kustomization(
    path: &Path,
    rel: &str,
    parsed: &mut ParsedIac,
    gaps: &mut IacGaps,
) {
    let Some(src) = read_text(path, rel, gaps) else {
        return;
    };
    parsed
        .kustomizations
        .push((rel.to_string(), kustomize::parse(&src)));
}

pub(super) fn parse_manifest(path: &Path, rel: &str, parsed: &mut ParsedIac, gaps: &mut IacGaps) {
    let src = match source_text::read(path) {
        SourceText::Text(text) => text,
        // Whether it is a manifest is unknown, so the file is named.
        SourceText::Oversized(size) => {
            let gap = (rel.to_string(), source_text::oversized(size));
            gaps.skipped.push(gap);
            return;
        }
        // A .yaml that is no text is no manifest.
        SourceText::Unreadable(_) => return,
    };
    // Only treat a .yaml/.yml as IaC if it declares apiVersion + kind. Arbitrary
    // config YAML is not IaC and must not pollute the coverage gap signal.
    if !k8s::looks_like_manifest(&src) {
        return;
    }
    let scanned = k8s::scan(&src);
    if !scanned.gap_ranges.is_empty() {
        gaps.partial.push((rel.to_string(), scanned.gap_ranges));
    }
    if !scanned.docs.is_empty() {
        parsed.manifests.push((rel.to_string(), scanned.docs));
    }
}

/// The text of `path`, or `None` with the gap that names why it was not read.
fn read_text(path: &Path, rel: &str, gaps: &mut IacGaps) -> Option<String> {
    let why = match source_text::read(path) {
        SourceText::Text(text) => return Some(text),
        SourceText::Oversized(size) => source_text::oversized(size),
        SourceText::Unreadable(why) => why,
    };
    gaps.skipped.push((rel.to_string(), why));
    None
}

//! The row of an edge, with the confidence and the provenance that its kind has.

use crate::graph_store::cypher_str;

/// Confidence + provenance for each edge kind. Heuristic values follow the
/// codebase convention (light_link.rs uses 0.9 for path-resolved links; the
/// epistemic module treats any confidence < 1.0 as a heuristic carrier). Direct
/// facts (the file literally contains the manifest / declares the image) are 1.0.
// source: light_link.rs (0.9 path resolution) + epistemic.rs (heuristic < 1.0).
pub(super) const CONF_DIRECT: &str = "1.0";
pub(super) const CONF_KUSTOMIZE_REF: &str = "0.95"; // path is declared; resolution can still miss
pub(super) const CONF_COPY_SOURCE: &str = "0.9"; // COPY source path resolved to a File
pub(super) const CONF_NAME_MATCH: &str = "0.7"; // configmap/secret/service by name+namespace
pub(super) const CONF_IMAGE_BUILD: &str = "0.6"; // image name → Dockerfile by directory heuristic

/// A structural (1.0, "iac-direct") File→node edge — the file literally
/// contains this manifest. from/to are RAW ids (bulk_insert_edges quotes them).
pub(super) fn structural_edge(from: &str, to: &str) -> (String, String, Vec<(String, String)>) {
    ref_edge(from, to, CONF_DIRECT, "iac-direct")
}

pub(super) fn ref_edge(
    from: &str,
    to: &str,
    confidence: &str,
    method: &str,
) -> (String, String, Vec<(String, String)>) {
    (
        from.to_string(),
        to.to_string(),
        vec![
            ("confidence".to_string(), confidence.to_string()),
            ("resolution_method".to_string(), cypher_str(method)),
        ],
    )
}

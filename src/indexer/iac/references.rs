//! The references of a file to another, resolved against the whole tree and the graph: a COPY source, the image that a
//! Dockerfile builds, a name that a manifest gives, a path of an overlay.

use std::collections::{HashMap, HashSet};

use super::edges::{
    ref_edge, CONF_COPY_SOURCE, CONF_IMAGE_BUILD, CONF_KUSTOMIZE_REF, CONF_NAME_MATCH,
};
use super::image_ref::image_name;
use super::parsed::ParsedIac;
use super::paths::{basename, parent_dir, resolve_path};
use crate::graph_store::{GraphStore, PropEdgeList};

/// Indexes used to resolve heuristic cross-file references, built once per pass.
pub(super) struct ResolutionIndexes {
    /// Every indexed File rel — for path resolution.
    file_ids: HashSet<String>,
    /// (kind, name, namespace) → File rel that declares that k8s resource.
    /// namespace "" is normalized to "default" on both sides.
    resource_by_ident: HashMap<(String, String, String), String>,
    /// directory-basename → Dockerfile File rel (the image-build heuristic).
    dockerfile_by_dir: HashMap<String, String>,
    /// File rels that carry an IacModule (kustomize overlays), for base links.
    module_files: HashSet<String>,
}

impl ResolutionIndexes {
    /// Builds the indexes by querying the graph's current IaC nodes plus the
    /// supplied File-id set. Querying the graph (not re-scanning files) lets a
    /// changed manifest resolve against unchanged targets already indexed.
    pub(super) fn build(store: &GraphStore, file_ids: &HashSet<String>) -> Result<Self, String> {
        let mut resource_by_ident = HashMap::new();
        let mut dockerfile_by_dir = HashMap::new();
        let qr = store.execute_query(
            "MATCH (r:IacResource) \
             RETURN r.resource_kind, r.name, r.namespace, r.path",
        )?;
        for row in &qr.rows {
            if row.len() < 4 {
                continue;
            }
            let (kind, name, ns, path) = (&row[0], &row[1], &row[2], &row[3]);
            if kind == "Dockerfile" {
                if let Some(dir) = parent_dir(path) {
                    dockerfile_by_dir.insert(basename(&dir), path.clone());
                }
            } else if !name.is_empty() {
                resource_by_ident.insert((kind.clone(), name.clone(), norm_ns(ns)), path.clone());
            }
        }
        let mut module_files = HashSet::new();
        let mq = store.execute_query("MATCH (m:IacModule) RETURN m.path")?;
        for row in &mq.rows {
            if let Some(p) = row.first() {
                module_files.insert(p.clone());
            }
        }
        Ok(ResolutionIndexes {
            file_ids: file_ids.clone(),
            resource_by_ident,
            dockerfile_by_dir,
            module_files,
        })
    }
}

pub(super) fn emit_reference_edges(
    store: &GraphStore,
    parsed: &ParsedIac,
    idx: &ResolutionIndexes,
) -> Result<(), String> {
    let mut edges: HashMap<&'static str, PropEdgeList> = HashMap::new();
    let mut seen: HashSet<(String, String, &'static str)> = HashSet::new();

    // Dockerfile COPY sources → the File they copy (if indexed).
    for (rel, info) in &parsed.dockerfiles {
        let res_id = format!("{rel}::dockerfile");
        for src in &info.copy_sources {
            if let Some(target) = resolve_path(rel, src, &idx.file_ids) {
                stage(
                    &mut edges,
                    &mut seen,
                    "Imports_IacResource_File",
                    &res_id,
                    &target,
                    CONF_COPY_SOURCE,
                    "iac-copy-source",
                );
            }
        }
    }

    // K8s documents → Dockerfile (image-build heuristic) + ConfigMap/Secret/
    // Service name matches.
    for (rel, docs) in &parsed.manifests {
        for (doc_idx, doc) in docs.iter().enumerate() {
            let res_id = format!("{rel}::k8s::{doc_idx}");
            for image in &doc.images {
                if let Some(df) = idx.dockerfile_by_dir.get(&image_name(image)) {
                    stage(
                        &mut edges,
                        &mut seen,
                        "Imports_IacResource_File",
                        &res_id,
                        df,
                        CONF_IMAGE_BUILD,
                        "iac-image-build",
                    );
                }
            }
            for cref in &doc.config_refs {
                let key = (
                    cref.kind.clone(),
                    cref.name.clone(),
                    norm_ns(&doc.namespace),
                );
                if let Some(target) = idx.resource_by_ident.get(&key) {
                    let method = format!("iac-name-match:{}/{}", cref.kind, cref.name);
                    stage_owned(
                        &mut edges,
                        &mut seen,
                        "Imports_IacResource_File",
                        &res_id,
                        target,
                        CONF_NAME_MATCH,
                        method,
                    );
                }
            }
        }
    }

    // Kustomize overlays → referenced files / base overlays.
    for (rel, kust) in &parsed.kustomizations {
        let mod_id = format!("{rel}::kustomize");
        for spec in &kust.refs {
            let Some(target) = resolve_path(rel, spec, &idx.file_ids) else {
                continue;
            };
            // A resolved base directory points at its kustomization.yaml (an
            // IacModule) → overlay→base IMPORTS edge; a plain file → File ref.
            if idx.module_files.contains(&target) && target != *rel {
                let base_mod = format!("{target}::kustomize");
                stage(
                    &mut edges,
                    &mut seen,
                    "Imports_IacModule_IacModule",
                    &mod_id,
                    &base_mod,
                    CONF_KUSTOMIZE_REF,
                    "kustomize-base",
                );
            } else {
                stage(
                    &mut edges,
                    &mut seen,
                    "Imports_IacModule_File",
                    &mod_id,
                    &target,
                    CONF_KUSTOMIZE_REF,
                    "kustomize-ref",
                );
            }
        }
    }

    for (table, es) in &edges {
        store.bulk_insert_edges(table, es)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn stage(
    edges: &mut HashMap<&'static str, PropEdgeList>,
    seen: &mut HashSet<(String, String, &'static str)>,
    table: &'static str,
    from: &str,
    to: &str,
    confidence: &str,
    method: &str,
) {
    stage_owned(edges, seen, table, from, to, confidence, method.to_string());
}

#[allow(clippy::too_many_arguments)]
fn stage_owned(
    edges: &mut HashMap<&'static str, PropEdgeList>,
    seen: &mut HashSet<(String, String, &'static str)>,
    table: &'static str,
    from: &str,
    to: &str,
    confidence: &str,
    method: String,
) {
    if !seen.insert((from.to_string(), to.to_string(), table)) {
        return;
    }
    edges
        .entry(table)
        .or_default()
        .push(ref_edge(from, to, confidence, &method));
}

/// Normalizes a k8s namespace: an empty namespace is the implicit `default`.
fn norm_ns(ns: &str) -> String {
    if ns.is_empty() {
        "default".to_string()
    } else {
        ns.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_defaulting() {
        assert_eq!(norm_ns(""), "default");
        assert_eq!(norm_ns("prod"), "prod");
    }
}

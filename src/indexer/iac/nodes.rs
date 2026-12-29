//! The nodes of the files read, with the edges that lie in one file: the file to what it defines, and a resource to
//! the images that it declares.

use std::collections::HashMap;

use super::edges::{ref_edge, structural_edge, CONF_DIRECT};
use super::image_ref::split_image_ref;
use super::parsed::ParsedIac;
use super::paths::basename;
use super::{dockerfile, k8s};
use crate::graph_store::{cypher_str, GraphStore, PropEdgeList};

/// A staged node: (label, id, row of (col, formatted-value)). String values are
/// cypher_str-quoted; ints are bare — matching bulk_insert_nodes' expectations.
type NodeRow = Vec<(String, String)>;

pub(super) fn emit_nodes(store: &GraphStore, parsed: &ParsedIac) -> Result<(), String> {
    let mut nodes: HashMap<&'static str, Vec<NodeRow>> = HashMap::new();
    let mut edges: HashMap<&'static str, PropEdgeList> = HashMap::new();

    for (rel, info) in &parsed.dockerfiles {
        emit_dockerfile_nodes(rel, info, &mut nodes, &mut edges);
    }
    for (rel, docs) in &parsed.manifests {
        emit_manifest_nodes(rel, docs, &mut nodes, &mut edges);
    }
    for (rel, _) in &parsed.kustomizations {
        emit_module_node(rel, &mut nodes, &mut edges);
    }

    // Nodes first, then edges (edges reference the node ids just inserted, plus
    // the pre-existing File nodes).
    for (label, rows) in &nodes {
        store.bulk_insert_nodes(label, rows)?;
    }
    for (table, es) in &edges {
        store.bulk_insert_edges(table, es)?;
    }
    Ok(())
}

fn emit_dockerfile_nodes(
    rel: &str,
    info: &dockerfile::DockerfileInfo,
    nodes: &mut HashMap<&'static str, Vec<NodeRow>>,
    edges: &mut HashMap<&'static str, PropEdgeList>,
) {
    let res_id = format!("{rel}::dockerfile");
    let name = basename(rel);
    let ports = info.exposed_ports.join(",");
    nodes.entry("IacResource").or_default().push(vec![
        col("id", &res_id),
        col("name", &name),
        col("qualified_name", &res_id),
        col("resource_kind", "Dockerfile"),
        col("image", &info.base_image),
        col("ports", &ports),
        col("entrypoint", &info.entrypoint),
        col("workdir", &info.workdir),
        col("source", "dockerfile"),
        col("path", rel),
        int("start_line", 1),
    ]);
    edges
        .entry("Defines_File_IacResource")
        .or_default()
        .push(structural_edge(rel, &res_id));

    for (i, image) in info.stage_images.iter().enumerate() {
        let img_id = format!("{rel}::image::{i}");
        push_image_node(nodes, &img_id, image);
        edges
            .entry("Imports_IacResource_IacImage")
            .or_default()
            .push(ref_edge(&res_id, &img_id, CONF_DIRECT, "iac-image-decl"));
    }
}

fn emit_manifest_nodes(
    rel: &str,
    docs: &[k8s::K8sDoc],
    nodes: &mut HashMap<&'static str, Vec<NodeRow>>,
    edges: &mut HashMap<&'static str, PropEdgeList>,
) {
    for (doc_idx, doc) in docs.iter().enumerate() {
        let res_id = format!("{rel}::k8s::{doc_idx}");
        let primary_image = doc.images.first().cloned().unwrap_or_default();
        nodes.entry("IacResource").or_default().push(vec![
            col("id", &res_id),
            col("name", &doc.name),
            col("qualified_name", &res_id),
            col("resource_kind", &doc.kind),
            col("api_version", &doc.api_version),
            col("namespace", &doc.namespace),
            col("image", &primary_image),
            col("source", "k8s"),
            col("path", rel),
            int("start_line", doc.start_line as i64),
        ]);
        edges
            .entry("Defines_File_IacResource")
            .or_default()
            .push(structural_edge(rel, &res_id));

        for (i, image) in doc.images.iter().enumerate() {
            let img_id = format!("{rel}::image::k8s::{doc_idx}::{i}");
            push_image_node(nodes, &img_id, image);
            edges
                .entry("Imports_IacResource_IacImage")
                .or_default()
                .push(ref_edge(&res_id, &img_id, CONF_DIRECT, "iac-image-decl"));
        }
    }
}

fn emit_module_node(
    rel: &str,
    nodes: &mut HashMap<&'static str, Vec<NodeRow>>,
    edges: &mut HashMap<&'static str, PropEdgeList>,
) {
    let mod_id = format!("{rel}::kustomize");
    nodes.entry("IacModule").or_default().push(vec![
        col("id", &mod_id),
        col("name", &basename(rel)),
        col("qualified_name", &mod_id),
        col("resource_kind", "Kustomization"),
        col("source", "kustomize"),
        col("path", rel),
        int("start_line", 1),
    ]);
    edges
        .entry("Defines_File_IacModule")
        .or_default()
        .push(structural_edge(rel, &mod_id));
}

fn push_image_node(nodes: &mut HashMap<&'static str, Vec<NodeRow>>, id: &str, reference: &str) {
    let (registry, name, tag) = split_image_ref(reference);
    nodes.entry("IacImage").or_default().push(vec![
        col("id", id),
        col("reference", reference),
        col("name", &name),
        col("tag", &tag),
        col("registry", &registry),
    ]);
}

/// A cypher_str-quoted string column cell.
fn col(name: &str, value: &str) -> (String, String) {
    (name.to_string(), cypher_str(value))
}

/// A bare-integer column cell.
fn int(name: &str, value: i64) -> (String, String) {
    (name.to_string(), value.to_string())
}

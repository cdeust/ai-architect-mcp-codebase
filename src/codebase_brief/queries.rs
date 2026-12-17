//! Read-only graph queries supporting `codebase_brief`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::git_provenance::is_hex_sha;
use crate::graph_store::{
    cypher_str, label_declares_column, GraphStore, NODE_CALL_SITE, NODE_COMMUNITY, NODE_CONSTANT,
    NODE_ENUM, NODE_FILE, NODE_FUNCTION, NODE_METHOD, NODE_MODULE, NODE_PROCESS, NODE_STRUCT,
    NODE_TRAIT, NODE_TYPE_ALIAS, REL_TABLES,
};
use crate::language_provider::extract_file_prefix;

use super::schema::{BriefCochange, BriefEdgeCounts, BriefInventory, BriefUnresolvedSite};

const INVENTORY_NODE_LABELS: &[&str] = &[
    NODE_FILE,
    NODE_MODULE,
    NODE_FUNCTION,
    NODE_METHOD,
    NODE_STRUCT,
    NODE_ENUM,
    NODE_TRAIT,
    NODE_CONSTANT,
    NODE_TYPE_ALIAS,
    NODE_COMMUNITY,
    NODE_PROCESS,
];

/// Collects deterministic node and edge inventory counts from `store`.
pub(super) fn collect_inventory(
    store: &GraphStore,
    files_indexed: u64,
) -> Result<BriefInventory, String> {
    let mut node_counts = BTreeMap::new();
    for label in INVENTORY_NODE_LABELS {
        let count = count_query(store, &format!("MATCH (n:{label}) RETURN count(n)"))?;
        node_counts.insert((*label).to_string(), count);
    }

    let mut edge_counts = BriefEdgeCounts::default();
    for &(rel, from, to) in REL_TABLES {
        let q = format!("MATCH (:{from})-[r:{rel}]->(:{to}) RETURN count(r)");
        if rel.starts_with("Calls_") {
            edge_counts.calls += count_query(store, &q)?;
        } else if rel.starts_with("Imports_") {
            edge_counts.imports += count_query(store, &q)?;
        } else if rel.starts_with("Defines_") {
            edge_counts.defines += count_query(store, &q)?;
        } else if rel == "FILE_CHANGES_WITH" {
            edge_counts.file_changes_with += count_query(store, &q)?;
        }
    }
    edge_counts.unresolved_call_sites = count_query(
        store,
        &format!("MATCH (cs:{NODE_CALL_SITE}) WHERE cs.is_resolved = false RETURN count(cs)"),
    )?;

    Ok(BriefInventory {
        files_indexed,
        node_counts,
        edge_counts,
    })
}

/// Samples up to `limit` unresolved call sites in deterministic `(file, line, callee)` order.
pub(super) fn collect_unresolved_samples(
    store: &GraphStore,
    limit: usize,
) -> Result<Vec<BriefUnresolvedSite>, String> {
    let rows = store
        .execute_query(&format!(
            "MATCH (cs:{NODE_CALL_SITE}) WHERE cs.is_resolved = false \
             RETURN cs.id, cs.callee_name, cs.line ORDER BY cs.id LIMIT {limit}"
        ))
        .map_err(|e| format!("codebase_brief: read unresolved call sites: {e}"))?;
    let mut out = Vec::new();
    for row in &rows.rows {
        let id = row.first().map(String::as_str).unwrap_or("");
        let callee = row.get(1).map(String::as_str).unwrap_or("").trim();
        let line = row
            .get(2)
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(0);
        if let Some(file) = extract_file_prefix(id) {
            if line > 0 && !callee.is_empty() {
                out.push(BriefUnresolvedSite {
                    file: file.to_string(),
                    line,
                    callee: callee.to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.callee.cmp(&b.callee))
    });
    out.dedup();
    Ok(out)
}

/// Queries `FILE_CHANGES_WITH` partners for `files`, sorted by strongest coupling first.
pub(super) fn collect_cochange_partners(
    store: &GraphStore,
    files: &BTreeSet<String>,
) -> Vec<BriefCochange> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for file in files {
        let q = format!(
            "MATCH (f:File)-[r:FILE_CHANGES_WITH]-(g:File) WHERE f.id = {} \
             RETURN g.id, r.cochange_count, r.coupling \
             ORDER BY r.coupling DESC, r.cochange_count DESC, g.id ASC",
            cypher_str(file)
        );
        let Ok(qr) = store.execute_query(&q) else {
            continue;
        };
        for row in &qr.rows {
            if row.len() < 3 {
                continue;
            }
            let partner = row[0].clone();
            let pair_key = if file.as_str() <= partner.as_str() {
                (file.clone(), partner.clone())
            } else {
                (partner.clone(), file.clone())
            };
            if !seen.insert(pair_key) {
                continue;
            }
            out.push(BriefCochange {
                file: file.clone(),
                partner,
                cochange_count: row[1].trim().parse::<i64>().unwrap_or(0),
                coupling: row[2].trim().to_string(),
            });
        }
    }
    out.sort_by(|a, b| {
        let ca = a.coupling.parse::<f64>().unwrap_or(0.0);
        let cb = b.coupling.parse::<f64>().unwrap_or(0.0);
        cb.total_cmp(&ca)
            .then(b.cochange_count.cmp(&a.cochange_count))
            .then(a.file.cmp(&b.file))
            .then(a.partner.cmp(&b.partner))
    });
    out
}

/// Looks up `start_line` for a set of `(label, qualified_name)` pairs.
pub(super) fn lookup_symbol_start_lines(
    store: &GraphStore,
    targets: &[(String, String)],
) -> BTreeMap<String, u32> {
    let mut lines = BTreeMap::new();
    for (label, qn) in targets {
        if !label_declares_column(label, "start_line") {
            continue;
        }
        let q = format!(
            "MATCH (n:{label}) WHERE n.qualified_name = {} RETURN n.start_line LIMIT 1",
            cypher_str(qn)
        );
        if let Ok(qr) = store.execute_query(&q) {
            if let Some(line) = qr
                .rows
                .first()
                .and_then(|r| r.first())
                .and_then(|s| s.trim().parse::<u32>().ok())
                .filter(|&l| l > 0)
            {
                lines.insert(qn.clone(), line);
            }
        }
    }
    lines
}

/// Reads and validates `commit_sha` from `meta.json` beside the graph, if present.
/// Uses `read_regular_capped` (1 MiB) so a symlink or FIFO cannot hang or OOM.
pub(super) fn read_meta_commit_sha(output_dir: &Path) -> Option<String> {
    const MAX_META_BYTES: u64 = 1 << 20;
    let (raw, _) = crate::indexer::manifest::read_regular_capped(
        &output_dir.join("meta.json"),
        MAX_META_BYTES,
    )?;
    let val: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let sha = val.get("commit_sha")?.as_str()?.trim();
    if (4..=64).contains(&sha.len()) && is_hex_sha(sha) {
        Some(sha.to_string())
    } else {
        None
    }
}

fn count_query(store: &GraphStore, cypher: &str) -> Result<u64, String> {
    let qr = store
        .execute_query(cypher)
        .map_err(|e| format!("codebase_brief: count query failed: {e}"))?;
    Ok(qr
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0))
}

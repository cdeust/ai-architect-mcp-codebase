//! Read-only graph queries supporting `codebase_brief`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::git_provenance::is_hex_sha;
use crate::graph_store::{
    label_declares_column, strings, GraphStore, NODE_CALL_SITE, NODE_COMMUNITY, NODE_CONSTANT,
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

/// The first unresolved call sites in deterministic `(file, line, callee)` order: as many as `budget_bytes` can hold
/// of the shortest one, so that a list the budget cuts is cut by the budget alone.
pub(super) fn collect_unresolved_samples(
    store: &GraphStore,
    budget_bytes: usize,
) -> Result<Vec<BriefUnresolvedSite>, String> {
    let shortest = r#"{"callee":"f","file":"f","line":1}"#.len();
    let rows = store
        .execute_query(&format!(
            "MATCH (cs:{NODE_CALL_SITE}) WHERE cs.is_resolved = false \
             RETURN cs.id, cs.callee_name, cs.line ORDER BY cs.id LIMIT {}",
            budget_bytes / shortest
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

/// The `FILE_CHANGES_WITH` partners of `files`, strongest coupling first, each pair once.
pub(super) fn collect_cochange_partners(
    store: &GraphStore,
    files: &BTreeSet<String>,
) -> Result<Vec<BriefCochange>, String> {
    let wanted: Vec<String> = files.iter().cloned().collect();
    // An older graph has no such table: nothing is known to change together.
    let rows = store.held_rows(
        "MATCH (f:File)-[r:FILE_CHANGES_WITH]-(g:File) WHERE f.id IN $files \
         RETURN f.id, g.id, r.cochange_count, r.coupling",
        vec![("files", strings(&wanted))],
    )?;
    let mut out = Vec::new();
    for row in rows {
        let Ok([file, partner, count, coupling]) = <[String; 4]>::try_from(row) else {
            continue;
        };
        // A pair of two wanted files comes from both ends.
        if file > partner && files.contains(&partner) {
            continue;
        }
        out.push(BriefCochange {
            file,
            partner,
            cochange_count: count.trim().parse().unwrap_or(0),
            coupling: coupling.trim().to_string(),
        });
    }
    let strength = |c: &BriefCochange| c.coupling.parse::<f64>().unwrap_or(0.0);
    out.sort_by(|a, b| {
        strength(b)
            .total_cmp(&strength(a))
            .then(b.cochange_count.cmp(&a.cochange_count))
            .then(a.file.cmp(&b.file))
            .then(a.partner.cmp(&b.partner))
    });
    Ok(out)
}

/// The `start_line` of each `(label, qualified_name)`, one query per label.
pub(super) fn lookup_symbol_start_lines<'a>(
    store: &GraphStore,
    targets: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<BTreeMap<String, u32>, String> {
    let mut names: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (label, name) in targets.filter(|(label, _)| label_declares_column(label, "start_line")) {
        names.entry(label).or_default().push(name.to_string());
    }
    let mut lines = BTreeMap::new();
    for (label, names) in names {
        let query = format!(
            "MATCH (n:{label}) WHERE n.qualified_name IN $names \
             RETURN n.qualified_name, n.start_line ORDER BY n.start_line DESC"
        );
        let answer = store.query_prepared_params(&query, vec![("names", strings(&names))])?;
        for row in answer.rows {
            let [name, line] = row.as_slice() else {
                continue;
            };
            // The first declaration of a name is read last, and stays.
            if let Some(line) = line.trim().parse().ok().filter(|&line: &u32| line > 0) {
                lines.insert(name.clone(), line);
            }
        }
    }
    Ok(lines)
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
    if is_hex_sha(sha) {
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

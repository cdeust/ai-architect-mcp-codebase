//! Graph-grounded detection of newly introduced dead / unreferenced symbols,
//! guarded by entrypoints, visibility, trait dispatch, and unresolved call sites.

use std::collections::BTreeSet;

use crate::graph_store::{
    cypher_str, label_declares_column, GraphStore, NODE_CALL_SITE, NODE_FUNCTION, NODE_METHOD,
    REL_TABLES,
};
use crate::language_provider::extract_file_prefix;

use super::schema::DeadSymbolFinding;

/// Outcome of dead-symbol analysis on newly added functions/methods.
#[derive(Debug, Default)]
pub(super) struct DeadCodeAnalysis {
    pub findings: Vec<DeadSymbolFinding>,
    pub suppressed_due_to_unresolved: usize,
}

/// Checks newly added `(label, qualified_name)` pairs in `after_store` for
/// private, non-entrypoint, non-trait-impl functions/methods with zero
/// incoming call edges and zero open unresolved call sites naming them.
pub(super) fn find_new_dead_symbols(
    after_store: &GraphStore,
    added_symbols: &[(String, String)],
) -> Result<DeadCodeAnalysis, String> {
    let open_callee_names = load_open_callee_names(after_store)?;
    let mut analysis = DeadCodeAnalysis::default();

    for (label, qn) in added_symbols {
        if label != NODE_FUNCTION && label != NODE_METHOD {
            continue;
        }
        let metas = load_symbol_metas(after_store, label, qn)?;
        if metas.is_empty() || metas.iter().any(is_externally_reachable) {
            continue;
        }
        if has_incoming_reference(after_store, label, qn)? {
            continue;
        }
        let primary = &metas[0];
        // Epistemic guard: if the resolver left any CallSite unresolved whose
        // bare callee_name matches any twin's name, we MUST NOT call it dead.
        if metas.iter().any(|m| open_callee_names.contains(&m.name)) {
            analysis.suppressed_due_to_unresolved += 1;
            continue;
        }
        let file = extract_file_prefix(qn).unwrap_or_default();
        analysis.findings.push(DeadSymbolFinding {
            qualified_name: qn.clone(),
            name: primary.name.clone(),
            kind: label.clone(),
            file,
            start_line: primary.start_line,
            reason: "newly added private symbol has zero incoming call/import edges and zero open matching call sites".to_string(),
        });
    }

    analysis.findings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.start_line.cmp(&b.start_line))
            .then(a.qualified_name.cmp(&b.qualified_name))
    });
    Ok(analysis)
}

struct SymbolMeta {
    name: String,
    visibility: String,
    entry_kind: String,
    code_context: String,
    trait_name: String,
    start_line: Option<u32>,
}

fn is_externally_reachable(meta: &SymbolMeta) -> bool {
    if !meta.entry_kind.is_empty() {
        return true;
    }
    if matches!(
        meta.code_context.as_str(),
        "test" | "bench" | "example" | "proof"
    ) {
        return true;
    }
    if matches!(
        meta.visibility.as_str(),
        "pub" | "public" | "export" | "open" | "exported"
    ) {
        return true;
    }
    if !meta.trait_name.is_empty() {
        return true;
    }
    // Convention: test functions/hooks in languages without code_context.
    meta.name.starts_with("test_") || meta.name == "main" || meta.name == "init"
}

fn load_symbol_metas(store: &GraphStore, label: &str, qn: &str) -> Result<Vec<SymbolMeta>, String> {
    let has_entry = label_declares_column(label, "entry_kind");
    let has_trait = label_declares_column(label, "trait_name");
    let has_ctx = label_declares_column(label, "code_context");

    let entry_col = if has_entry { "n.entry_kind" } else { "''" };
    let trait_col = if has_trait { "n.trait_name" } else { "''" };
    let ctx_col = if has_ctx { "n.code_context" } else { "''" };

    let cypher = format!(
        "MATCH (n:{label}) WHERE n.qualified_name = {} \
         RETURN n.name, n.visibility, {entry_col}, {ctx_col}, {trait_col}, n.start_line",
        cypher_str(qn)
    );
    let qr = store
        .execute_query(&cypher)
        .map_err(|e| format!("simplification: read symbol metadata: {e}"))?;
    let mut out = Vec::new();
    for row in &qr.rows {
        if row.len() < 6 {
            continue;
        }
        out.push(SymbolMeta {
            name: row[0].trim().to_string(),
            visibility: row[1].trim().to_ascii_lowercase(),
            entry_kind: row[2].trim().to_string(),
            code_context: row[3].trim().to_ascii_lowercase(),
            trait_name: row[4].trim().to_string(),
            start_line: row[5].trim().parse::<u32>().ok().filter(|&l| l > 0),
        });
    }
    out.sort_by(|a, b| a.start_line.cmp(&b.start_line).then(a.name.cmp(&b.name)));
    Ok(out)
}

fn has_incoming_reference(store: &GraphStore, label: &str, qn: &str) -> Result<bool, String> {
    for &(rel, from_label, to_label) in REL_TABLES {
        if to_label != label {
            continue;
        }
        if !(rel.starts_with("Calls_")
            || rel.starts_with("OBSERVED_CALLS_")
            || rel.starts_with("Imports_"))
        {
            continue;
        }
        let cypher = format!(
            "MATCH (:{from_label})-[:{rel}]->(t:{label}) WHERE t.qualified_name = {} RETURN count(t)",
            cypher_str(qn)
        );
        let qr = store
            .execute_query(&cypher)
            .map_err(|e| format!("simplification: check incoming references: {e}"))?;
        let count = qr
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if count > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

fn load_open_callee_names(store: &GraphStore) -> Result<BTreeSet<String>, String> {
    let qr = store
        .execute_query(&format!(
            "MATCH (cs:{NODE_CALL_SITE}) WHERE cs.is_resolved = false OR cs.is_resolved IS NULL RETURN cs.callee_name"
        ))
        .map_err(|e| format!("simplification: read open call sites: {e}"))?;
    let mut names = BTreeSet::new();
    for row in &qr.rows {
        if let Some(raw) = row.first() {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                // Record both raw spelling and bare tail after `::` or `.`.
                names.insert(trimmed.to_string());
                if let Some(tail) = trimmed.rsplit("::").next().filter(|t| !t.is_empty()) {
                    names.insert(tail.to_string());
                }
                if let Some(tail) = trimmed.rsplit('.').next().filter(|t| !t.is_empty()) {
                    names.insert(tail.to_string());
                }
            }
        }
    }
    Ok(names)
}

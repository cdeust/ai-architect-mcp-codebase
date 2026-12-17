//! Deterministic UTF-8 byte-budget enforcement for `CodebaseBrief`.
//!
//! Trims lower-priority detail lists progressively while preserving exact
//! `*_total` counts, provenance, inventory, and epistemic gap totals.

use std::collections::BTreeMap;

use super::schema::{BriefWarning, CodebaseBrief};

const TRUNCATED_WARNING_CODE: &str = "budget_truncated";

/// Serializes `brief` into compact canonical JSON guaranteed to fit within
/// `max_bytes` UTF-8 bytes whenever the mandatory header fits. Marks
/// `brief.provenance.truncated = true` and records a `budget_truncated`
/// warning if any item had to be dropped.
pub(super) fn enforce_budget(
    brief: &mut CodebaseBrief,
    max_bytes: usize,
) -> Result<String, String> {
    let mut json = serialize_compact(brief)?;
    if json.len() <= max_bytes {
        return Ok(json);
    }

    mark_truncated(brief);

    // Trim in explicit low-to-high priority order until the payload fits or
    // every trimmable section has been emptied.
    loop {
        json = serialize_compact(brief)?;
        if json.len() <= max_bytes {
            return Ok(json);
        }
        if !trim_one_step(brief) {
            return Err(format!(
                "codebase_brief: mandatory header ({} bytes) exceeds max_bytes ({max_bytes})",
                json.len()
            ));
        }
    }
}

fn serialize_compact(brief: &CodebaseBrief) -> Result<String, String> {
    // Round-trip through `serde_json::Value` (BTreeMap-backed) so object keys
    // are strictly lexicographically sorted and match any downstream canonical
    // JSON verifier hashing the returned `brief` object.
    let val = serde_json::to_value(brief).map_err(|e| format!("codebase_brief: serialise: {e}"))?;
    serde_json::to_string(&val).map_err(|e| format!("codebase_brief: serialise: {e}"))
}

fn mark_truncated(brief: &mut CodebaseBrief) {
    brief.provenance.truncated = true;
    let already = brief
        .epistemic_gaps
        .warnings
        .iter()
        .any(|w| w.code == TRUNCATED_WARNING_CODE);
    if !already {
        brief.epistemic_gaps.warnings.push(BriefWarning {
            code: TRUNCATED_WARNING_CODE.to_string(),
            message: format!(
                "brief exceeded max_bytes ({}); lower-priority lists were trimmed while \
                 preserving exact *_total counts",
                brief.provenance.budget_bytes
            ),
        });
    }
}

/// Performs one deterministic reduction step across trimmable sections.
/// Returns `true` if any item was removed, `false` if nothing remains to trim.
fn trim_one_step(brief: &mut CodebaseBrief) -> bool {
    if shrink_vec(&mut brief.focus.candidate_symbols) {
        return true;
    }
    if shrink_vec(&mut brief.epistemic_gaps.unresolved_samples) {
        return true;
    }
    if shrink_vec(&mut brief.epistemic_gaps.parse_incomplete_files) {
        return true;
    }
    if shrink_vec(&mut brief.focus.cochange_partners) {
        return true;
    }
    if shrink_nested_architecture(brief) {
        return true;
    }
    if shrink_vec(&mut brief.architecture.processes) {
        return true;
    }
    if shrink_vec(&mut brief.architecture.communities) {
        return true;
    }
    if shrink_vec(&mut brief.architecture.god_nodes) {
        return true;
    }
    if shrink_vec(&mut brief.focus.matched_symbols) {
        return true;
    }
    if shrink_vec(&mut brief.focus.impacted_processes) {
        return true;
    }
    if shrink_vec(&mut brief.focus.impacted_communities) {
        return true;
    }
    if shrink_map(&mut brief.epistemic_gaps.pruned_directories) {
        return true;
    }
    if let Some(ref mut map) = brief.epistemic_gaps.no_extraction_by_extension {
        if shrink_map(map) {
            return true;
        }
    }
    false
}

/// Reduces nested per-community and per-process symbol/file lists before
/// dropping entire communities or processes.
fn shrink_nested_architecture(brief: &mut CodebaseBrief) -> bool {
    let mut changed = false;
    for community in &mut brief.architecture.communities {
        if community.top_symbols.len() > 2 {
            community
                .top_symbols
                .truncate(community.top_symbols.len() / 2);
            changed = true;
        } else if community.source_files.len() > 2 {
            community
                .source_files
                .truncate(community.source_files.len() / 2);
            changed = true;
        } else if community.cross_community_edges.len() > 2 {
            shrink_map(&mut community.cross_community_edges);
            changed = true;
        }
    }
    for proc_item in &mut brief.architecture.processes {
        if proc_item.top_symbols.len() > 2 {
            proc_item
                .top_symbols
                .truncate(proc_item.top_symbols.len() / 2);
            changed = true;
        } else if proc_item.source_files.len() > 2 {
            proc_item
                .source_files
                .truncate(proc_item.source_files.len() / 2);
            changed = true;
        }
    }
    changed
}

fn shrink_vec<T>(items: &mut Vec<T>) -> bool {
    if items.is_empty() {
        return false;
    }
    let next_len = if items.len() == 1 { 0 } else { items.len() / 2 };
    items.truncate(next_len);
    true
}

fn shrink_map<K: Ord + Clone, V>(map: &mut BTreeMap<K, V>) -> bool {
    if map.is_empty() {
        return false;
    }
    let keep = if map.len() == 1 { 0 } else { map.len() / 2 };
    let drop_keys: Vec<K> = map.keys().skip(keep).cloned().collect();
    for k in drop_keys {
        map.remove(&k);
    }
    true
}

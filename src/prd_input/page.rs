//! The part of a prepared bundle that one answer carries.
//!
//! The artifact on disk is always whole. An MCP answer is bounded by the host
//! (`response_budget`): the summary takes one section of it and the entries another, so they go out in pages, in one fixed order:
//! what the text cites and what it touches first, the candidates last. The union of the pages is the bundle.
use super::{feature_dir_for, finding_dir_for, synth_summary_from_description, PrdInputArgs};
use super::{PrdInputOutcome, PRD_INPUT_FILE_NAME};
use crate::response_budget::{bound_values, bound_values_paged, per_section_chars};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

/// The lists of `prd_context`, in the order of the pages.
const PAGED: [&str; 7] = [
    "unresolved_references",
    "matched_paths",
    "impacted_communities",
    "impacted_processes",
    "matched_symbols",
    "candidate_terms",
    "candidate_symbols",
];

/// The lists of one symbol: a symbol that the whole program calls can fill an answer alone.
const RELATIONSHIPS: [&str; 4] = ["calls", "called_by", "uses", "processes"];

pub struct ContextPage {
    /// `prd_context` with the entries of this page alone in its lists.
    pub prd_context: Value,
    /// The entries of all the lists together.
    pub total_count: usize,
    pub next_offset: Option<u64>,
}

/// The entries of `context` from `offset`, as many as an answer holds, and one at least.
pub fn page(context: &Value, offset: u64) -> ContextPage {
    let mut fixed = context.as_object().cloned().unwrap_or_default();
    let mut entries = Vec::new();
    for list in PAGED {
        if let Some(Value::Array(items)) = fixed.insert(list.into(), json!([])) {
            entries.extend(items.into_iter().map(|item| json!([list, item])));
        }
    }
    shorten_summary(&mut fixed);
    let budget = per_section_chars();
    let page = bound_values_paged(entries, offset, budget);
    for entry in page.items {
        if let Value::Array(pair) = entry {
            if let Ok([Value::String(list), item]) = <[Value; 2]>::try_from(pair) {
                if let Some(Value::Array(items)) = fixed.get_mut(&list) {
                    items.push(shorten_symbol(item, budget));
                }
            }
        }
    }
    ContextPage {
        prd_context: Value::Object(fixed),
        total_count: page.total_count,
        next_offset: page.next_offset,
    }
}

/// The summary repeats the text of the caller. A text that would fill the answer is cut there, with its length:
/// the caller has it, and the artifact holds it whole.
fn shorten_summary(fixed: &mut Map<String, Value>) {
    let Some(text) = fixed.get("finding_summary").and_then(Value::as_str) else {
        return;
    };
    let share = per_section_chars();
    if text.len() <= share {
        return;
    }
    let (total, kept) = (
        text.len(),
        text[..text.floor_char_boundary(share)].to_owned(),
    );
    fixed.insert("finding_summary".into(), kept.into());
    fixed.insert("finding_summary_total_bytes".into(), total.into());
}

/// A symbol too large for a page keeps the start of each of its lists, and says how many entries each one has.
/// `get_context` pages through them.
fn shorten_symbol(mut item: Value, budget: usize) -> Value {
    if item.to_string().len() <= budget {
        return item;
    }
    let Some(symbol) = item.as_object_mut() else {
        return item;
    };
    let mut totals = Map::new();
    for list in RELATIONSHIPS {
        if let Some(Value::Array(values)) = symbol.get_mut(list) {
            let bounded = bound_values(std::mem::take(values), budget / RELATIONSHIPS.len());
            *values = bounded.items;
            if bounded.truncated {
                totals.insert(list.into(), bounded.total_count.into());
            }
        }
    }
    symbol.insert("relationships_truncated".into(), Value::Object(totals));
    item
}

/// The bundle that an earlier call prepared for the same input. A page never prepares it anew: the graph may have
/// changed since, and a page of another bundle would repeat entries or lose some.
pub fn prepared(args: &PrdInputArgs) -> Result<PrdInputOutcome, String> {
    let artifact_path = artifact_path(args);
    let absent = |why: String| {
        format!("prepared_input_missing: {why}; call prepare_prd_input with offset 0 first")
    };
    let raw = std::fs::read_to_string(&artifact_path)
        .map_err(|e| absent(format!("{}: {e}", artifact_path.display())))?;
    let artifact: Value =
        serde_json::from_str(&raw).map_err(|e| absent(format!("unreadable bundle: {e}")))?;
    if artifact["graph_path"].as_str() != Some(&*args.graph_path.to_string_lossy()) {
        return Err(absent("the bundle comes from another graph".into()));
    }
    let context = artifact["prd_context"].clone();
    let count = |list: &str| context[list].as_array().map_or(0, Vec::len);
    Ok(PrdInputOutcome {
        artifact_path,
        prepared_at: artifact["prepared_at"].as_str().unwrap_or_default().into(),
        matched_symbol_count: count("matched_symbols"),
        candidate_symbol_count: count("candidate_symbols"),
        impacted_community_count: count("impacted_communities"),
        impacted_process_count: count("impacted_processes"),
        prd_context: context,
    })
}

fn artifact_path(args: &PrdInputArgs) -> PathBuf {
    let dir = match (&args.finding_id, &args.feature_description) {
        (None, Some(text)) => {
            let summary = synth_summary_from_description(text.trim());
            feature_dir_for(args, &summary.finding_id)
        }
        _ => finding_dir_for(args),
    };
    dir.join(PRD_INPUT_FILE_NAME)
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;

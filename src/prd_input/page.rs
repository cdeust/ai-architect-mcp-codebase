//! The part of a prepared bundle that one answer carries.
//!
//! The artifact on disk is always whole. An MCP answer is bounded by the host
//! (`response_budget`): the summary takes one section of it and the entries another, so they go out in pages, in one fixed order:
//! what the text cites and what it touches first, the candidates last. The union of the pages is the bundle.
use super::{feature_dir_for, finding_dir_for, synth_summary_from_description};
use super::{prepare, PrdInputArgs, PrdInputOutcome, PRD_INPUT_FILE_NAME};
use crate::decisions::paging::{Request, Source};
use crate::response_budget::{bound_values, bound_values_paged, per_section_chars};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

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
pub fn page(context: &Value, offset: u64) -> Result<ContextPage, String> {
    let mut fixed = context.as_object().cloned().unwrap_or_default();
    let mut entries = Vec::new();
    for list in PAGED {
        if let Some(Value::Array(items)) = fixed.insert(list.into(), json!([])) {
            entries.extend(items.into_iter().map(|item| json!([list, item])));
        }
    }
    let budget = per_section_chars();
    shorten_texts(&mut fixed, budget);
    let page = bound_values_paged(entries, offset, budget)?;
    for entry in page.items {
        if let Value::Array(pair) = entry {
            if let Ok([Value::String(list), item]) = <[Value; 2]>::try_from(pair) {
                if let Some(Value::Array(items)) = fixed.get_mut(&list) {
                    items.push(shorten_symbol(item, budget)?);
                }
            }
        }
    }
    Ok(ContextPage {
        prd_context: Value::Object(fixed),
        total_count: page.total_count,
        next_offset: page.next_offset,
    })
}

/// The summary, the title and the other texts repeat those of the caller. Together they take `budget` at most: the
/// shortest first, each has an equal share of what is left. A longer one is cut there, with its length beside it: the
/// caller has it, and the artifact holds it whole.
fn shorten_texts(fixed: &mut Map<String, Value>, budget: usize) {
    let texts = fixed.iter().filter_map(|(name, value)| {
        let text = value.as_str()?;
        Some((written_size(text), name.clone()))
    });
    let mut texts: Vec<(usize, String)> = texts.collect();
    texts.sort();
    let (mut left, count) = (budget, texts.len());
    for (at, (size, name)) in texts.into_iter().enumerate() {
        let share = left / (count - at);
        left -= size.min(share);
        if size <= share {
            continue;
        }
        let text = fixed[&name].as_str().unwrap_or_default();
        let (total, kept) = (text.len(), text[..end_within(text, share)].to_owned());
        fixed.insert(format!("{name}_total_bytes"), total.into());
        fixed.insert(name, kept.into());
    }
}

/// The bytes of a text in JSON, without its quotes.
fn written_size(text: &str) -> usize {
    text.chars().map(written_char).sum()
}

/// Where the longest start of `text` that takes `share` bytes in JSON ends.
fn end_within(text: &str, share: usize) -> usize {
    let mut used = 0;
    let mut at = text.char_indices();
    let past = at.find(|(_, it)| {
        used += written_char(*it);
        used > share
    });
    past.map_or(text.len(), |(end, _)| end)
}

/// A control character takes six bytes in JSON: a text of them is six times its own length.
fn written_char(it: char) -> usize {
    match it {
        '"' | '\\' | '\u{8}' | '\u{c}' | '\n' | '\r' | '\t' => r"\n".len(),
        '\0'..='\u{1f}' => r"\u0000".len(),
        _ => it.len_utf8(),
    }
}

/// A symbol too large for a page keeps the start of each of its lists, and says how many entries each one has.
/// `get_context` pages through them.
fn shorten_symbol(mut item: Value, budget: usize) -> Result<Value, String> {
    if item.to_string().len() <= budget {
        return Ok(item);
    }
    let Some(symbol) = item.as_object_mut() else {
        return Ok(item);
    };
    let mut totals = Map::new();
    for list in RELATIONSHIPS {
        if let Some(Value::Array(values)) = symbol.get_mut(list) {
            let bounded = bound_values(std::mem::take(values), budget / RELATIONSHIPS.len())?;
            *values = bounded.items;
            if bounded.truncated {
                totals.insert(list.into(), bounded.total_count.into());
            }
        }
    }
    symbol.insert("relationships_truncated".into(), Value::Object(totals));
    Ok(item)
}

/// The bundle that the page at `offset` is cut from. The first page prepares it. A later one takes the bundle that
/// the first kept for the same input: the graph may have changed since, and a page of another bundle would repeat
/// entries or lose some.
pub fn for_page(
    args: &PrdInputArgs,
    offset: u64,
    prepared_at: String,
) -> Result<PrdInputOutcome, String> {
    let artifact_path = artifact_path(args);
    let (kept, why) = match kept_bundle(&artifact_path) {
        Ok(bundle) => (bundle, String::new()),
        Err(why) => (Value::Null, why),
    };
    let request = Request {
        begins: offset == 0,
        some_kept: why.is_empty(),
        of_this_request: kept["graph_path"].as_str() == Some(&*args.graph_path.to_string_lossy()),
    };
    let missing = |why: &str| {
        format!("prepared_input_missing: {why}; call prepare_prd_input with offset 0 first")
    };
    match request.decide()? {
        Source::Prepare => prepare(args, prepared_at),
        Source::Kept => Ok(outcome_of(kept, artifact_path)),
        Source::Missing => Err(missing(&why)),
        Source::OtherRequest => Err(missing("the bundle comes from another graph")),
    }
}

fn kept_bundle(path: &Path) -> Result<Value, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("unreadable bundle: {e}"))
}

fn outcome_of(artifact: Value, artifact_path: PathBuf) -> PrdInputOutcome {
    let context = artifact["prd_context"].clone();
    let count = |list: &str| context[list].as_array().map_or(0, Vec::len);
    PrdInputOutcome {
        artifact_path,
        prepared_at: artifact["prepared_at"].as_str().unwrap_or_default().into(),
        matched_symbol_count: count("matched_symbols"),
        candidate_symbol_count: count("candidate_symbols"),
        impacted_community_count: count("impacted_communities"),
        impacted_process_count: count("impacted_processes"),
        prd_context: context,
    }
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

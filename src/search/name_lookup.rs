// search::name_lookup — resolving a caller-supplied name to a stored key.
//
// Split from `search/mod.rs` when that file crossed the §4.1 cap. Both
// `get_context` and `get_symbol` accept the forgiving input surface defined
// here, and `resolve_impact_target` builds on it, so the three-layer lookup is
// its own concern rather than a detail of any one tool.

use super::SEARCHABLE_LABELS;
use crate::graph_store::{strings, GraphStore, TwinRow, CFG_ACTIVE};
use std::collections::{BTreeSet, HashMap};

/// How many near misses an answer spells out. Their total stands beside them, and `query_graph` on the name lists
/// them all. source: ADR-0061, a sample for the reader and not a bound.
const SUGGESTIONS: usize = 5;

/// Error returned by `get_context` when a symbol cannot be resolved.
/// Carries "did you mean" suggestions so the MCP caller can surface them
/// verbatim instead of choking on a bare "symbol not found" string.
///
/// source: C-correctness bug 2 — callers naturally pass `src/main.rs::X`
/// while the graph stores `main.rs::X`; the old API returned a flat Err
/// that hid the near-misses.
#[derive(Debug, Clone, Default)]
pub struct SymbolNotFound {
    pub input: String,
    pub did_you_mean: Vec<String>,
    /// How many symbols the suggestions were taken from.
    pub candidates_total: usize,
}

impl SymbolNotFound {
    fn among(input: &str, candidates: &[String]) -> Self {
        Self {
            input: input.to_string(),
            did_you_mean: candidates.iter().take(SUGGESTIONS).cloned().collect(),
            candidates_total: candidates.len(),
        }
    }
}

/// Three-layer qualified-name lookup.
/// Returns the resolved (stored) qualified_name on success, or a
/// `SymbolNotFound` carrying suggestions when every layer misses.
///
/// Used by both `get_context` and `get_symbol` so both tools share the
/// same forgiving input surface. The outer error is a graph that could not be
/// read, which says nothing of the symbol.
pub fn resolve_qualified_name(
    store: &GraphStore,
    input: &str,
) -> Result<Result<String, SymbolNotFound>, String> {
    let mut answers = resolve_qualified_names(store, &[input.to_string()])?;
    Ok(answers.remove(0))
}

/// [`resolve_qualified_name`] of each input, in order. The graph is read a fixed number of times, whatever their
/// number.
pub fn resolve_qualified_names(
    store: &GraphStore,
    inputs: &[String],
) -> Result<Vec<Result<String, SymbolNotFound>>, String> {
    let spellings = |input: &String| {
        // Layer 2 — strip first path component if the input has one.
        // Parser strips `src/` when building qualified_names, so callers who
        // naturally pass `src/main.rs::foo` must find `main.rs::foo`.
        let stripped = strip_leading_path_component(input);
        std::iter::once(input.clone()).chain(stripped)
    };
    let exact = exact_matches(store, inputs.iter().flat_map(spellings).collect())?;
    let open = |input: &&String| !spellings(input).any(|name| exact.contains_key(&name));
    let missed: Vec<&String> = inputs.iter().filter(open).collect();
    let twins = store.cfg_twin_sets(&missed.iter().copied().flat_map(spellings).collect())?;
    let named = same_leaf(store, missed.iter().map(|input| leaf(input)).collect())?;
    let answer = |input: &String| {
        if let Some(qn) = spellings(input).find_map(|name| exact.get(&name)) {
            return Ok(qn.clone());
        }
        // Layer 2b (issue #353): a bare name that stands for twins of one item
        // under exclusive `#[cfg]` gates. The twin the default build compiles is the
        // answer when exactly one is; otherwise the twins are the suggestions, so a
        // caller is never handed one of them by guesswork.
        let sets = spellings(input).filter_map(|name| twins.get(&name));
        if let Some(decided) = sets.into_iter().find_map(|rows| compiled_twin(rows)) {
            return decided.map_err(|ids| SymbolNotFound::among(input, &ids));
        }
        // Layer 3 — name-only, exact on the leaf. Return top candidates as suggestions.
        let candidates = named.get(leaf(input)).map_or(&[][..], Vec::as_slice);
        Err(SymbolNotFound::among(input, candidates))
    };
    Ok(inputs.iter().map(answer).collect())
}

fn leaf(input: &str) -> &str {
    input.rsplit("::").next().unwrap_or(input)
}

/// Which of the twins of an item a name stands for: `Ok(id)` of the one the default
/// build compiles, `Err(ids)` of every twin when it does not decide exactly one,
/// `None` when no twin has a label a symbol tool can show.
fn compiled_twin(rows: &[TwinRow]) -> Option<Result<String, Vec<String>>> {
    let shown = |row: &&TwinRow| SEARCHABLE_LABELS.contains(&row.label.as_str());
    let twins: Vec<_> = rows.iter().filter(shown).collect();
    if twins.is_empty() {
        return None;
    }
    let mut active = twins.iter().filter(|row| row.cfg_active == CFG_ACTIVE);
    Some(match (active.next(), active.next()) {
        (Some(only), None) => Ok(only.id.clone()),
        _ => Err(twins.iter().map(|row| row.id.clone()).collect()),
    })
}

// pub(crate): reused by prd_validator's unverifiable-file classification,
// which must apply the same src/-stripping retry this layer-2 lookup does
// before concluding a claimed file is outside the indexed graph.
pub(crate) fn strip_leading_path_component(input: &str) -> Option<String> {
    // Only act if the path portion (before `::`) has a `/`.
    let (path_part, rest) = match input.find("::") {
        Some(i) => (&input[..i], &input[i..]),
        None => (input, ""),
    };
    let idx = path_part.find('/')?;
    Some(format!("{}{}", &path_part[idx + 1..], rest))
}

/// The qualified name behind each key that is one, or that is a node id. The first label that holds a key decides,
/// then the first of its nodes.
fn exact_matches(
    store: &GraphStore,
    keys: BTreeSet<String>,
) -> Result<HashMap<String, String>, String> {
    let params = strings(&keys.iter().cloned().collect::<Vec<_>>());
    let mut out = HashMap::new();
    for label in SEARCHABLE_LABELS {
        let query = format!(
            "MATCH (n:{label}) WHERE n.qualified_name IN $keys OR n.id IN $keys \
             RETURN n.id, n.qualified_name ORDER BY n.id"
        );
        for row in store.held_rows(&query, vec![("keys", params.clone())])? {
            let [id, qn] = <[String; 2]>::try_from(row).unwrap_or_default();
            for key in [&id, &qn] {
                if keys.contains(key) && !out.contains_key(key) {
                    out.insert(key.clone(), qn.clone());
                }
            }
        }
    }
    Ok(out)
}

/// The qualified names of the symbols of each name, in the order of `SEARCHABLE_LABELS` and then of their ids.
fn same_leaf(
    store: &GraphStore,
    names: BTreeSet<&str>,
) -> Result<HashMap<String, Vec<String>>, String> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    if names.is_empty() {
        return Ok(out);
    }
    let names: Vec<String> = names.into_iter().map(String::from).collect();
    for label in SEARCHABLE_LABELS {
        let query = format!(
            "MATCH (n:{label}) WHERE n.name IN $names RETURN n.name, n.qualified_name ORDER BY n.id"
        );
        for row in store.held_rows(&query, vec![("names", strings(&names))])? {
            let [name, qn] = <[String; 2]>::try_from(row).unwrap_or_default();
            let same = out.entry(name).or_default();
            // The rows of one qualified name follow each other.
            if same.last() != Some(&qn) {
                same.push(qn);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_leading_path_component() {
        // source: C-correctness bug 2 — callers pass `src/main.rs::foo`,
        // the graph stores `main.rs::foo`. Layer 2 of the three-layer lookup
        // drops the first path component and retries.
        assert_eq!(
            strip_leading_path_component("src/main.rs::foo"),
            Some("main.rs::foo".to_string())
        );
        assert_eq!(
            strip_leading_path_component("src/foo/bar.rs::baz"),
            Some("foo/bar.rs::baz".to_string())
        );
        // No slash → nothing to strip.
        assert_eq!(strip_leading_path_component("main.rs::foo"), None);
        // Slash in the `::`-suffix is ignored — only the path part is split.
        assert_eq!(
            strip_leading_path_component("src/main.rs::Foo::bar"),
            Some("main.rs::Foo::bar".to_string())
        );
    }
}

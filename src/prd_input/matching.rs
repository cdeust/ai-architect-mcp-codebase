// prd_input::matching — token extraction, graph search, and match-mode
// classification for Stage 4 (prepare_prd_input).
//
// ROOT CAUSE (issue #14): the original implementation ran every
// natural-language word from the finding/feature description through
// `search::search_graph` with `min_score: 0.0` and folded every hit into
// `matched_symbols` alongside a bundle-level `verified: true` flag. A common
// English word that happens to be a SUBSTRING of an unrelated symbol name
// (e.g. "anchor" inside `_CONCRETE_ANCHOR`) scores indistinguishably from a
// genuine partial-word hit on the real target (e.g. "handle" inside
// `handle_tool_call`) — see `test_lexical_and_exact_score_identically_by_ratio`
// below, measured on this repo's own graph. A score threshold therefore
// CANNOT separate true positives from false positives; the score alone does
// not carry that information (Move 4 classification: (a) missing/wrong
// contract — the function accepted "search returned a hit" as evidence of
// relatedness when it isn't).
//
// Only explicit references with a unique graph identity can establish
// impact. Both scorers provide suggestions independently of this proof.
use super::references::{self, Distinct, References};
use super::resolution;
use crate::graph_store::{GraphStore, NODE_FILE};
use crate::search::{self, related, Direction, RelatedSymbol};
use serde_json::{json, Value};
use std::collections::{hash_map::Entry, HashMap};
use std::path::Path;

// Minimum token length — single-letter tokens ("a", "i") produce noise.
// source: Lucene StandardAnalyzer default behavior (min length 2+ for
// general-purpose text indexing). Stricter than BM25's bare minimum so the
// per-token search stays focused on symbol-like words.
pub const MIN_TOKEN_LEN: usize = 3;

/// How many of the ranked matches of a term an answer lists. The others are counted in [`TermMatches`], and
/// `search_codebase` lists them all.
/// source: stage-4 brief, "top-3 matches per token".
pub const MATCHES_PER_TOKEN: usize = 3;

/// How a symbol earned its place in the output. Drives inclusion in
/// `matched_symbols` (Verbatim/ExactName) vs `candidate_symbols` (Lexical).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MatchMode {
    /// Description cited the identifier verbatim in backticks, and it
    /// resolved to an exact symbol name / qualified-name tail.
    Verbatim,
    /// Unique declaration or local owner of an explicitly cited call.
    ExactName,
    /// Substring/fuzzy hit only — no exact-identity evidence.
    Lexical,
}

impl MatchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchMode::Verbatim => "verbatim",
            MatchMode::ExactName => "exact_name",
            MatchMode::Lexical => "lexical",
        }
    }

    /// Trust ordering: Verbatim > ExactName > Lexical. `best_of` keeps the best
    /// evidence of a symbol that several tokens hit, whatever their order.
    fn rank(self) -> u8 {
        match self {
            MatchMode::Lexical => 0,
            MatchMode::ExactName => 1,
            MatchMode::Verbatim => 2,
        }
    }
}

pub struct MatchedSymbol {
    pub qualified_name: String,
    pub name: String,
    pub label: String,
    pub file_path: String,
    pub community_id: Option<String>,
    pub community_size: Option<u64>,
    pub processes: Vec<String>,
    pub calls: Vec<String>,
    pub called_by: Vec<String>,
    pub uses: Vec<String>,
    pub match_mode: MatchMode,
    /// Identity equality for proven hits. Candidates expose the raw score
    /// from `search::search_graph` (RRF-fused or substring-fallback
    /// scale — the two are not on a common calibrated scale, which is
    /// exactly why `match_mode`, not this score, decides trust). Exposed so
    /// consumers can rank candidates without re-querying the graph.
    pub confidence: f64,
}

/// Why an explicit reference of the text designates no declaration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    /// The graph holds no file or directory at this path. A file the text asks to create reads the same.
    NoPath,
    /// Spelled as code, but neither a name nor a path: `process.execArgv`, `@scope/package`.
    NotAName,
    /// No declaration of the graph has this name, in the files the text cites for it.
    NoDeclaration,
    /// Several declarations, or several owners of the call, fit the reference.
    SeveralDeclarations,
    /// The text does not say which of several files it means: those it cites, or those of that name.
    SeveralFiles,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::NoPath => "no_path",
            Reason::NotAName => "not_a_name",
            Reason::NoDeclaration => "no_declaration",
            Reason::SeveralDeclarations => "several_declarations",
            Reason::SeveralFiles => "several_files",
        }
    }
}

/// A reference as the text spells it, and why it is in no match.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Unresolved {
    pub reference: String,
    pub reason: Reason,
}

impl Unresolved {
    pub(super) fn new(reference: &str, reason: Reason) -> Self {
        Self {
            reference: reference.into(),
            reason,
        }
    }
}

/// What the search found for one term: `listed` symbols of the `total` that match are in the answer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TermMatches {
    pub term: String,
    pub listed: usize,
    pub total: usize,
}

#[derive(Default)]
pub struct MatchOutcome {
    /// Verbatim + ExactName hits — trustworthy grounding.
    pub matched: Vec<MatchedSymbol>,
    /// Lexical-only hits — exposed for visibility, never treated as verified.
    pub candidates: Vec<MatchedSymbol>,
    /// Cited files and directories that the graph holds, in the order of the text.
    pub paths: Vec<String>,
    /// Explicit references that prove nothing, each with its reason.
    pub unresolved: Vec<Unresolved>,
    /// The terms searched for candidates, each with what it matches.
    pub terms: Vec<TermMatches>,
}

/// Extracts identifiers the description cited verbatim in backticks, e.g.
/// "the `grad_rgb` helper" → ["grad_rgb"]. Order-preserving, deduplicated,
/// complete. Punctuation adjacent to the identifier inside the
/// backticks (trailing commas) is stripped by `clean_token`.
pub fn extract_verbatim_identifiers(text: &str) -> Vec<String> {
    let mut out = Distinct::default();
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('`') else {
            break;
        };
        let raw = &after_open[..close];
        let cleaned = clean_token(raw);
        if !cleaned.is_empty() {
            out.add(&cleaned);
        }
        rest = &after_open[close + 1..];
    }
    out.into_values()
}

/// Keep source spelling and reserve space for references before prose.
pub fn tokenize_natural(title: &str, description: &str) -> Vec<String> {
    References::scan(title, description).tokens()
}

pub fn clean_token(raw: &str) -> String {
    references::clean(raw)
}

/// Legacy single-group input. Prefer the full text for clause-local file scope.
pub fn search_and_classify(
    store: &GraphStore,
    verbatim_tokens: &[String],
    natural_tokens: &[String],
    index_dir: Option<&Path>,
) -> MatchOutcome {
    classify(
        store,
        References::from_tokens(verbatim_tokens, natural_tokens),
        index_dir,
    )
    .unwrap_or_else(|err| {
        eprintln!("cannot verify source references: {err}");
        MatchOutcome::default()
    })
}

pub(crate) fn match_text(
    store: &GraphStore,
    title: &str,
    description: &str,
    index_dir: Option<&Path>,
) -> Result<MatchOutcome, String> {
    classify(store, References::scan(title, description), index_dir)
}

/// The graph and the indexes are read once for the whole text. What grows with the number of references is the
/// work on each one in memory.
fn classify(
    store: &GraphStore,
    refs: References,
    index_dir: Option<&Path>,
) -> Result<MatchOutcome, String> {
    let resolution = resolution::resolve(&refs, store)?;
    let (hits, terms) = lexical_hits(store, &refs.lexical(), index_dir);
    let lexical = hits.into_iter().map(|hit| (hit, MatchMode::Lexical));
    let best = best_of(resolution.hits.into_iter().chain(lexical));
    let (matched, candidates) = enrich(store, best)
        .into_iter()
        .partition(|m| m.match_mode != MatchMode::Lexical);
    Ok(MatchOutcome {
        matched,
        candidates,
        paths: resolution.paths,
        unresolved: resolution.unresolved,
        terms,
    })
}

/// Each symbol once, at the place of its first hit, with the highest-ranked `MatchMode` of all its hits: a
/// later weaker hit never downgrades it.
fn best_of(
    hits: impl Iterator<Item = (search::SearchResult, MatchMode)>,
) -> Vec<(search::SearchResult, MatchMode)> {
    let mut best: Vec<(search::SearchResult, MatchMode)> = Vec::new();
    let mut position: HashMap<String, usize> = HashMap::new();
    for (hit, mode) in hits {
        match position.entry(hit.qualified_name.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(best.len());
                best.push((hit, mode));
            }
            Entry::Occupied(entry) => {
                let held = &mut best[*entry.get()].1;
                if mode.rank() > held.rank() {
                    *held = mode;
                }
            }
        }
    }
    best
}

/// The search hits of every term, restricted to CODE SYMBOLS, and what each term matches in all. A search that
/// fails leaves the proven references whole: it says so and suggests nothing.
fn lexical_hits(
    store: &GraphStore,
    terms: &[String],
    index_dir: Option<&Path>,
) -> (Vec<search::SearchResult>, Vec<TermMatches>) {
    let options = search::SearchOptions {
        limit: MATCHES_PER_TOKEN,
        label_filter: None,
        min_score: 0.0,
    };
    let queries: Vec<&str> = terms.iter().map(String::as_str).collect();
    let found = search::Searcher::open(store, &options, index_dir)
        .and_then(|s| Ok((s.search(&queries)?, s.count_symbols(&queries)?)));
    let (found, totals) = found.unwrap_or_else(|err| {
        eprintln!("[ap] prepare_prd_input: no candidate, the search failed: {err}");
        Default::default()
    });
    let mut hits = Vec::new();
    let mut matches = Vec::new();
    for ((term, results), total) in terms.iter().zip(found).zip(totals) {
        let before = hits.len();
        let symbols = results
            .into_iter()
            .filter(|h| is_code_symbol(h) && h.score > 0.0);
        hits.extend(symbols);
        if total > 0 {
            matches.push(TermMatches {
                term: term.clone(),
                listed: hits.len() - before,
                total,
            });
        }
    }
    (hits, matches)
}

/// True for a hit the graph holds as a code symbol, false for a doc-content
/// `File` hit. The PRD matcher grounds claims about CODE; a file surfaced by
/// its prose is evidence of documentation, not of a symbol.
fn is_code_symbol(hit: &search::SearchResult) -> bool {
    !hit.label.eq_ignore_ascii_case(NODE_FILE)
}

/// Adds the size of its community and its neighbours to each symbol. The neighbours come from the reader that
/// `get_context` uses, so PRD consumers see what the search tools show.
fn enrich(store: &GraphStore, hits: Vec<(search::SearchResult, MatchMode)>) -> Vec<MatchedSymbol> {
    let names: Vec<String> = hits.iter().map(|(h, _)| h.qualified_name.clone()).collect();
    let mut calls = related(store, &names, "Calls_", Direction::Out);
    let mut callers = related(store, &names, "Calls_", Direction::In);
    let mut uses = related(store, &names, "Uses_", Direction::Out);
    let sizes = search::community_sizes(store);
    let symbol = |(hit, match_mode): (search::SearchResult, MatchMode)| {
        let community = hit.community_id.as_ref();
        MatchedSymbol {
            community_size: community.and_then(|id| sizes.get(id).copied()),
            calls: take_names(&mut calls, &hit.qualified_name),
            called_by: take_names(&mut callers, &hit.qualified_name),
            uses: take_names(&mut uses, &hit.qualified_name),
            qualified_name: hit.qualified_name,
            name: hit.name,
            label: hit.label,
            file_path: hit.file_path,
            community_id: hit.community_id,
            processes: hit.process_names,
            match_mode,
            confidence: hit.score,
        }
    };
    hits.into_iter().map(symbol).collect()
}

fn take_names(related: &mut HashMap<String, Vec<RelatedSymbol>>, symbol: &str) -> Vec<String> {
    let found = related.remove(symbol).unwrap_or_default();
    found.into_iter().map(|r| r.name).collect()
}

pub fn matched_to_json(m: &MatchedSymbol) -> Value {
    json!({
        "qualified_name": m.qualified_name,
        "name": m.name,
        "label": m.label,
        "file_path": m.file_path,
        "community_id": m.community_id,
        "community_size": m.community_size,
        "processes": m.processes,
        "match_mode": m.match_mode.as_str(),
        "confidence": m.confidence,
        "relationships": {
            "calls": m.calls,
            "called_by": m.called_by,
            "uses": m.uses,
        }
    })
}

pub fn unresolved_to_json(u: &Unresolved) -> Value {
    json!({ "reference": u.reference, "reason": u.reason.as_str() })
}

pub fn term_to_json(t: &TermMatches) -> Value {
    json!({ "term": t.term, "listed": t.listed, "total": t.total })
}

pub fn dedup_keys<F>(matched: &[MatchedSymbol], key: F) -> Vec<String>
where
    F: Fn(&MatchedSymbol) -> Option<String>,
{
    let mut out = Distinct::default();
    for key in matched.iter().filter_map(key).filter(|k| !k.is_empty()) {
        out.add(&key);
    }
    out.into_values()
}

pub fn impacted_processes_from_symbols(matched: &[MatchedSymbol]) -> Vec<String> {
    let mut out = Distinct::default();
    for process in matched.iter().flat_map(|m| &m.processes) {
        out.add(process);
    }
    out.into_values()
}

// ---------------------------------------------------------------------------
// Tests — pure helpers that don't need a graph, plus the measured evidence
// that a score threshold cannot separate lexical false positives from
// genuine partial-word hits (the basis for the match_mode design above).
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;

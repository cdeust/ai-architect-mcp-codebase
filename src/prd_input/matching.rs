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
use super::references::{self, References};
use crate::graph_store::{cypher_str, GraphStore, NODE_FILE};
use crate::search;
use serde_json::{json, Value};
use std::path::Path;

// Minimum token length — single-letter tokens ("a", "i") produce noise.
// source: Lucene StandardAnalyzer default behavior (min length 2+ for
// general-purpose text indexing). Stricter than BM25's bare minimum so the
// per-token search stays focused on symbol-like words.
pub const MIN_TOKEN_LEN: usize = 3;

// Cap token count so a pathologically-long description can't explode the
// search budget. Shared by prose, paths and cited identifiers. source: stage-4 brief ("compact artifact") —
// no paper source.
pub const MAX_TOKENS: usize = 32;

// source: stage-4 brief — "top-3 matches per token" caps the cost of
// description-driven search. Not paper-backed; chosen to keep output
// compact while capturing the obvious per-token hit plus two backups.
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

    /// Trust ordering: Verbatim > ExactName > Lexical. Used by
    /// `search_and_classify`/`upsert_best` to make sure a symbol hit by
    /// several tokens with different modes always keeps its BEST evidence,
    /// regardless of which token was processed first.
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
    /// It designates a declaration beyond the first `MAX_TOKENS` ones.
    OverLimit,
    /// The text names more distinct references than one request looks up; none was.
    TooManyReferences,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::NoPath => "no_path",
            Reason::NotAName => "not_a_name",
            Reason::NoDeclaration => "no_declaration",
            Reason::SeveralDeclarations => "several_declarations",
            Reason::SeveralFiles => "several_files",
            Reason::OverLimit => "over_limit",
            Reason::TooManyReferences => "too_many_references",
        }
    }
}

/// A reference as the text spells it (`*` for all of them), and why it is in no match.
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
}

/// Extracts identifiers the description cited verbatim in backticks, e.g.
/// "the `grad_rgb` helper" → ["grad_rgb"]. Order-preserving, deduplicated,
/// capped at MAX_TOKENS. Punctuation adjacent to the identifier inside the
/// backticks (trailing commas) is stripped by `clean_token`.
pub fn extract_verbatim_identifiers(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('`') else {
            break;
        };
        let raw = &after_open[..close];
        let cleaned = clean_token(raw);
        if !cleaned.is_empty() && !out.iter().any(|t| t == &cleaned) {
            out.push(cleaned);
        }
        rest = &after_open[close + 1..];
        if out.len() >= MAX_TOKENS {
            break;
        }
    }
    out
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

fn classify(
    store: &GraphStore,
    refs: References,
    index_dir: Option<&Path>,
) -> Result<MatchOutcome, String> {
    let mut best = Vec::new();
    let resolution = refs.resolve(store)?;
    for (hit, mode) in resolution.hits {
        upsert_best(&mut best, hit, mode);
    }
    for token in refs.lexical() {
        for hit in search_hits(store, &token, index_dir) {
            upsert_best(&mut best, hit, MatchMode::Lexical);
        }
    }
    let mut matched: Vec<MatchedSymbol> = Vec::new();
    let mut candidates: Vec<MatchedSymbol> = Vec::new();
    for (hit, mode) in best {
        let enriched = enrich(store, hit, mode);
        if mode == MatchMode::Lexical {
            candidates.push(enriched);
        } else {
            matched.push(enriched);
        }
    }

    Ok(MatchOutcome {
        matched,
        candidates,
        paths: resolution.paths,
        unresolved: resolution.unresolved,
    })
}

/// Inserts `hit` into `best` keyed by qualified_name, keeping the
/// highest-ranked `MatchMode` seen so far for that symbol (see
/// `search_and_classify` doc comment for why this must never downgrade).
fn upsert_best(
    best: &mut Vec<(search::SearchResult, MatchMode)>,
    hit: search::SearchResult,
    mode: MatchMode,
) {
    if let Some(existing) = best
        .iter_mut()
        .find(|(h, _)| h.qualified_name == hit.qualified_name)
    {
        if mode.rank() > existing.1.rank() {
            existing.1 = mode;
        }
        return;
    }
    best.push((hit, mode));
}

/// Search hits for one token, restricted to CODE SYMBOLS.
fn search_hits(
    store: &GraphStore,
    token: &str,
    index_dir: Option<&Path>,
) -> Vec<search::SearchResult> {
    let opts = search::SearchOptions {
        limit: MATCHES_PER_TOKEN,
        label_filter: None,
        min_score: 0.0,
    };
    search::search_graph(store, token, &opts, index_dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|hit| is_code_symbol(hit) && hit.score > 0.0)
        .collect()
}

/// True for a hit the graph holds as a code symbol, false for a doc-content
/// `File` hit. The PRD matcher grounds claims about CODE; a file surfaced by
/// its prose is evidence of documentation, not of a symbol.
fn is_code_symbol(hit: &search::SearchResult) -> bool {
    !hit.label.eq_ignore_ascii_case(NODE_FILE)
}

fn enrich(store: &GraphStore, hit: search::SearchResult, match_mode: MatchMode) -> MatchedSymbol {
    let confidence = hit.score;
    let community_size = hit
        .community_id
        .as_ref()
        .and_then(|cid| lookup_community_size(store, cid));
    // 1-hop neighbors via get_context — reuses the SAME three-layer lookup
    // that get_context uses, so PRD consumers see exactly what the search
    // tools expose. Graceful degradation if the symbol is fuzzy-matched only.
    let (calls, called_by, uses) = match search::get_context(store, &hit.qualified_name) {
        Ok(ctx) => (
            ctx.calls.iter().map(|r| r.name.clone()).collect(),
            ctx.called_by.iter().map(|r| r.name.clone()).collect(),
            ctx.uses.iter().map(|r| r.name.clone()).collect(),
        ),
        Err(_) => (Vec::new(), Vec::new(), Vec::new()),
    };
    MatchedSymbol {
        qualified_name: hit.qualified_name,
        name: hit.name,
        label: hit.label,
        file_path: hit.file_path,
        community_id: hit.community_id,
        community_size,
        processes: hit.process_names,
        calls,
        called_by,
        uses,
        match_mode,
        confidence,
    }
}

fn lookup_community_size(store: &GraphStore, community_id: &str) -> Option<u64> {
    let escaped = cypher_str(community_id);
    let cypher =
        format!("MATCH (c:Community) WHERE c.id = {escaped} RETURN c.member_count LIMIT 1");
    let qr = store.execute_query(&cypher).ok()?;
    let row = qr.rows.first()?;
    row.first().and_then(|s| s.parse::<u64>().ok())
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

pub fn dedup_keys<F>(matched: &[MatchedSymbol], key: F) -> Vec<String>
where
    F: Fn(&MatchedSymbol) -> Option<String>,
{
    let mut out: Vec<String> = Vec::new();
    for m in matched {
        if let Some(k) = key(m) {
            if !k.is_empty() && !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

pub fn impacted_processes_from_symbols(matched: &[MatchedSymbol]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in matched {
        for p in &m.processes {
            if !out.contains(p) {
                out.push(p.clone());
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests — pure helpers that don't need a graph, plus the measured evidence
// that a score threshold cannot separate lexical false positives from
// genuine partial-word hits (the basis for the match_mode design above).
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;

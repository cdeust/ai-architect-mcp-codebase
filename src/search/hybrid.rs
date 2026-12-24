// search::hybrid — BM25 + vector retrieval fused by RRF.
//
// Split from `search/mod.rs` when that file crossed the §4.1 cap. This is the
// path `search_graph` takes whenever an index was built beside the graph; the
// substring scorer next door is the fallback when one was not.

use super::binding::Bindings;
use super::enrichment::{BoostWeights, RankBoosts};
use super::{bm25, rrf, sort_and_truncate, vector};
use super::{SearchOptions, SearchResult};
use crate::graph_store::{GraphStore, NODE_FILE};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tantivy::DocAddress;

/// Which hybrid indexes exist beside the graph, and where they live.
///
/// Grouping them removes the `Option<&Path>` that `search_hybrid` previously
/// carried alongside two booleans that already implied it was `Some` — the two
/// `unwrap()` calls that pairing forced are gone with it.
pub(super) struct HybridIndexes<'a> {
    pub(super) dir: &'a Path,
    pub(super) bm25: bool,
    pub(super) vector: bool,
}

/// How many results each retriever is asked for, as a multiple of the caller's
/// limit. RRF needs more candidates than it returns, because a document ranked
/// poorly by one retriever and well by the other must appear in both lists to
/// be fused at all.
const OVERFETCH_FACTOR: usize = 3;

/// Extra depth the DEFAULT, unfiltered pool carries because the corpus this
/// tool draws from is now permanently mixed.
///
/// `OVERFETCH_FACTOR` was sized when the index held symbol documents and
/// nothing else. Since fleet-watch#112 it also holds doc/prose file bodies,
/// which compete for the same top-K on the same terms — so the same 60-candidate
/// pool now yields FEWER symbol candidates than it did before this PR, and a
/// marginal symbol that used to be fused is silently gone. That is a recall
/// regression on this tool's primary documented path ("USE THIS INSTEAD OF
/// grep/ripgrep"), not on an opt-in one.
///
/// To keep the pre-PR symbol-candidate count under a doc share of `s`, the pool
/// must grow by `1/(1-s)`. Doubling covers every corpus up to `s = 0.5` — a
/// repository whose indexed doc bodies outnumber all its symbols combined.
///
/// source: measured on this repository, 2026-08-26, from its own
/// `analyze_codebase` run — 5148 BM25 documents, of which 5103 are symbols and
/// 45 are doc bodies, i.e. `s = 0.87%`. The measured need here is a factor of
/// 1.009; 2 is deliberately far above it, because the constant has to hold for
/// documentation-heavy repositories this one is not representative of.
const MIXED_CORPUS_HEADROOM: usize = 2;

/// The candidate pool each retriever is asked for before any escalation.
fn base_fetch_limit(options: &SearchOptions) -> usize {
    let target = options.limit.saturating_mul(OVERFETCH_FACTOR);
    target.saturating_mul(MIXED_CORPUS_HEADROOM)
}

/// One retriever hit, reduced to what ranking and filtering need.
pub(super) struct Candidate {
    pub(super) key: String,
    pub(super) label: String,
}

/// Whether `candidate` survives the caller's `label_filter`.
fn passes_label_filter(candidate: &Candidate, options: &SearchOptions) -> bool {
    match options.label_filter.as_deref() {
        Some(filter) => candidate.label.eq_ignore_ascii_case(filter),
        None => true,
    }
}

/// Fetches from one retriever and returns its hits as an RRF ranking, with the
/// caller's `label_filter` already applied.
///
/// Filtering HERE — at the earliest point the label is known — is the fix for
/// the starvation the previous revision only half-addressed. `label_filter`
/// used to be applied during enrichment, which sits behind TWO truncations: the
/// retriever's own top-K, and `rrf::fuse`'s cut to `limit * 2`. Widening only
/// the first left the second binding, so a deeper fetch was cut straight back
/// to 40 fused hits before the filter ever ran, and a narrow class still came
/// back empty. Neither retriever can push a label predicate down (the BM25
/// `label` field is STORED but not INDEXED, and the vector index has no
/// predicate at all), but both RETURN the label on every hit — so the filter
/// can run before the ranking is built, which is what makes the fusion budget
/// get spent on candidates that can actually survive.
///
/// Depth escalates instead of being fixed, because how deep is deep enough is a
/// property of how rare the requested class is in THIS index, which no constant
/// can know. Measured on this repository, the searchable classes span
/// Function at 58.3% of the index down to Trait at 0.23% — two and a half
/// orders of magnitude. A single widened constant is therefore wrong in both
/// directions at once: wasteful for the common labels that `tool_schemas.rs`
/// documents as the standard way to narrow a search, and still too shallow for
/// the rarest. Doubling from the ordinary depth until the pool holds enough
/// survivors self-calibrates to whatever the class share actually is, in any
/// repository, and costs a common label nothing — a `Function` filter is
/// satisfied by the first fetch and never escalates at all.
fn retrieve_ranked<F>(fetch: F, options: &SearchOptions) -> Result<Vec<rrf::RankedEntry>, String>
where
    F: Fn(usize) -> Result<Vec<Candidate>, String>,
{
    let target = options.limit.saturating_mul(OVERFETCH_FACTOR);
    let mut fetch_limit = base_fetch_limit(options);
    loop {
        let hits = fetch(fetch_limit)?;
        let exhausted = hits.len() < fetch_limit;
        let kept: Vec<String> = hits
            .into_iter()
            .filter(|c| passes_label_filter(c, options))
            .map(|c| c.key)
            .collect();

        // Stop when the pool is deep enough or when the index has no more to
        // give. The index is finite and the depth doubles, so the loop ends,
        // and all its fetches together read at most four times the matches.
        if kept.len() >= target || exhausted {
            return Ok(as_ranking(kept));
        }
        fetch_limit = fetch_limit.saturating_mul(2);
    }
}

/// Boost weights for the fused path. Three orders of magnitude below the
/// substring path's: RRF scores cluster tightly around 1/(k+rank), so a nudge
/// sized for a 0..1 score would dominate the ranking rather than tilt it.
const HYBRID_WEIGHTS: BoostWeights = BoostWeights {
    small_community: 0.002,
    per_process: 0.001,
};

/// Turns a retriever's ordered qualified names into an RRF input list. Rank is
/// 1-based: RRF's denominator is `k + rank`, so a 0-based rank would give the
/// top hit a different weight than the formula intends.
fn as_ranking(qualified_names: impl IntoIterator<Item = String>) -> Vec<rrf::RankedEntry> {
    qualified_names
        .into_iter()
        .enumerate()
        .map(|(i, key)| rrf::RankedEntry { key, rank: i + 1 })
        .collect()
}

/// The indexes of one graph, opened once for all the queries of a search.
pub(super) struct Hybrid {
    bm25: Option<bm25::OpenIndex>,
    vector: Option<vector::OpenIndex>,
    boosts: RankBoosts,
}

impl Hybrid {
    pub(super) fn open(store: &GraphStore, indexes: &HybridIndexes<'_>) -> Result<Self, String> {
        let bm25 = indexes.bm25.then(|| indexes.dir.join("bm25"));
        let vector = indexes.vector.then_some(indexes.dir);
        Ok(Self {
            bm25: bm25.map(|dir| bm25::OpenIndex::open(&dir)).transpose()?,
            vector: vector.map(vector::OpenIndex::open).transpose()?,
            boosts: RankBoosts::load(store)?,
        })
    }

    /// The keys of `query` in fused order (Cormack et al. 2009, k=60).
    fn ranking(&self, query: &str, options: &SearchOptions) -> Result<Vec<rrf::RrfResult>, String> {
        let mut lists = Vec::new();
        if let Some(index) = &self.bm25 {
            lists.push(retrieve_ranked(
                |n| {
                    let hits = index.query(query, n)?.into_iter();
                    Ok(hits.map(|r| candidate(r.qualified_name, r.label)).collect())
                },
                options,
            )?);
        }
        if let Some(index) = &self.vector {
            lists.push(retrieve_ranked(
                |n| {
                    let hits = index.query(query, n).into_iter();
                    Ok(hits.map(|r| candidate(r.qualified_name, r.label)).collect())
                },
                options,
            )?);
        }
        let lists: Vec<&[rrf::RankedEntry]> = lists.iter().map(Vec::as_slice).collect();
        Ok(rrf::fuse(&lists, options.limit.saturating_mul(2)))
    }

    /// The results of each query, in the order of `queries`.
    pub(super) fn search(
        &self,
        store: &GraphStore,
        queries: &[&str],
        options: &SearchOptions,
    ) -> Result<Vec<Vec<SearchResult>>, String> {
        let rankings = queries
            .iter()
            .map(|query| self.ranking(query, options))
            .collect::<Result<Vec<_>, _>>()?;
        let keys = rankings.iter().flatten().map(|hit| hit.key.clone());
        let bound = Bindings::load(store, keys.collect(), options)?;
        Ok(rankings
            .iter()
            .map(|ranking| {
                let hits = ranking.iter();
                let mut results: Vec<SearchResult> = hits
                    .filter_map(|hit| scored(&bound, hit, &self.boosts, options))
                    .collect();
                // `fused` is already deterministically ordered (rrf::fuse tie-breaks on
                // key) and enrichment preserves that order; sorting again here is what
                // makes both search paths expose the SAME documented order to the cursor.
                sort_and_truncate(&mut results, options.limit);
                results
            })
            .collect())
    }

    /// How many symbols each query matches in either index, ranked or not.
    pub(super) fn count_symbols(&self, queries: &[&str]) -> Result<Vec<usize>, String> {
        let symbols = SymbolDocuments::read(self)?;
        queries.iter().map(|q| symbols.count(self, q)).collect()
    }
}

fn candidate(key: String, label: String) -> Candidate {
    Candidate { key, label }
}

/// The symbol behind each document of the BM25 index, numbered as the vector index numbers its own, so that a
/// symbol both indexes find counts once.
struct SymbolDocuments(HashMap<DocAddress, u32>);

impl SymbolDocuments {
    fn read(indexes: &Hybrid) -> Result<Self, String> {
        let vector = indexes.vector.iter().flat_map(|index| &index.docs);
        let mut number: HashMap<String, u32> = HashMap::new();
        for (at, doc) in vector.enumerate() {
            number.insert(doc.qualified_name.clone(), at as u32);
        }
        let mut out = HashMap::new();
        let documents = indexes.bm25.as_ref().map(bm25::OpenIndex::documents);
        for (address, doc) in documents.transpose()?.unwrap_or_default() {
            if doc.label != NODE_FILE {
                let next = number.len() as u32;
                let at = *number.entry(doc.qualified_name).or_insert(next);
                out.insert(address, at);
            }
        }
        Ok(Self(out))
    }

    fn count(&self, indexes: &Hybrid, query: &str) -> Result<usize, String> {
        let vector = indexes.vector.iter().flat_map(|index| index.matches(query));
        let mut found: HashSet<u32> = vector.map(|(at, _)| at).collect();
        if let Some(index) = &indexes.bm25 {
            let matches = index.matches(query)?;
            found.extend(matches.iter().filter_map(|address| self.0.get(address)));
        }
        Ok(found.len())
    }
}

/// The node of one fused hit with its score, or `None` when the graph holds no
/// node for the key, or when the score falls under `options.min_score`.
///
/// ONE threshold, ONE scale, and the scale is the score the caller is
/// actually shown: the retrieval score plus `boost_for`, for symbols and files
/// alike, so `min_score` means one thing across result kinds and every result
/// returned has `score >= min_score`. Gating the raw score instead was tried in
/// review and silently dropped every symbol that cleared the bar only with its
/// boost (raw 0.0095 plus a 0.002 small-community boost against the
/// `min_score: 0.01` both production callers use).
fn scored(
    bound: &Bindings,
    hit: &rrf::RrfResult,
    boosts: &RankBoosts,
    options: &SearchOptions,
) -> Option<SearchResult> {
    let mut result = bound.get(&hit.key)?.clone();
    let community = result.community_id.as_deref();
    result.score = hit.score + boosts.boost_for(&result.qualified_name, community, &HYBRID_WEIGHTS);
    (result.score >= options.min_score).then_some(result)
}

#[cfg(test)]
#[path = "hybrid_tests.rs"]
mod tests;

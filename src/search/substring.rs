// search::substring — the graph-only fallback scorer.
//
// Split from `search/mod.rs` when that file crossed the §4.1 cap. `search_graph`
// takes this path when no BM25 or vector index was built beside the graph; it
// scans every searchable label and scores each candidate on substring overlap
// alone. It is the v1 ranking, kept so a graph without a search index still
// answers.

use super::binding::symbol;
use super::enrichment::{decode_row, return_clause, BoostWeights, RankBoosts};
use super::{sort_and_truncate, SearchOptions, SearchResult, SEARCHABLE_LABELS};
use crate::graph_store::{GraphStore, Memberships};

/// Boost weights for the fallback path, which scores overlap in 0..1.
const SUBSTRING_WEIGHTS: BoostWeights = BoostWeights {
    small_community: 0.1,
    per_process: 0.05,
};

/// Every symbol of the graph, read once for all the queries of a search. This path has no retriever to narrow
/// the candidates, so each query scores each symbol.
pub(super) struct Corpus(Vec<Candidate>);

struct Candidate {
    /// The answer for this symbol, with its boost in the place of the score.
    symbol: SearchResult,
    name_lower: String,
    qn_lower: String,
}

impl Corpus {
    pub(super) fn read(store: &GraphStore, options: &SearchOptions) -> Result<Self, String> {
        let boosts = RankBoosts::load(store)?;
        let mut out = Vec::new();
        for &label in SEARCHABLE_LABELS {
            let filter = options.label_filter.as_deref();
            if filter.is_some_and(|f| !f.eq_ignore_ascii_case(label)) {
                continue;
            }
            let (clause, has_lines) = return_clause(label);
            let nodes = format!("MATCH (n:{label}) RETURN {clause}");
            let memberships = Memberships::load(store, label, None)?;
            for row in &store.held_rows(&nodes, Vec::new())? {
                let Some(node) = decode_row(row, has_lines) else {
                    continue;
                };
                let mut symbol = symbol(node, label, &memberships);
                let community = symbol.community_id.as_deref();
                symbol.score =
                    boosts.boost_for(&symbol.qualified_name, community, &SUBSTRING_WEIGHTS);
                out.push(Candidate {
                    name_lower: symbol.name.to_lowercase(),
                    qn_lower: symbol.qualified_name.to_lowercase(),
                    symbol,
                });
            }
        }
        Ok(Self(out))
    }

    pub(super) fn search(&self, query: &str, options: &SearchOptions) -> Vec<SearchResult> {
        let query = query.to_lowercase();
        let terms: Vec<&str> = query.split_whitespace().collect();
        let mut results = Vec::new();
        for candidate in &self.0 {
            let score = candidate.score(&terms);
            if score > 0.0 && score >= options.min_score {
                let symbol = candidate.symbol.clone();
                results.push(SearchResult { score, ..symbol });
            }
        }
        sort_and_truncate(&mut results, options.limit);
        results
    }

    pub(super) fn count(&self, query: &str) -> usize {
        let query = query.to_lowercase();
        let terms: Vec<&str> = query.split_whitespace().collect();
        self.0.iter().filter(|c| c.score(&terms) > 0.0).count()
    }
}

impl Candidate {
    /// Zero when no term matches, whatever the boost.
    fn score(&self, terms: &[&str]) -> f64 {
        let best = terms
            .iter()
            .map(|term| term_score(term, &self.name_lower, &self.qn_lower))
            .fold(0.0, f64::max);
        if best == 0.0 {
            return 0.0;
        }
        let all_match = terms
            .iter()
            .all(|t| self.qn_lower.contains(t) || self.name_lower.contains(t));
        let multi_bonus = if all_match && terms.len() > 1 {
            0.1
        } else {
            0.0
        };
        (best + multi_bonus + self.symbol.score).min(1.0)
    }
}

fn term_score(term: &str, name_lower: &str, qn_lower: &str) -> f64 {
    if name_lower == term {
        return 1.0;
    }
    if !name_lower.is_empty() && name_lower.contains(term) {
        let ratio = term.len() as f64 / name_lower.len() as f64;
        return 0.7 + 0.3 * ratio;
    }
    if !qn_lower.is_empty() && qn_lower.contains(term) {
        let ratio = term.len() as f64 / qn_lower.len() as f64;
        return 0.5 * (1.0 + ratio);
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_term_score_exact() {
        assert_eq!(term_score("main", "main", "src/main.rs::main"), 1.0);
    }

    #[test]
    fn test_term_score_contains_name() {
        let s = term_score(
            "handle",
            "handle_tool_call",
            "src/main.rs::handle_tool_call",
        );
        assert!(s > 0.7 && s < 1.0, "expected 0.7..1.0, got {s}");
    }

    #[test]
    fn test_term_score_contains_qn_only() {
        let s = term_score(
            "main.rs",
            "handle_tool_call",
            "src/main.rs::handle_tool_call",
        );
        assert!(s > 0.5 && s < 1.0, "expected 0.5..1.0, got {s}");
    }

    #[test]
    fn test_term_score_no_match() {
        assert_eq!(term_score("zzzzz", "main", "src/main.rs::main"), 0.0);
    }
}

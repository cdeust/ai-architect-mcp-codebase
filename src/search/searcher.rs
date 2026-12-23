//! One search over one graph, for any number of queries.
use super::hybrid::{Hybrid, HybridIndexes};
use super::substring::Corpus;
use super::{reject_unservable_file_filter, SearchOptions, SearchResult};
use crate::graph_store::GraphStore;
use std::path::Path;

/// What a search reads once, whatever the number of its queries: the indexes built beside the graph, or every
/// symbol of a graph without them.
pub struct Searcher<'a> {
    store: &'a GraphStore,
    options: &'a SearchOptions,
    source: Source,
}

enum Source {
    Hybrid(Box<Hybrid>),
    /// Fallback: graph-only substring search (v1 behavior).
    Substring(Corpus),
}

impl<'a> Searcher<'a> {
    /// The search-index directory is passed by the caller (sibling `search_index/` of the graph dir). It used
    /// to go through the process-wide variable `AA_SEARCH_INDEX_DIR`, which raced across parallel callers
    /// (source: root-cause audit of the stage3d_hybrid_search flake).
    pub fn open(
        store: &'a GraphStore,
        options: &'a SearchOptions,
        index_dir: Option<&Path>,
    ) -> Result<Self, String> {
        let indexes = index_dir.map(|dir| HybridIndexes {
            dir,
            bm25: dir.join("bm25").exists(),
            vector: dir.join("vector_index.bin").exists(),
        });
        // This is a question about the index, not about a query, so it comes before anything a query can decide:
        // an empty query with a filter that no index serves is refused too.
        reject_unservable_file_filter(options, indexes.as_ref())?;
        let source = match indexes {
            Some(indexes) if indexes.bm25 || indexes.vector => {
                Source::Hybrid(Box::new(Hybrid::open(store, &indexes)?))
            }
            _ => Source::Substring(Corpus::read(store, options)?),
        };
        Ok(Self {
            store,
            options,
            source,
        })
    }

    /// The best results of each query, in the order of `queries`. A query without a word finds nothing.
    pub fn search(&self, queries: &[&str]) -> Result<Vec<Vec<SearchResult>>, String> {
        let mut found = match &self.source {
            Source::Hybrid(indexes) => indexes.search(self.store, queries, self.options)?,
            Source::Substring(corpus) => queries
                .iter()
                .map(|query| corpus.search(query, self.options))
                .collect(),
        };
        for (query, results) in queries.iter().zip(&mut found) {
            if query.trim().is_empty() {
                results.clear();
            }
        }
        Ok(found)
    }

    /// How many symbols each query matches: what `search` would return with no limit, files left out.
    pub fn count_symbols(&self, queries: &[&str]) -> Result<Vec<usize>, String> {
        match &self.source {
            Source::Hybrid(indexes) => indexes.count_symbols(queries),
            Source::Substring(corpus) => Ok(queries.iter().map(|q| corpus.count(q)).collect()),
        }
    }
}

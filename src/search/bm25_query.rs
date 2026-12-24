//! The read side of the BM25 index: opened once, asked any number of queries.
use super::{tokenize_symbol, OpenedFields};
use std::collections::HashSet;
use std::path::Path;
use tantivy::collector::sort_key::{SortBySimilarityScore, SortByString};
use tantivy::collector::{DocSetCollector, TopDocs};
use tantivy::query::{AllQuery, Query, QueryParser};
use tantivy::schema::{Field, Value as _};
use tantivy::{DocAddress, Index, Order, Searcher, TantivyDocument};

/// A document that a query matches: its key and its label.
pub(in crate::search) struct Bm25Result {
    pub(in crate::search) qualified_name: String,
    pub(in crate::search) label: String,
}

/// Queries the Tantivy index at `index_dir` once.
#[cfg(test)]
pub(in crate::search) fn query_index(
    index_dir: &Path,
    query_str: &str,
    limit: usize,
) -> Result<Vec<Bm25Result>, String> {
    if !index_dir.exists() {
        return Ok(Vec::new());
    }
    OpenIndex::open(index_dir)?.query(query_str, limit)
}

pub(in crate::search) struct OpenIndex {
    index: Index,
    searcher: Searcher,
    fields: OpenedFields,
    /// The name of the sort column, absent from an index built before it existed.
    sort_column: Option<String>,
}

impl OpenIndex {
    pub(in crate::search) fn open(index_dir: &Path) -> Result<Self, String> {
        let index =
            Index::open_in_dir(index_dir).map_err(|e| format!("tantivy open index: {e}"))?;
        let schema = index.schema();
        let fields = OpenedFields::resolve(&schema)?;
        let reader = index.reader().map_err(|e| format!("tantivy reader: {e}"))?;
        let key = schema.get_field_entry(fields.qualified_name);
        let sort_column = key.is_fast().then(|| key.name().to_string());
        Ok(Self {
            searcher: reader.searcher(),
            index,
            fields,
            sort_column,
        })
    }

    /// The query is tokenized the same way symbol names are. For a plain
    /// multi-word prose query that is a no-op — `tokenize_symbol` only splits on
    /// `_ : / .` and camelCase boundaries, none of which a space-separated query
    /// contains — so it does not distort doc-content queries either.
    ///
    /// Up to three fields are searched: `name`, `qualified_name` and
    /// (fleet-watch#112) `body`. `name` is boosted 2x over the other two, so an
    /// exact symbol-name match still outranks an incidental mention of the same
    /// words in a long doc's prose; `body` carries no boost of its own and so ranks
    /// level with `qualified_name`. Every `Field` handed to the parser is resolved
    /// from the OPENED index's own schema — see [`OpenedFields`] for why minting
    /// them from `build_schema` instead is a panic against any older index.
    fn parse(&self, query_str: &str) -> Result<Box<dyn Query>, String> {
        let mut parser = QueryParser::for_index(&self.index, self.fields.default_query_fields());
        parser.set_field_boost(self.fields.name, 2.0);
        parser
            .parse_query(&tokenize_symbol(query_str))
            .map_err(|e| format!("tantivy parse query: {e}"))
    }

    pub(in crate::search) fn query(
        &self,
        query_str: &str,
        limit: usize,
    ) -> Result<Vec<Bm25Result>, String> {
        let query = self.parse(query_str)?;
        // Resolve ties before TopDocs drops hits and RRF assigns ranks. Otherwise
        // equal scores follow DocAddress, which changes across index builds.
        // Source: Tantivy 0.27 collector/sort_key/mod.rs, test_order_by_score_then_string.
        // Tantivy reserves room for twice the limit before it reads anything, and refuses 0: the caller's own number
        // would end the process. No query finds more than every document.
        // Source: Tantivy 0.27 collector/top_score_collector.rs, with_limit and TopNComputer::new_with_comparator.
        let every = self.searcher.num_docs() as usize;
        let top = TopDocs::with_limit(limit.min(every).max(1));
        let hits: Vec<DocAddress> = if let Some(column) = &self.sort_column {
            let order = (
                (SortBySimilarityScore, Order::Desc),
                (SortByString::for_field(column), Order::Asc),
            );
            self.searcher
                .search(&query, &top.order_by(order))
                .map(|hits| hits.into_iter().map(|(_, at)| at).collect())
        } else {
            // Existing indexes have no sort column. Keep their original ranking
            // until rebuilt, without mutating an index during a read.
            self.searcher
                .search(&query, &top.order_by_score())
                .map(|hits| hits.into_iter().map(|(_, at)| at).collect())
        }
        .map_err(|e| format!("tantivy search: {e}"))?;
        let hits = hits.into_iter().take(limit);
        hits.map(|at| self.document(at)).collect()
    }

    /// Every document of the index with its address.
    pub(in crate::search) fn documents(&self) -> Result<Vec<(DocAddress, Bm25Result)>, String> {
        let all = self.collect(&AllQuery)?;
        all.into_iter()
            .map(|at| Ok((at, self.document(at)?)))
            .collect()
    }

    /// The address of every document that matches, without rank.
    pub(in crate::search) fn matches(
        &self,
        query_str: &str,
    ) -> Result<HashSet<DocAddress>, String> {
        self.collect(self.parse(query_str)?.as_ref())
    }

    fn collect(&self, query: &dyn Query) -> Result<HashSet<DocAddress>, String> {
        self.searcher
            .search(query, &DocSetCollector)
            .map_err(|e| format!("tantivy search: {e}"))
    }

    fn document(&self, at: DocAddress) -> Result<Bm25Result, String> {
        let doc: TantivyDocument = self
            .searcher
            .doc(at)
            .map_err(|e| format!("tantivy doc retrieve: {e}"))?;
        Ok(Bm25Result {
            qualified_name: field_text(&doc, self.fields.qualified_name),
            label: field_text(&doc, self.fields.label),
        })
    }
}

fn field_text(doc: &TantivyDocument, field: Field) -> String {
    doc.get_first(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

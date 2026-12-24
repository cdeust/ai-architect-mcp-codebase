// search::vector — Sparse TF-IDF vector search for semantic similarity.
//
// Neural embeddings (fastembed) were evaluated but add ~200MB ONNX Runtime
// dep. TF-IDF over tokenized symbol names provides semantic matching
// (e.g., "process incoming requests" finds "handle_tool_call" via shared
// vocabulary patterns) with zero additional dependencies.
//
// Tokenization: split on `_`, `::`, camelCase -> lowercase terms.
// Weighting: TF-IDF (term frequency * inverse document frequency).
// Similarity: cosine similarity between query vector and document vectors.
//
// Storage model — sparse, hand-rolled binary. source: Fermi audit April 2026.
// The previous implementation persisted a dense N_docs x |V| f32 matrix as
// CSV, which scaled as O(N * |V|) in both disk and RAM. On a 50K-symbol
// codebase with a 20K vocabulary that is ~4 GB. Observed corpora are
// Zipfian: each document's non-zero term count is bounded by its token
// count, typically under 30. Storing only non-zero (term_id, weight) pairs
// keeps the index at O(nnz) ~= 12 MB instead of 4 GB.
//
// Binary layout (little-endian throughout):
//   header:
//     u32 magic = 0x56454354 ("VECT")
//     u32 version = 1
//     u32 vocab_size
//     u32 doc_count
//   vocabulary: for each term,
//     u32 term_len
//     [u8; term_len] utf-8 bytes
//   documents: for each doc,
//     u32 qn_len, [u8] qualified_name utf-8
//     u32 name_len, [u8] name
//     u32 label_len, [u8] label
//     u32 fp_len, [u8] file_path
//     u32 nnz  (non-zero term count)
//     repeat nnz times: u32 term_id, f32 weight
//
// Length-prefixed so the reader never depends on delimiters and never
// copies the whole file into memory beyond the final struct.

use std::collections::HashMap;
use std::path::Path;

use super::bm25::tokenize_symbol;
use super::qualified_name::file_path_of;
use super::vector_format::{load_index, save_index};
use crate::graph_store::GraphStore;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// A single document in the vector index. Sparse representation: only
/// non-zero (term_id, weight) pairs are stored, sorted by term_id.
pub(super) struct VectorDoc {
    pub(super) qualified_name: String,
    pub(super) name: String,
    pub(super) label: String,
    pub(super) file_path: String,
    /// Sorted by term_id ascending. u32 term_id fits vocabularies up to 4B.
    pub(super) terms: Vec<(u32, f32)>,
}

/// In-memory vector index. Built once, queried many times.
pub struct VectorIndex {
    pub(super) docs: Vec<VectorDoc>,
    /// vocabulary[i] is the term with id = i. Sorted for deterministic id
    /// assignment; binary search recovers term_id from the term string.
    pub(super) vocabulary: Vec<String>,
}

/// A document that a query matches: its key and its label.
pub(super) struct VectorResult {
    pub(super) qualified_name: String,
    pub(super) label: String,
}

// ---------------------------------------------------------------------------
// Index building
// ---------------------------------------------------------------------------

// The label set + probe ORDER both come from `search::SEARCHABLE_LABELS`. This
// file used to keep a verbatim copy, which the drift guard could not see: a
// label added to the shared const would silently stop being indexed here while
// every set-equality assertion still passed.
use super::SEARCHABLE_LABELS;

/// Binary file magic and version for the sparse TF-IDF on-disk format.
/// source: Fermi audit April 2026 — replaces the old text CSV format.
pub(super) const VECTOR_MAGIC: u32 = 0x56454354; // "VECT"
pub(super) const VECTOR_VERSION: u32 = 1;

/// Builds a TF-IDF vector index from all symbol nodes in the graph.
/// Persists to `index_dir/vector_index.bin` for later loading.
pub fn build_index(store: &GraphStore, index_dir: &Path) -> Result<usize, String> {
    crate::runtime_policy::check_write_allowed(index_dir)?;
    std::fs::create_dir_all(index_dir).map_err(|e| format!("create vector index dir: {e}"))?;

    let raw_docs = collect_raw_docs(store)?;
    if raw_docs.is_empty() {
        return Ok(0);
    }

    let (vocabulary, idf, term_id_of) = build_vocabulary_idf(&raw_docs);
    let docs: Vec<VectorDoc> = raw_docs
        .into_iter()
        .map(|(qn, name, label, fp, tokens)| {
            let terms = compute_sparse_tf_idf(&tokens, &term_id_of, &idf);
            VectorDoc {
                qualified_name: qn,
                name,
                label,
                file_path: fp,
                terms,
            }
        })
        .collect();

    let doc_count = docs.len();
    let index = VectorIndex { docs, vocabulary };
    save_index(&index, index_dir)?;
    Ok(doc_count)
}

/// A symbol to index: qualified name, name, label, file path and terms.
type RawDoc = (String, String, String, String, Vec<String>);

fn collect_raw_docs(store: &GraphStore) -> Result<Vec<RawDoc>, String> {
    let mut raw_docs = Vec::new();
    for &label in SEARCHABLE_LABELS {
        let cypher = format!("MATCH (n:{label}) RETURN n.qualified_name, n.name, n.id");
        for row in &store.held_rows(&cypher, Vec::new())? {
            if row.len() < 3 {
                continue;
            }
            let qn = &row[0];
            let name_val = &row[1];
            let file_path = file_path_of(qn).to_string();
            let combined = format!("{} {} {}", name_val, label, qn);
            let tokens = tokenize_to_terms(&combined);
            raw_docs.push((
                qn.clone(),
                name_val.clone(),
                label.to_string(),
                file_path,
                tokens,
            ));
        }
    }
    Ok(raw_docs)
}

/// The index read once, its documents reachable from each term: a query costs the documents that hold one of
/// its terms, not the whole corpus.
pub(super) struct OpenIndex {
    pub(super) docs: Vec<VectorDoc>,
    term_id_of: HashMap<String, u32>,
    idf: Vec<f32>,
    norms: Vec<f32>,
    /// `postings[term]` lists the documents that hold the term, with its weight in each.
    postings: Vec<Vec<(u32, f32)>>,
}

impl OpenIndex {
    pub(super) fn open(index_dir: &Path) -> Result<Self, String> {
        let index = load_index(index_dir)?;
        let mut postings = vec![Vec::new(); index.vocabulary.len()];
        for (at, doc) in index.docs.iter().enumerate() {
            for &(term, weight) in &doc.terms {
                postings[term as usize].push((at as u32, weight));
            }
        }
        Ok(Self {
            idf: reconstruct_idf(&index),
            term_id_of: vocab_to_map(&index.vocabulary),
            norms: index.docs.iter().map(|d| sparse_norm(&d.terms)).collect(),
            docs: index.docs,
            postings,
        })
    }

    /// The position of every document with a positive cosine similarity, and that similarity.
    pub(super) fn matches(&self, query_str: &str) -> Vec<(u32, f32)> {
        let query =
            compute_sparse_tf_idf(&tokenize_to_terms(query_str), &self.term_id_of, &self.idf);
        let query_norm = sparse_norm(&query);
        if query_norm < NEGLIGIBLE_NORM {
            return Vec::new();
        }
        // The terms are in ascending order, so each sum adds up in the order of a merge of the two vectors.
        let mut dots: HashMap<u32, f32> = HashMap::new();
        for (term, weight) in query {
            for &(doc, held) in &self.postings[term as usize] {
                *dots.entry(doc).or_insert(0.0) += weight * held;
            }
        }
        dots.into_iter()
            .filter(|(doc, _)| self.norms[*doc as usize] >= NEGLIGIBLE_NORM)
            .map(|(doc, dot)| (doc, dot / (query_norm * self.norms[doc as usize])))
            .filter(|(_, score)| *score > 0.0)
            .collect()
    }

    pub(super) fn query(&self, query_str: &str, limit: usize) -> Vec<VectorResult> {
        let mut scored = self.matches(query_str);
        // Match search::sort_and_truncate before fusion. Equal cosine scores
        // otherwise inherit the graph scan order and can cross the cutoff.
        let key = |doc: u32| &self.docs[doc as usize].qualified_name;
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| key(a.0).cmp(key(b.0))));
        scored
            .into_iter()
            .take(limit)
            .map(|(doc, _)| &self.docs[doc as usize])
            .map(|doc| VectorResult {
                qualified_name: doc.qualified_name.clone(),
                label: doc.label.clone(),
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// TF-IDF computation — sparse
// ---------------------------------------------------------------------------

fn tokenize_to_terms(s: &str) -> Vec<String> {
    tokenize_symbol(s)
        .split_whitespace()
        .map(|t| t.to_string())
        .collect()
}

fn build_vocabulary_idf(
    raw_docs: &[(String, String, String, String, Vec<String>)],
) -> (Vec<String>, Vec<f32>, HashMap<String, u32>) {
    // Document frequency per term.
    let mut df: HashMap<String, usize> = HashMap::new();
    for (_, _, _, _, tokens) in raw_docs {
        let unique: std::collections::HashSet<&String> = tokens.iter().collect();
        for t in unique {
            *df.entry(t.clone()).or_insert(0) += 1;
        }
    }

    let n = raw_docs.len() as f32;
    let mut vocabulary: Vec<String> = df.keys().cloned().collect();
    vocabulary.sort();

    let idf: Vec<f32> = vocabulary
        .iter()
        .map(|term| {
            let d = df.get(term).copied().unwrap_or(1) as f32;
            (n / d).ln() + 1.0
        })
        .collect();

    let term_id_of = vocab_to_map(&vocabulary);
    (vocabulary, idf, term_id_of)
}

fn vocab_to_map(vocabulary: &[String]) -> HashMap<String, u32> {
    vocabulary
        .iter()
        .enumerate()
        .map(|(i, t)| (t.clone(), i as u32))
        .collect()
}

/// Returns the sparse TF-IDF representation: (term_id, weight) pairs sorted
/// by term_id. Only non-zero weights are stored.
fn compute_sparse_tf_idf(
    tokens: &[String],
    term_id_of: &HashMap<String, u32>,
    idf: &[f32],
) -> Vec<(u32, f32)> {
    let mut tf: HashMap<&str, f32> = HashMap::new();
    for t in tokens {
        *tf.entry(t.as_str()).or_insert(0.0) += 1.0;
    }
    let max_tf = tf.values().copied().fold(0.0f32, f32::max).max(1.0);

    let mut out: Vec<(u32, f32)> = Vec::with_capacity(tf.len());
    for (term, raw_tf) in &tf {
        if let Some(&id) = term_id_of.get(*term) {
            let norm_tf = 0.5 + 0.5 * (*raw_tf / max_tf);
            let w = norm_tf * idf[id as usize];
            if w != 0.0 {
                out.push((id, w));
            }
        }
    }
    out.sort_by_key(|(id, _)| *id);
    out
}

/// A sparse term vector: `(term_id, weight)` pairs kept sorted by term id, so
/// two of them can be merged in one linear pass. Named because the bare tuple
/// shape recurs across this module's signatures and stored documents.
type SparseTerms = [(u32, f32)];

fn sparse_norm(v: &SparseTerms) -> f32 {
    v.iter().map(|(_, w)| w * w).sum::<f32>().sqrt()
}

/// Below this norm a vector has no direction to compare.
const NEGLIGIBLE_NORM: f32 = 1e-10;

fn reconstruct_idf(index: &VectorIndex) -> Vec<f32> {
    let n = index.docs.len() as f32;
    let mut df = vec![0usize; index.vocabulary.len()];
    for doc in &index.docs {
        for (id, _) in &doc.terms {
            df[*id as usize] += 1;
        }
    }
    df.iter()
        .map(|&d| {
            let d = d.max(1) as f32;
            (n / d).ln() + 1.0
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // #638: a graph scan can emit equally relevant definitions in either order.
    #[test]
    fn vector_ties_at_cutoff_do_not_depend_on_scan_order() {
        let dir = tempfile::tempdir().unwrap();
        let docs = ["z", "a"].map(|file| VectorDoc {
            qualified_name: format!("{file}::find"),
            name: "find".into(),
            label: "Function".into(),
            file_path: file.into(),
            terms: vec![(0, 1.0)],
        });
        let index = VectorIndex {
            vocabulary: vec!["find".into()],
            docs: docs.into(),
        };
        save_index(&index, dir.path()).unwrap();
        let hits = OpenIndex::open(dir.path()).unwrap().query("find", 1);
        assert_eq!(hits[0].qualified_name, "a::find");
    }

    /// The cosine of a document with itself is 1, and a document that shares no term is no match.
    #[test]
    fn a_query_scores_the_documents_that_hold_one_of_its_terms() {
        let dir = tempfile::tempdir().unwrap();
        let doc = |name: &str, terms| VectorDoc {
            qualified_name: name.into(),
            name: name.into(),
            label: "Function".into(),
            file_path: String::new(),
            terms,
        };
        let index = VectorIndex {
            vocabulary: vec!["alpha".into(), "beta".into(), "gamma".into()],
            docs: vec![doc("x", vec![(0, 1.0)]), doc("y", vec![(1, 2.0), (2, 1.0)])],
        };
        save_index(&index, dir.path()).unwrap();
        let open = OpenIndex::open(dir.path()).unwrap();
        let hits = open.query("alpha", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].qualified_name, "x");
        let (_, score) = open.matches("alpha")[0];
        assert!((score - 1.0).abs() < 1e-5, "{score}");
        assert_eq!(open.matches("beta alpha").len(), 2);
        assert!(open.matches("unknown").is_empty());
    }

    #[test]
    fn test_tokenize_to_terms() {
        let terms = tokenize_to_terms("handle_tool_call");
        assert_eq!(terms, vec!["handle", "tool", "call"]);
    }

    #[test]
    fn test_sparse_round_trip() {
        let dir = std::env::temp_dir().join("vector_round_trip");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let idx = VectorIndex {
            vocabulary: vec!["alpha".into(), "beta".into(), "gamma".into()],
            docs: vec![VectorDoc {
                qualified_name: "a::b".into(),
                name: "b".into(),
                label: "Function".into(),
                file_path: "a".into(),
                terms: vec![(0, 0.5), (2, 1.25)],
            }],
        };
        save_index(&idx, &dir).unwrap();
        let loaded = load_index(&dir).unwrap();
        assert_eq!(loaded.vocabulary, idx.vocabulary);
        assert_eq!(loaded.docs.len(), 1);
        assert_eq!(loaded.docs[0].qualified_name, "a::b");
        assert_eq!(loaded.docs[0].terms, vec![(0, 0.5), (2, 1.25)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// indexer::batch — cross-file symbol accumulation for bulk insertion.
//
// Extracted from indexer/mod.rs (Fowler "Extract Class") to keep the pipeline
// entry point under the §4.1 file cap. Pure move: no behavior change.

use crate::graph_store::{GraphStore, PropEdgeList};
use std::collections::{BTreeSet, HashMap};

// Flush the accumulated symbol batch once it holds this many node rows.
// source: measured April 2026 (Fermi scalability audit) — bulk-inserting
// symbols PER FILE issued ~15 small bulk calls per file (one per label/edge
// table), each paying prepare-lookup + FFI round-trip overhead; at 500 files
// that was ~131 s of the 140 s indexing time. Accumulating across files and
// flushing in large batches turns ~7500 small calls into a few dozen large
// ones. 5000 rows bounds peak batch memory (~1-2 MB) while fully amortizing
// the per-call overhead; the existing BULK_BATCH_SIZE (500) still chunks each
// bulk call internally.
pub(super) const SYMBOL_FLUSH_THRESHOLD: usize = 5_000;

/// Flush once the names read as values and the facts of the Java files hold this many bytes: a file has up to 1 MiB of
/// them, and 5,000 files wait for the threshold above.
/// source: chosen, not tuned: a few times the 1 to 2 MB that the rows hold at their own threshold.
const FACT_FLUSH_BYTES: usize = 8 * 1024 * 1024;

/// What a name costs in its set beside its text: the string, its allocation and its place in a node of the tree.
/// source: `size_of::<String>()` is 24 on a 64-bit machine; the rest is rounded up.
const BYTES_BESIDE_A_NAME: usize = 64;

/// Accumulates parsed nodes and edges across many files so they can be
/// bulk-inserted in large batches instead of one small bulk call per file.
///
/// Safe because every edge the indexer emits is intra-file (Defines/HasMethod/
/// HasField/HasVariant, File→symbol) — there are no cross-file edges at index
/// time (Calls/Uses are resolved later). On flush, all nodes are inserted
/// before any edge, so every edge finds its endpoints. File/Directory nodes
/// (inserted eagerly per file) already exist when the symbol batch flushes.
#[derive(Default)]
pub(super) struct SymbolBatch {
    nodes: HashMap<String, Vec<Vec<(String, String)>>>,
    edges: HashMap<String, PropEdgeList>,
    ts_module_imports: Vec<(String, Vec<String>)>,
    value_reads: Vec<(String, BTreeSet<String>)>,
    value_read_bytes: usize,
    /// The file and the packed facts of each Java file (ADR-0067).
    java_units: Vec<(String, Vec<u8>)>,
    java_unit_bytes: usize,
    pub(super) node_row_count: usize,
}

impl SymbolBatch {
    pub(super) fn push_node(&mut self, label: &str, row: Vec<(String, String)>) {
        self.nodes.entry(label.to_string()).or_default().push(row);
        self.node_row_count += 1;
    }

    pub(super) fn push_ts_module_imports(&mut self, rel: &str, imports: Vec<String>) {
        self.ts_module_imports.push((rel.to_owned(), imports));
    }

    pub(super) fn push_value_reads(&mut self, rel: &str, names: BTreeSet<String>) {
        let bytes = names.iter().map(|name| name.len() + BYTES_BESIDE_A_NAME);
        self.value_read_bytes += bytes.sum::<usize>();
        self.value_reads.push((rel.to_owned(), names));
    }

    pub(super) fn push_java_unit(&mut self, rel: &str, packed: Vec<u8>) {
        self.java_unit_bytes += packed.len();
        self.java_units.push((rel.to_owned(), packed));
    }

    pub(super) fn reaches_flush_threshold(&self) -> bool {
        let facts = self.ts_module_imports.len() + self.value_reads.len() + self.java_units.len();
        self.node_row_count + facts >= SYMBOL_FLUSH_THRESHOLD
            || self.value_read_bytes + self.java_unit_bytes >= FACT_FLUSH_BYTES
    }

    pub(super) fn push_edge(
        &mut self,
        table: &str,
        from: String,
        to: String,
        props: Vec<(String, String)>,
    ) {
        self.edges
            .entry(table.to_string())
            .or_default()
            .push((from, to, props));
    }

    /// Inserts every accumulated node (all labels) and THEN every accumulated
    /// edge (all tables), so edges always resolve their endpoints. Empties
    /// the batch.
    pub(super) fn flush(&mut self, store: &GraphStore) -> Result<(), String> {
        for (label, rows) in self.nodes.drain() {
            store.bulk_insert_nodes(&label, &rows)?;
        }
        for (table, edges) in self.edges.drain() {
            store.bulk_insert_edges(&table, &edges)?;
        }
        store.write_ts_module_imports(&self.ts_module_imports)?;
        self.ts_module_imports.clear();
        store.write_value_reads(&self.value_reads)?;
        self.value_reads.clear();
        self.value_read_bytes = 0;
        store.write_java_units(&mut self.java_units)?;
        self.java_unit_bytes = 0;
        self.node_row_count = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file can hold a mebibyte of names, so what waits is bounded by its size and not by the number of files.
    #[test]
    fn the_names_read_as_values_flush_by_their_size() {
        let names = |count: usize| (0..count).map(|i| format!("name_{i}")).collect();
        let mut batch = SymbolBatch::default();
        for file in 0..100 {
            batch.push_value_reads(&format!("small{file}.rs"), names(100));
        }
        assert!(!batch.reaches_flush_threshold());
        batch.push_value_reads("large.rs", names(110_000));
        assert!(batch.reaches_flush_threshold());

        let dir = tempfile::tempdir().expect("tempdir");
        let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("graph");
        store.create_schema().expect("schema");
        batch.flush(&store).expect("flush");
        assert!(!batch.reaches_flush_threshold());

        // Review of #678: a file that no Java parser reads has a row of facts, and no other.
        for file in 0..100 {
            batch.push_java_unit(&format!("small{file}.xml"), vec![0; 1_000]);
        }
        assert!(!batch.reaches_flush_threshold());
        batch.push_java_unit("large.xml", vec![0; FACT_FLUSH_BYTES]);
        assert!(batch.reaches_flush_threshold());
    }
}

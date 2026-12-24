//! Reads for many names at once.
//!
//! No column but `id` is a key, so the engine scans the table of a label for
//! each query on a qualified name: a query per name costs names × nodes. Here
//! the names are one bound list that the engine joins with the table, which it
//! reads once. `WHERE n.qualified_name IN $names` reads it once too, and then
//! compares each node with each name.
//!
//! source: measured 2026-12-23 on the graph of Architect OS (4,579 functions):
//! 5,000 names take 383 ms with `IN` and 148 ms with the join, of which 145 ms
//! are for reading the list.

use std::collections::BTreeSet;

use super::{strings, GraphStore};

impl GraphStore {
    /// The rows of `MATCH {reading}` for each of `names`, which it calls `name`.
    /// Nothing is asked for no name.
    ///
    /// precondition: `reading` is of the server's own text, never of a caller's.
    pub(crate) fn read_by_name(
        &self,
        names: &BTreeSet<String>,
        reading: &str,
    ) -> Result<Vec<Vec<String>>, String> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let names: Vec<String> = names.iter().cloned().collect();
        let query = format!("UNWIND $names AS name MATCH {reading}");
        self.held_rows(&query, vec![("names", strings(&names))])
    }
}

/// Every name that `name` extends with `::`, the shortest first: for the id of
/// a symbol, the files and the items that it can be in.
pub(crate) fn extended_names(name: &str) -> impl DoubleEndedIterator<Item = &str> {
    // Two colons can begin at each of three in a row: `a:::b` is `b` of `a:` too.
    let pairs = name.as_bytes().windows(2).enumerate();
    pairs
        .filter(|(_, pair)| pair == b"::")
        .map(|(end, _)| &name[..end])
}

/// What the ids of all that `file` holds begin with, up to their first `::`: `split_part(id, '::', 1)` in the engine.
/// That is the path of the file, but for one that itself holds `::` or ends with a colon.
pub(crate) fn segment_in(file: &str) -> String {
    let within = format!("{file}::");
    within.split("::").next().unwrap_or_default().to_string()
}

/// [`segment_in`] of the file `f`, as the engine computes it.
pub(crate) const SEGMENT_IN_FILE: &str = "split_part(concat(f.id, '::'), '::', 1)";

/// How many queries a store has run, so that a test can tell whether an answer
/// over more symbols asks for more of them.
#[cfg(test)]
#[derive(Default)]
pub(super) struct QueryCount(std::cell::Cell<usize>);

#[cfg(test)]
impl QueryCount {
    pub(super) fn add_one(&self) {
        self.0.set(self.0.get() + 1);
    }
}

#[cfg(test)]
impl GraphStore {
    /// The queries that `work` runs on this store.
    pub(crate) fn count_queries<T>(&self, work: impl FnOnce() -> T) -> usize {
        let before = self.query_count.0.get();
        work();
        self.query_count.0.get() - before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_extends_each_of_the_names_it_begins_with() {
        let extended = |name| extended_names(name).collect::<Vec<_>>();
        assert_eq!(extended("a.rs::T::f"), ["a.rs", "a.rs::T"]);
        assert_eq!(extended("a:::f"), ["a", "a:"]);
        assert_eq!(extended("a.rs"), [""; 0]);
    }

    /// The engine splits the ids: both sides must split them in the same way.
    #[test]
    fn the_segment_of_a_file_is_the_one_that_the_engine_reads() {
        let dir = tempfile::tempdir().expect("a directory");
        let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("a store");
        for file in ["src/a.rs", "a.rs::b.rs", "c:", "d::", "e::f:", "é.rs"] {
            let item = crate::graph_store::cypher_str(&format!("{file}::item"));
            let of_a_file = SEGMENT_IN_FILE.replace("f.id", &crate::graph_store::cypher_str(file));
            let query = format!("RETURN split_part({item}, '::', 1), {of_a_file}");
            let split = store.execute_query(&query).expect("a segment").rows;
            assert_eq!(split, [[segment_in(file), segment_in(file)]], "{file}");
        }
    }

    #[test]
    fn each_name_gets_its_own_rows_and_an_absent_one_none() {
        let dir = tempfile::tempdir().expect("a directory");
        let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("a store");
        store.create_schema().expect("a schema");
        for (id, name) in [("1", "a"), ("2", "b"), ("3", r"b\'"), ("4", "b")] {
            let id = crate::graph_store::cypher_str(id);
            let name = crate::graph_store::cypher_str(name);
            let create = format!("CREATE (:Function {{id: {id}, qualified_name: {name}}})");
            store.execute_query(&create).expect("a node");
        }
        let read = |names: &[&str]| {
            let names = names.iter().map(|it| it.to_string()).collect();
            let reading =
                "(n:Function) WHERE n.qualified_name = name RETURN name, n.id ORDER BY n.id";
            store.read_by_name(&names, reading).expect("rows")
        };
        assert_eq!(read(&["b", "absent"]), [["b", "2"], ["b", "4"]]);
        assert_eq!(read(&[r"b\'"]), [[r"b\'", "3"]]);
        assert_eq!(store.count_queries(|| read(&["a", "b", "c"])), 1);
        assert_eq!(store.count_queries(|| read(&[])), 0);
    }
}

//! Reads of a graph that an earlier release wrote. It may lack a table this release reads: such a table holds no row,
//! and that is the whole tolerance. Every other failure of a read is an error for the caller, who would otherwise
//! answer "nothing calls it" where the graph was not read (ADR-0061).
use super::{GraphStore, PreparedStatement};
use lbug::Value;

/// The engine's own words, before this crate adds the statement to them: a statement can quote any text.
/// source: lbug 0.24.0, measured on 2026-12-24 with `MATCH (n:Absent) RETURN n` and `CALL table_info('Absent')`:
/// "Query execution failed: Binder exception: Table Absent does not exist." and
/// "Query execution failed: Catalog exception: Absent does not exist in catalog."
fn says_a_table_is_absent(engine: &str) -> bool {
    let binder =
        engine.contains("Binder exception: Table ") && engine.ends_with(" does not exist.");
    let catalog =
        engine.contains("Catalog exception: ") && engine.ends_with(" does not exist in catalog.");
    binder || catalog
}

impl GraphStore {
    /// The rows of a read, none where the graph lacks a table that it names. A property that a table lacks is an
    /// error: ask `node_column_exists` first where an older graph may lack it.
    pub(crate) fn held_rows(
        &self,
        cypher: &str,
        params: Vec<(&str, Value)>,
    ) -> Result<Vec<Vec<String>>, String> {
        #[cfg(test)]
        self.query_count.add_one();
        let statement: PreparedStatement = match self.cached_or_prepared(cypher) {
            Ok(statement) => statement,
            Err(refusal) if says_a_table_is_absent(&refusal.to_string()) => return Ok(Vec::new()),
            Err(refusal) => return Err(super::prepare_failed(cypher, &refusal)),
        };
        Ok(self.read_with(cypher, statement, params)?.rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_graph() -> (tempfile::TempDir, GraphStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("open");
        let ddl = "CREATE NODE TABLE File (id STRING, PRIMARY KEY (id))";
        store.execute_query(ddl).expect("ddl");
        let row = "CREATE (:File {id: 'a.rs'})";
        store.execute_query(row).expect("row");
        (dir, store)
    }

    #[test]
    fn a_table_the_graph_lacks_holds_no_row_and_any_other_failure_is_an_error() {
        let (_dir, store) = a_graph();
        let read = |cypher| store.held_rows(cypher, Vec::new());
        assert_eq!(
            read("MATCH (f:File) RETURN f.id"),
            Ok(vec![vec!["a.rs".to_string()]])
        );
        for absent in [
            "MATCH (n:Process) RETURN n.id",
            "MATCH (f:File)-[:Imports_File_File]->(g:File) RETURN g.id",
            "CALL table_info('Process') RETURN *",
        ] {
            assert_eq!(read(absent), Ok(Vec::new()), "{absent}");
        }
        for (failure, said) in [
            ("MATCH (f:File) RETURN f.path", "Cannot find property path"),
            ("MATCH (f:File RETURN f.id", "Parser exception"),
            (
                "MATCH (f:File) WHERE f.id = $id RETURN f.id",
                "id not found",
            ),
        ] {
            let error = read(failure).expect_err(failure);
            assert!(error.contains(said), "{error}");
        }
    }

    /// The statement is quoted in the message of a failure, and may spell the words of an absence.
    #[test]
    fn the_words_of_a_statement_are_not_those_of_the_engine() {
        let (_dir, store) = a_graph();
        let quoted =
            "MATCH (f:File) WHERE f.path = 'Binder exception: Table X does not exist.' RETURN f";
        assert!(store.held_rows(quoted, Vec::new()).is_err());
    }
}

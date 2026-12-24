//! Reads of a graph that an earlier release wrote. It may lack a table or a column that came since the first release:
//! such a table holds no row, such a column no value, and that is the whole tolerance. Every other failure of a read is
//! an error for the caller, who would otherwise answer "nothing calls it" where the graph was not read (ADR-0061).
use super::ddl::NODE_TABLE_SCHEMAS;
use super::{edge_column_types, GraphStore, REL_TABLES};
use crate::decisions::absent_element::{Absence, Refusal};
use lbug::Value;

/// What the first release wrote, a table and its columns on each line. Every release since has all of it, so that a graph
/// without a part of it is damaged, or is no graph of this server: no age explains it.
pub(crate) const FIRST_RELEASE: &str = include_str!("first_release.tsv");

/// The columns that the first release gave `table`, `None` when it had no such table.
fn first_columns(table: &str) -> Option<&'static str> {
    let mut tables = FIRST_RELEASE
        .lines()
        .filter_map(|line| line.split_once('\t'));
    tables.find(|(name, _)| *name == table).map(|it| it.1)
}

/// Whether this release gives a graph this table.
fn declares_table(table: &str) -> bool {
    NODE_TABLE_SCHEMAS.iter().any(|it| it.0 == table) || REL_TABLES.iter().any(|it| it.0 == table)
}

/// Whether this release gives `table` this column.
fn declares_column(table: &str, column: &str) -> bool {
    let mut nodes = NODE_TABLE_SCHEMAS.iter().filter(|it| it.0 == table);
    let is_column = |typed: &str| typed.split_whitespace().next() == Some(column);
    nodes.any(|it| it.1.split(',').any(is_column))
        || edge_column_types(table).iter().any(|it| it.0 == column)
}

fn first_had_column(table: &str, column: &str) -> bool {
    first_columns(table).is_some_and(|it| it.split(' ').any(|it| it == column))
}

/// The table that a refusal says is absent, in the engine's own words, before this crate adds the statement to them: a
/// statement can quote any text.
/// source: lbug 0.24.0, measured on 2026-12-24 with `MATCH (n:Absent) RETURN n` and `CALL table_info('Absent')`:
/// "Query execution failed: Binder exception: Table Absent does not exist." and
/// "Query execution failed: Catalog exception: Absent does not exist in catalog."
fn absent_table(engine: &str) -> Option<&str> {
    let said = |before, after| engine.split_once(before)?.1.strip_suffix(after);
    said("Binder exception: Table ", " does not exist.")
        .or_else(|| said("Catalog exception: ", " does not exist in catalog."))
}

/// The variable and the property of a refusal that says that no table of the variable has the property.
/// source: lbug 0.24.0, measured on 2026-12-24 with `MATCH (f:File) RETURN f.zz`:
/// "Query execution failed: Binder exception: Cannot find property zz for f."
fn absent_property(engine: &str) -> Option<(&str, &str)> {
    let (_, said) = engine.split_once("Binder exception: Cannot find property ")?;
    let (property, variable) = said.strip_suffix('.')?.split_once(" for ")?;
    Some((variable, property))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The table that `cypher` gives to `variable`: `(f:File)`, `[r:Calls_Function_Method]`.
fn table_of<'a>(cypher: &'a str, variable: &str) -> Option<&'a str> {
    let named = |open: char| cypher.split_once(&format!("{open}{variable}:"));
    let (_, rest) = named('(').or_else(|| named('['))?;
    rest.split(|c| !is_word(c)).next()
}

/// `cypher` with null in the place of this property, as Cypher reads a property that is not set. None where the property
/// is written in no place that this finds, as in the map of a pattern: the same statement would be refused again.
fn without_property(cypher: &str, variable: &str, property: &str) -> Option<String> {
    let (name, mut out, mut rest) = (format!("{variable}.{property}"), String::new(), cypher);
    while let Some((before, after)) = rest.split_once(&name) {
        out.push_str(before);
        let whole = !out.ends_with(is_word) && !after.starts_with(is_word);
        out.push_str(if whole { "NULL" } else { &name });
        rest = after;
    }
    let found = out + rest;
    (found != cypher).then_some(found)
}

/// What is read in the place of a statement that the engine refused.
enum Without {
    /// It read a table that the graph is older than.
    NoRows,
    /// The statement without a column that the graph is older than.
    Statement(String),
}

/// None where the graph was not read: `rattle/absent_element` proves which refusals those are.
fn read_without(cypher: &str, engine: &str) -> Result<Option<Without>, String> {
    let (refusal, without) = if let Some(table) = absent_table(engine) {
        let refusal = Refusal {
            names_element: true,
            declared: declares_table(table),
            in_first_release: first_columns(table).is_some(),
            readable_without: true,
        };
        (refusal, Some(Without::NoRows))
    } else if let Some((variable, property)) = absent_property(engine) {
        let table = table_of(cypher, variable).unwrap_or_default();
        let without = without_property(cypher, variable, property);
        let refusal = Refusal {
            names_element: true,
            declared: declares_column(table, property),
            in_first_release: first_had_column(table, property),
            readable_without: without.is_some(),
        };
        (refusal, without.map(Without::Statement))
    } else {
        (Refusal::default(), None)
    };
    let is_older = refusal.decide()? == Absence::OlderGraph;
    Ok(without.filter(|_| is_older))
}

impl GraphStore {
    /// Whether the graph says which of its imports are resolved. Where it does not, none of them can be counted as open.
    pub(crate) fn records_resolved_imports(&self) -> Result<bool, String> {
        self.node_column_exists(super::NODE_IMPORT, "is_resolved")
    }

    /// The rows of a read: none where the graph is older than a table that it names, and an empty text for a column that
    /// the graph is older than. Where "not recorded" and "nothing" are two answers, ask `node_column_exists`.
    pub(crate) fn held_rows(
        &self,
        cypher: &str,
        params: Vec<(&str, Value)>,
    ) -> Result<Vec<Vec<String>>, String> {
        let mut cypher = std::borrow::Cow::from(cypher);
        // Each turn takes one property out of the statement, which has a finite number of them. The engine refuses at
        // the second step a statement whose parameters have no type before they are bound.
        loop {
            let refused = match self.read_prepared(&cypher, params.clone()) {
                Ok(found) => return Ok(found.rows),
                Err(refused) => refused,
            };
            match read_without(&cypher, &refused.engine)?.ok_or(refused.error)? {
                Without::NoRows => return Ok(Vec::new()),
                Without::Statement(without) => cypher = without.into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A graph of the first release, with one file.
    fn an_old_graph() -> (tempfile::TempDir, GraphStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("open");
        for query in [
            "CREATE NODE TABLE File (id STRING, path STRING, name STRING, extension STRING, \
             size_bytes INT64, PRIMARY KEY (id))",
            "CREATE (:File {id: 'a.rs', path: 'a.rs'})",
        ] {
            store.execute_query(query).expect("a graph");
        }
        (dir, store)
    }

    fn rows(rows: &[&[&str]]) -> Result<Vec<Vec<String>>, String> {
        let row = |it: &&[&str]| it.iter().map(ToString::to_string).collect();
        Ok(rows.iter().map(row).collect())
    }

    #[test]
    fn what_came_after_the_first_release_holds_nothing_in_a_graph_that_lacks_it() {
        let (_dir, store) = an_old_graph();
        for (query, expected) in [
            (
                "MATCH (f:File) RETURN f.id, f.name",
                &[&["a.rs", ""][..]][..],
            ),
            ("MATCH (n:AstNode) RETURN n.id", &[]),
            (
                "MATCH (f:File)-[:References_File_File]->(g:File) RETURN g.id",
                &[],
            ),
            ("CALL table_info('AstNode') RETURN *", &[]),
            (
                "MATCH (f:File) RETURN f.id, f.cfg_gate, f.parse_errors, f.cfg_gate",
                &[&["a.rs", "", "", ""]],
            ),
            (
                "MATCH (f:File) WHERE f.cfg_gate IS NULL OR f.parse_errors > 3 RETURN f.id",
                &[&["a.rs"]],
            ),
            ("MATCH (f:File) WHERE f.cfg_gate = 'x' RETURN f.id", &[]),
        ] {
            assert_eq!(
                store.held_rows(query, Vec::new()),
                rows(expected),
                "{query}"
            );
        }
    }

    #[test]
    fn a_graph_without_what_every_release_wrote_and_a_wrong_statement_are_errors() {
        let (_dir, store) = an_old_graph();
        let damage = "ALTER TABLE File DROP path";
        store.execute_query(damage).expect("damage");
        for (query, said) in [
            ("MATCH (f:File) RETURN f.path", "Cannot find property path"),
            (
                "MATCH (n:Process) RETURN n.id",
                "Table Process does not exist",
            ),
            (
                "CALL table_info('Process') RETURN *",
                "Process does not exist",
            ),
            ("MATCH (f:File) RETURN f.zz", "Cannot find property zz"),
            (
                "MATCH (f:File {cfg_gate: 'x'}) RETURN f.id",
                "Cannot find property cfg_gate",
            ),
            ("MATCH (n:Zz) RETURN n.id", "Table Zz does not exist"),
            ("MATCH (f:File RETURN f.id", "Parser exception"),
            (
                "MATCH (f:File) WHERE f.id = $id RETURN f.id",
                "id not found",
            ),
            // A statement is quoted in the message of its failure, and may spell the words of an absence.
            (
                "MATCH (f:File) WHERE f.zz = 'Binder exception: Table AstNode does not exist.' \
                 RETURN f.id",
                "Cannot find property zz",
            ),
        ] {
            let error = store.held_rows(query, Vec::new()).expect_err(query);
            assert!(error.contains(said), "{error}");
        }
    }

    #[test]
    fn only_the_whole_name_of_a_property_is_taken_out() {
        let query =
            "MATCH (n:File) WHERE xn.cfg_gate = n.cfg_gate AND n.cfg_gate_2 = '' RETURN n.cfg_gate";
        assert_eq!(
            without_property(query, "n", "cfg_gate").unwrap(),
            "MATCH (n:File) WHERE xn.cfg_gate = NULL AND n.cfg_gate_2 = '' RETURN NULL"
        );
        let edge = "MATCH ()-[r:Calls_Function_Method]->() RETURN r.observed_count";
        assert!(without_property(edge, "r", "observed_count").is_some());
        assert_eq!(without_property(edge, "r", "zz"), None);
    }

    #[test]
    fn a_column_is_read_as_unset_only_where_it_is_newer_than_the_graph_can_be() {
        for (query, variable, property, is_tolerated) in [
            ("MATCH (n:File) RETURN n.cfg_gate", "n", "cfg_gate", true),
            (
                "MATCH ()-[r:Calls_Function_Method]->() RETURN r.observed_count",
                "r",
                "observed_count",
                true,
            ),
            // The first release wrote it.
            (
                "MATCH ()-[r:Calls_Function_Method]->() RETURN r.confidence",
                "r",
                "confidence",
                false,
            ),
            // No release did, for this table or for any.
            (
                "MATCH (n:Process) RETURN n.cfg_gate",
                "n",
                "cfg_gate",
                false,
            ),
            ("MATCH (n:File) RETURN n.zz", "n", "zz", false),
            // Of which table is not said.
            ("MATCH (n) RETURN n.cfg_gate", "n", "cfg_gate", false),
        ] {
            let engine =
                format!("Binder exception: Cannot find property {property} for {variable}.");
            let without = read_without(query, &engine).expect("a row of the table");
            assert_eq!(without.is_some(), is_tolerated, "{query}");
        }
    }

    /// The rule above holds for as long as no release takes away what the first one wrote.
    #[test]
    fn this_release_still_writes_all_that_the_first_one_did() {
        let tables = FIRST_RELEASE.lines().filter_map(|it| it.split_once('\t'));
        for (table, columns) in tables {
            let is_node = NODE_TABLE_SCHEMAS.iter().any(|it| it.0 == table);
            assert!(
                is_node || REL_TABLES.iter().any(|it| it.0 == table),
                "{table}"
            );
            for column in columns.split_whitespace() {
                assert!(declares_column(table, column), "{table}.{column}");
            }
        }
    }
}

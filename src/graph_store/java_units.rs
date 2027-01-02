//! The table of what the Java type resolver reads: one row for each Java file (ADR-0067).
//!
//! The id starts with the file and `::`, as that of every node which a file owns, so that the purge of a changed file
//! removes the row with the symbols. The table is in no node-label list: its rows are facts, not code.
use super::{GraphStore, BULK_BATCH_SIZE};
use lbug::{LogicalType, Value};
use std::collections::{BTreeMap, HashMap};

pub(crate) const TABLE: &str = "JavaUnit";
pub(crate) const COLUMNS: &str = "id STRING, file STRING, unit BLOB";

/// Which methods may have a caller that no call site shows: the resolver writes the whole table each time.
pub(crate) const DOUBT_TABLE: &str = "JavaDoubt";
pub(crate) const DOUBT_COLUMNS: &str = "id STRING, cause STRING, sites INT64";

/// Why the callers of a method in the graph may not be all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Doubt {
    /// A framework, a proxy or an annotation processor reads an annotation, and calls it.
    Annotated,
    /// The compiler calls it without a call in the source: `super()`, `iterator()`, `close()`.
    Inserted,
    /// A file that no Java parser reads in full holds its name.
    Mentioned,
    /// The resolver did not end over the rows of this graph, or could not read one: nothing says which methods have a doubt.
    Unread,
    /// So many sites are likely to mean a method of its name, and none of them is proved.
    Guessed(u32),
}

impl Doubt {
    fn stored(self) -> (&'static str, u32) {
        match self {
            Doubt::Annotated => ("annotated", 0),
            Doubt::Inserted => ("inserted", 0),
            Doubt::Mentioned => ("mentioned", 0),
            Doubt::Unread => ("unread", 0),
            Doubt::Guessed(sites) => ("guessed", sites),
        }
    }

    /// A cause that this release does not know is a doubt all the same.
    fn read(cause: &str, sites: &str) -> Self {
        match cause {
            "annotated" => Doubt::Annotated,
            "inserted" => Doubt::Inserted,
            "mentioned" => Doubt::Mentioned,
            "guessed" => Doubt::Guessed(sites.parse().unwrap_or(1)),
            _ => Doubt::Unread,
        }
    }
}

/// A row of `TABLE` by its key, with the size of what it holds.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Row {
    pub(crate) file: String,
    id: String,
    pub(crate) size: u64,
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("java units: {e}")
}

impl GraphStore {
    /// Writes the rows and empties the list. precondition: no row of these files is in the graph.
    pub(crate) fn write_java_units(&self, rows: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
        if rows.is_empty() {
            return Ok(());
        }
        let cypher = format!(
            "UNWIND $rows AS row CREATE (:{TABLE} {{id: row.id, file: row.file, unit: row.unit}})"
        );
        let fields = [
            ("id", LogicalType::String),
            ("file", LogicalType::String),
            ("unit", LogicalType::Blob),
        ];
        let ty = LogicalType::Struct {
            fields: fields.map(|(name, ty)| (name.to_owned(), ty)).into(),
        };
        while !rows.is_empty() {
            let chunk = rows.drain(..rows.len().min(BULK_BATCH_SIZE));
            let values = chunk
                .map(|(file, unit)| {
                    Value::Struct(vec![
                        ("id".to_owned(), Value::String(format!("{file}::java_unit"))),
                        ("file".to_owned(), Value::String(file)),
                        ("unit".to_owned(), Value::Blob(unit)),
                    ])
                })
                .collect();
            self.run_prepared(&cypher, Value::List(ty.clone(), values))?;
        }
        Ok(())
    }

    /// Every row without what it holds, by file. None in a graph whose Java facts have another form, or whose index did not
    /// end.
    pub(crate) fn java_unit_rows(&self) -> Result<Vec<Row>, String> {
        if !self.has_node_table(TABLE)? || !self.has_java_fact_form()? {
            return Ok(Vec::new());
        }
        let query = format!("MATCH (n:{TABLE}) RETURN n.file, n.id, octet_length(n.unit)");
        let mut found = Vec::new();
        for row in self.conn.query(&query).map_err(failed)? {
            if let Ok([Value::String(file), Value::String(id), Value::Int64(size)]) =
                <[Value; 3]>::try_from(row.map_err(failed)?)
            {
                let size = size.unsigned_abs();
                found.push(Row { file, id, size });
            }
        }
        found.sort_unstable();
        Ok(found)
    }

    /// What these rows hold, in their order.
    pub(crate) fn java_units(&self, rows: &[Row]) -> Result<Vec<Vec<u8>>, String> {
        let ids: Vec<String> = rows.iter().map(|it| it.id.clone()).collect();
        let query = format!("MATCH (n:{TABLE}) WHERE n.id IN $ids RETURN n.id, n.unit");
        let mut query = self.conn.prepare(&query).map_err(failed)?;
        let given = vec![("ids", super::strings(&ids))];
        let mut found = HashMap::new();
        for row in self.conn.execute(&mut query, given).map_err(failed)? {
            if let Ok([Value::String(id), Value::Blob(unit)]) =
                <[Value; 2]>::try_from(row.map_err(failed)?)
            {
                found.insert(id, unit);
            }
        }
        let units = ids.iter().map(|it| found.remove(it).unwrap_or_default());
        Ok(units.collect())
    }

    pub(crate) fn replace_java_doubts(&self, all: &BTreeMap<String, Doubt>) -> Result<(), String> {
        if !self.has_node_table(DOUBT_TABLE)? {
            return Ok(());
        }
        self.execute_query(&format!("MATCH (n:{DOUBT_TABLE}) DELETE n"))?;
        let cypher = format!(
            "UNWIND $rows AS row CREATE (:{DOUBT_TABLE} {{id: row.id, cause: row.cause, sites: row.sites}})"
        );
        let fields = [
            ("id", LogicalType::String),
            ("cause", LogicalType::String),
            ("sites", LogicalType::Int64),
        ];
        let ty = LogicalType::Struct {
            fields: fields.map(|(name, ty)| (name.to_owned(), ty)).into(),
        };
        let rows: Vec<Value> = all
            .iter()
            .map(|(id, doubt)| {
                let (cause, sites) = doubt.stored();
                Value::Struct(vec![
                    ("id".to_owned(), Value::String(id.clone())),
                    ("cause".to_owned(), Value::String(cause.to_owned())),
                    ("sites".to_owned(), Value::Int64(i64::from(sites))),
                ])
            })
            .collect();
        for chunk in rows.chunks(BULK_BATCH_SIZE) {
            self.run_prepared(&cypher, Value::List(ty.clone(), chunk.to_vec()))?;
        }
        Ok(())
    }

    /// The doubts on these nodes. None in a graph that an earlier release wrote.
    pub(crate) fn java_doubts(&self, ids: &[String]) -> Result<HashMap<String, Doubt>, String> {
        if ids.is_empty() || !self.has_node_table(DOUBT_TABLE)? {
            return Ok(HashMap::new());
        }
        if !self.has_java_pass()? {
            let of_java = ids.iter().filter(|it| crate::java_unit::is_source(it));
            return Ok(of_java.map(|it| (it.clone(), Doubt::Unread)).collect());
        }
        let query =
            format!("MATCH (n:{DOUBT_TABLE}) WHERE n.id IN $ids RETURN n.id, n.cause, n.sites");
        let rows = self.held_rows(&query, vec![("ids", super::strings(ids))])?;
        let read = |row: &Vec<String>| match row.as_slice() {
            [id, cause, sites] => Some((id.clone(), Doubt::read(cause, sites))),
            _ => None,
        };
        Ok(rows.iter().filter_map(read).collect())
    }
}

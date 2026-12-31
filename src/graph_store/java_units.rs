//! The table of what the Java type resolver reads: one row for each Java file (ADR-0067).
//!
//! The id starts with the file and `::`, as that of every node which a file owns, so that the purge of a changed file
//! removes the row with the symbols. The table is in no node-label list: its rows are facts, not code.
use super::{GraphStore, BULK_BATCH_SIZE};
use lbug::{LogicalType, Value};

pub(crate) const TABLE: &str = "JavaUnit";
pub(crate) const COLUMNS: &str = "id STRING, file STRING, unit BLOB";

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

    /// Every row, by file. None in a graph that an earlier release wrote.
    pub(crate) fn java_units(&self) -> Result<Vec<(String, Vec<u8>)>, String> {
        if !self.has_node_table(TABLE)? {
            return Ok(Vec::new());
        }
        let rows = self
            .conn
            .query(&format!("MATCH (n:{TABLE}) RETURN n.file, n.unit"))
            .map_err(|e| format!("java units: {e}"))?;
        let mut found = Vec::new();
        for row in rows {
            let row = row.map_err(|e| format!("java units: {e}"))?;
            if let Ok([Value::String(file), Value::Blob(unit)]) = <[Value; 2]>::try_from(row) {
                found.push((file, unit));
            }
        }
        found.sort_unstable();
        Ok(found)
    }
}

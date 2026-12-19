//! Coverage marker for the narrow TypeScript imported receiver resolver.

use std::collections::{BTreeSet, HashSet};

use super::{cfg_twins::MARKER_TABLE, cypher_str, GraphStore, BULK_BATCH_SIZE};
use lbug::{LogicalType, Value};

// The import resolver also requires a coverage witness for the current
// facts: v2 binds lexical identity (#624), v3 adds module evaluation (#623).
const TS_IMPORT_COVERAGE_ID: &str = "ts_import_coverage_v3";

impl GraphStore {
    pub(crate) fn require_ts_import_columns(&self) -> Result<(), String> {
        if self.node_column_exists("Method", "ts_import_target")?
            && self.node_column_exists("File", "ts_module_imports")?
        {
            Ok(())
        } else {
            Err("graph lacks TypeScript import receiver facts; full reindex required".to_owned())
        }
    }

    /// Persist proofs using the same typed batch and file-PK lookup as other graph writes.
    pub(crate) fn write_ts_module_imports(
        &self,
        rows: &[(String, Vec<String>)],
    ) -> Result<(), String> {
        let cypher =
            "UNWIND $rows AS row MATCH (f:File {id: row.id}) SET f.ts_module_imports = row.imports";
        let fields = [
            ("id", LogicalType::String),
            ("imports", LogicalType::String),
        ];
        let ty = LogicalType::Struct {
            fields: fields.map(|(name, ty)| (name.to_owned(), ty)).into(),
        };
        for chunk in rows.chunks(BULK_BATCH_SIZE) {
            let values = chunk
                .iter()
                .map(|(id, imports)| {
                    let imports =
                        serde_json::to_string(imports).map_err(|error| error.to_string())?;
                    Ok(Value::Struct(vec![
                        ("id".to_owned(), Value::String(id.clone())),
                        ("imports".to_owned(), Value::String(imports)),
                    ]))
                })
                .collect::<Result<Vec<_>, String>>()?;
            self.run_prepared(cypher, Value::List(ty.clone(), values))?;
        }
        Ok(())
    }

    pub(crate) fn set_ts_import_coverage(
        &self,
        unavailable_paths: Option<&BTreeSet<&str>>,
    ) -> Result<(), String> {
        // Even an otherwise complete walk can omit exact paths by policy
        // or permission. Keep those names alongside the scope witness.
        let encoded = match unavailable_paths {
            Some(paths) => serde_json::to_string(paths).map_err(|error| error.to_string())?,
            None => String::new(),
        };
        let value = cypher_str(&encoded);
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: '{TS_IMPORT_COVERAGE_ID}'}}) SET m.value = {value}"
        ))?;
        Ok(())
    }

    pub(crate) fn ts_import_unavailable_paths(&self) -> Option<HashSet<String>> {
        self.require_ts_import_columns().ok()?;
        let rows = self
            .execute_query(&format!(
                "MATCH (m:{MARKER_TABLE} {{id: '{TS_IMPORT_COVERAGE_ID}'}}) RETURN m.value"
            ))
            .ok()?
            .rows;
        let [row] = rows.as_slice() else {
            return None;
        };
        let [value] = row.as_slice() else {
            return None;
        };
        // Absent, invalid and the old boolean-only witness all fail closed.
        serde_json::from_str(value).ok()
    }
}

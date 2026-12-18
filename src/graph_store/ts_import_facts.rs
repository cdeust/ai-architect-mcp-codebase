//! Coverage marker for the narrow TypeScript imported receiver resolver.

use std::collections::{BTreeSet, HashSet};

use super::{cfg_twins::MARKER_TABLE, cypher_str, GraphStore};

// Also distinguish the witness read by resolve_graph directly, which does
// not run the full index's shared epoch guard (#624).
const TS_IMPORT_COVERAGE_ID: &str = "ts_import_coverage_v2";

impl GraphStore {
    pub(crate) fn require_ts_import_columns(&self) -> Result<(), String> {
        if self.node_column_exists("Method", "ts_import_target")? {
            Ok(())
        } else {
            Err("graph lacks TypeScript import receiver facts; full reindex required".to_owned())
        }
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

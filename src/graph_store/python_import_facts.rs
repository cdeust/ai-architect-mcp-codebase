//! Coverage marker for the narrow Python imported receiver resolver.

use std::collections::{BTreeMap, HashSet};

use super::{cfg_twins::MARKER_TABLE, cypher_str, GraphStore};

impl GraphStore {
    pub(crate) fn require_python_import_columns(&self) -> Result<(), String> {
        if self.node_column_exists("Method", "python_import_target")? {
            Ok(())
        } else {
            Err("graph lacks Python import receiver facts; full reindex required".to_owned())
        }
    }

    pub(crate) fn set_python_import_coverage(
        &self,
        pruned_paths: Option<&BTreeMap<String, String>>,
    ) -> Result<(), String> {
        // A complete walk can still omit specific paths by policy. Record
        // their exact relative names alongside the completeness witness.
        let encoded = match pruned_paths {
            Some(paths) => serde_json::to_string(&paths.keys().collect::<Vec<_>>())
                .map_err(|error| error.to_string())?,
            None => String::new(),
        };
        let value = cypher_str(&encoded);
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: 'python_import_coverage'}}) SET m.value = {value}"
        ))?;
        Ok(())
    }

    pub(crate) fn python_import_pruned_paths(&self) -> Option<HashSet<String>> {
        self.require_python_import_columns().ok()?;
        let rows = self
            .execute_query(&format!(
                "MATCH (m:{MARKER_TABLE} {{id: 'python_import_coverage'}}) RETURN m.value"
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

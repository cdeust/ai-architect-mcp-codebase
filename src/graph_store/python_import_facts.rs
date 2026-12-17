//! Coverage marker for the narrow Python imported receiver resolver.

use super::{cfg_twins::MARKER_TABLE, cypher_str, GraphStore};

impl GraphStore {
    pub(crate) fn require_python_import_columns(&self) -> Result<(), String> {
        if self.node_column_exists("Method", "python_import_target")? {
            Ok(())
        } else {
            Err("graph lacks Python import receiver facts; full reindex required".to_owned())
        }
    }

    pub(crate) fn set_python_import_coverage(&self, complete: bool) -> Result<(), String> {
        let value = cypher_str(if complete { "1" } else { "" });
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: 'python_import_coverage'}}) SET m.value = {value}"
        ))?;
        Ok(())
    }

    pub(crate) fn has_complete_python_import_facts(&self) -> bool {
        self.require_python_import_columns().is_ok()
            && self
                .execute_query(&format!(
                    "MATCH (m:{MARKER_TABLE} {{id: 'python_import_coverage'}}) RETURN m.value"
                ))
                .ok()
                .is_some_and(|r| r.rows.as_slice() == [vec!["1".to_owned()]])
    }
}

//! Coverage marker for the narrow Python imported receiver resolver.

use std::collections::{BTreeSet, HashSet};

use super::{cfg_twins::MARKER_TABLE, cypher_str, GraphStore};

const COLUMNS: [(&str, &str); 2] = [
    ("Method", "python_import_target"),
    ("File", "python_initializer"),
];

impl GraphStore {
    pub(crate) fn require_python_import_columns(&self) -> Result<(), String> {
        if self.node_columns_exist(&COLUMNS)? {
            Ok(())
        } else {
            Err("graph lacks Python import receiver facts; full reindex required".to_owned())
        }
    }

    pub(crate) fn set_python_initializer(&self, path: &str, inert: bool) -> Result<(), String> {
        let id = cypher_str(path);
        let value = cypher_str(if inert { "inert-v1" } else { "" });
        self.execute_query(&format!(
            "MATCH (f:File) WHERE f.id = {id} SET f.python_initializer = {value}"
        ))?;
        Ok(())
    }

    pub(crate) fn inert_python_initializers(&self) -> Result<HashSet<String>, String> {
        let rows = self
            .execute_query("MATCH (f:File) WHERE f.python_initializer = 'inert-v1' RETURN f.path")?
            .rows;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let [path]: [String; 1] = row.try_into().ok()?;
                Some(path)
            })
            .collect())
    }

    pub(crate) fn set_python_import_coverage(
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
            "MERGE (m:{MARKER_TABLE} {{id: 'python_import_coverage'}}) SET m.value = {value}"
        ))?;
        Ok(())
    }

    pub(crate) fn python_import_unavailable_paths(
        &self,
    ) -> Result<Option<HashSet<String>>, String> {
        if !self.node_columns_exist(&COLUMNS)? {
            return Ok(None);
        }
        let witness = self.marker_value("python_import_coverage")?;
        // Absent, invalid and the old boolean-only witness all fail closed.
        Ok(witness.and_then(|value| serde_json::from_str(&value).ok()))
    }
}

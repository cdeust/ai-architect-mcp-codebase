// The marker attests to the parser generation and to the absence of a Java
// extraction gap in the current index. Older graphs are still readable, but
// a full reparse is needed before their unchanged files can supply evidence.
use super::cfg_twins::MARKER_TABLE;
use super::GraphStore;

impl GraphStore {
    pub(crate) fn require_java_fact_columns(&self) -> Result<(), String> {
        for label in ["Struct", "Trait", "Enum"] {
            if !self.node_column_exists(label, "java_owner")? {
                return Err("graph lacks Java owner facts; full reindex required".to_owned());
            }
        }
        if !self.node_column_exists("Method", "java_static")? {
            return Err("graph lacks Java static facts; full reindex required".to_owned());
        }
        Ok(())
    }

    pub(crate) fn set_java_fact_form(&self, current: bool) -> Result<(), String> {
        let version = if current { "1" } else { "" };
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: 'java_fact_form'}}) SET m.value = {}",
            super::cypher_str(version)
        ))?;
        Ok(())
    }

    pub(crate) fn require_java_fact_form(&self) -> Result<(), String> {
        self.require_java_fact_columns()?;
        if self.java_fact_marker("java_fact_form") {
            Ok(())
        } else {
            Err("graph lacks the current Java fact form; full reindex required".to_owned())
        }
    }

    fn java_fact_marker(&self, key: &str) -> bool {
        self.execute_query(&format!(
            "MATCH (m:{MARKER_TABLE} {{id: {}}}) RETURN m.value",
            super::cypher_str(key)
        ))
        .ok()
        .and_then(|q| q.rows.into_iter().next())
        .is_some_and(|r| r.first().is_some_and(|v| v == "1"))
    }

    pub(crate) fn set_java_fact_coverage(&self, complete: bool) -> Result<(), String> {
        let value = if complete { "1" } else { "" };
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: 'java_fact_coverage'}}) SET m.value = {}",
            super::cypher_str(value)
        ))?;
        Ok(())
    }

    pub(crate) fn has_complete_java_facts(&self) -> bool {
        self.require_java_fact_form().is_ok() && self.java_fact_marker("java_fact_coverage")
    }
}

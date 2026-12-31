// The marker attests to the parser generation and to the absence of a Java
// extraction gap in the current index. Older graphs are still readable, but
// a full reparse is needed before their unchanged files can supply evidence.
use super::cfg_twins::MARKER_TABLE;
use super::GraphStore;

const OWNER_COLUMNS: [(&str, &str); 3] = [
    ("Struct", "java_owner"),
    ("Trait", "java_owner"),
    ("Enum", "java_owner"),
];
const STATIC_COLUMN: [(&str, &str); 1] = [("Method", "java_static")];

/// The form of the facts that a pass writes. "2": with the table `JavaUnit` (ADR-0067), which an older graph lacks for
/// the files that an update would not read again.
const FORM: &str = "2";

impl GraphStore {
    pub(crate) fn require_java_fact_columns(&self) -> Result<(), String> {
        if !self.node_columns_exist(&OWNER_COLUMNS)? {
            return Err("graph lacks Java owner facts; full reindex required".to_owned());
        }
        if !self.node_columns_exist(&STATIC_COLUMN)? {
            return Err("graph lacks Java static facts; full reindex required".to_owned());
        }
        Ok(())
    }

    pub(crate) fn set_java_fact_form(&self, current: bool) -> Result<(), String> {
        let version = if current { FORM } else { "" };
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: 'java_fact_form'}}) SET m.value = {}",
            super::cypher_str(version)
        ))?;
        Ok(())
    }

    pub(crate) fn require_java_fact_form(&self) -> Result<(), String> {
        self.require_java_fact_columns()?;
        if self.has_java_fact_form()? {
            Ok(())
        } else {
            Err("graph lacks the current Java fact form; full reindex required".to_owned())
        }
    }

    fn has_java_fact_form(&self) -> Result<bool, String> {
        Ok(self
            .marker_value("java_fact_form")?
            .is_some_and(|it| it == FORM))
    }

    fn java_fact_marker(&self, key: &str) -> Result<bool, String> {
        Ok(self.marker_value(key)?.is_some_and(|value| value == "1"))
    }

    pub(crate) fn set_java_fact_coverage(&self, complete: bool) -> Result<(), String> {
        let value = if complete { "1" } else { "" };
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: 'java_fact_coverage'}}) SET m.value = {}",
            super::cypher_str(value)
        ))?;
        Ok(())
    }

    pub(crate) fn has_complete_java_facts(&self) -> Result<bool, String> {
        Ok(self.node_columns_exist(&OWNER_COLUMNS)?
            && self.node_columns_exist(&STATIC_COLUMN)?
            && self.has_java_fact_form()?
            && self.java_fact_marker("java_fact_coverage")?)
    }
}

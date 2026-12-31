// The marker attests to the parser generation that wrote the Java facts of the
// graph. Older graphs are still readable, but a full reparse is needed before
// their unchanged files can supply evidence.
use super::cfg_twins::MARKER_TABLE;
use super::GraphStore;

const OWNER_COLUMNS: [(&str, &str); 3] = [
    ("Struct", "java_owner"),
    ("Trait", "java_owner"),
    ("Enum", "java_owner"),
];

/// The form of the facts that a pass writes. "2": with the table `JavaUnit` (ADR-0067), which an older graph lacks for
/// the files that an update would not read again.
const FORM: &str = "2";

impl GraphStore {
    pub(crate) fn require_java_owner_columns(&self) -> Result<(), String> {
        if self.node_columns_exist(&OWNER_COLUMNS)? {
            Ok(())
        } else {
            Err("graph lacks Java owner facts; full reindex required".to_owned())
        }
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
        self.require_java_owner_columns()?;
        if self.has_java_fact_form()? {
            Ok(())
        } else {
            Err("graph lacks the current Java fact form; full reindex required".to_owned())
        }
    }

    pub(super) fn has_java_fact_form(&self) -> Result<bool, String> {
        Ok(self
            .marker_value("java_fact_form")?
            .is_some_and(|it| it == FORM))
    }
}

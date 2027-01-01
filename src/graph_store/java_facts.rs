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

/// The marker of a whole pass of the Java resolver over the rows of the graph as they are.
const PASS_ID: &str = "java_resolver_pass";

impl GraphStore {
    pub(crate) fn require_java_owner_columns(&self) -> Result<(), String> {
        if self.node_columns_exist(&OWNER_COLUMNS)? {
            Ok(())
        } else {
            Err("graph lacks Java owner facts; full reindex required".to_owned())
        }
    }

    /// A new index starts without the pass of the resolver, which comes after it.
    pub(crate) fn set_java_fact_form(&self, current: bool) -> Result<(), String> {
        self.set_java_marker("java_fact_form", current)?;
        self.set_java_pass(false)
    }

    /// Whether every row was read, every call of Java resolved, and every doubt written. An update that changes a file
    /// takes it back. A graph from before the table of markers keeps none, and so attests nothing.
    pub(crate) fn set_java_pass(&self, complete: bool) -> Result<(), String> {
        if !self.has_node_table(MARKER_TABLE)? {
            return Ok(());
        }
        self.set_java_marker(PASS_ID, complete)
    }

    /// Whether the doubts of the graph are those of its rows. False for a graph that an earlier release wrote.
    pub(crate) fn has_java_pass(&self) -> Result<bool, String> {
        let pass = self.marker_value(PASS_ID)?;
        Ok(pass.is_some_and(|it| it == FORM) && self.has_java_fact_form()?)
    }

    fn set_java_marker(&self, id: &str, current: bool) -> Result<(), String> {
        let version = if current { FORM } else { "" };
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: {}}}) SET m.value = {}",
            super::cypher_str(id),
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

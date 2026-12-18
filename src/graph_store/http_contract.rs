use super::GraphStore;

impl GraphStore {
    /// An older graph never indexed the source-level contract facts. Adding
    /// empty columns would make "not indexed" look like "no contract seen."
    pub(crate) fn require_http_contract_columns(&self) -> Result<(), String> {
        if self.node_column_exists("CallSite", "http_contract_key")?
            && self.node_column_exists("Method", "http_contract_key")?
        {
            Ok(())
        } else {
            Err("graph lacks HTTP contract facts; full reindex required".to_owned())
        }
    }
}

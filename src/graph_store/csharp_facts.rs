//! What a graph must hold to answer for C# (ADR-0069).

use serde::{Deserialize, Serialize};

use super::cfg_twins::MARKER_TABLE;
use super::{cypher_str, GraphStore};

const SIGNATURE_COLUMNS: [(&str, &str); 4] = [
    ("Method", "signature"),
    ("Struct", "signature"),
    ("Trait", "signature"),
    ("Enum", "signature"),
];

const PROJECTS_MARKER_ID: &str = "csharp_projects";

/// What a `.csproj` file says of the code of its directory. Paths are relative to the codebase, with forward slashes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProjectFacts {
    pub(crate) path: String,
    /// The project files it refers to.
    pub(crate) references: Vec<String>,
    /// The namespaces that all its files use.
    pub(crate) usings: Vec<String>,
    /// False when it takes code or references that its text does not tell.
    pub(crate) is_whole: bool,
}

impl GraphStore {
    /// Refuses a graph written before the `signature` columns: an empty one would
    /// read as a member without parameters.
    pub(crate) fn require_signature_columns(&self) -> Result<(), String> {
        if self.node_columns_exist(&SIGNATURE_COLUMNS)? {
            Ok(())
        } else {
            Err("graph lacks declared signatures; full reindex required".to_owned())
        }
    }

    /// Records the project files of this pass, in place of those of the previous one.
    pub(crate) fn write_csharp_projects(&self, projects: &[ProjectFacts]) -> Result<(), String> {
        let json = serde_json::to_string(projects).map_err(|e| e.to_string())?;
        self.execute_query(&format!(
            "MERGE (m:{MARKER_TABLE} {{id: '{PROJECTS_MARKER_ID}'}}) SET m.value = {}",
            cypher_str(&json)
        ))?;
        Ok(())
    }

    /// The project files of the latest pass; none for a graph that holds no such record.
    pub(crate) fn csharp_projects(&self) -> Result<Vec<ProjectFacts>, String> {
        match self.marker_value(PROJECTS_MARKER_ID)? {
            Some(json) if !json.is_empty() => {
                serde_json::from_str(&json).map_err(|e| e.to_string())
            }
            _ => Ok(Vec::new()),
        }
    }
}

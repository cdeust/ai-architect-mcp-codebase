//! Storage keys, not OS paths: all graph and manifest writers use a single
//! separator convention. Do not treat a Unix filename's literal backslash
//! as a separator: that would alias a different path in the same tree.
use crate::graph_store::{cypher_str, GraphStore};
use std::path::{Path, PathBuf};

pub(super) fn relative_path(root: &Path, file: &Path) -> PathBuf {
    file.strip_prefix(root).unwrap_or(file).to_path_buf()
}

pub(super) fn repo_key(root: &Path, file: &Path) -> String {
    file_key(file.strip_prefix(root).unwrap_or(file))
}

pub(super) fn file_key(relative: &Path) -> String {
    normalize_host_key(&relative.to_string_lossy(), cfg!(windows))
}

fn normalize_host_key(path: &str, windows: bool) -> String {
    if windows {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

// The manifest was already POSIX on Windows, so a valid prior manifest cannot
// distinguish new graphs from legacy graphs with native-separator rows (or a
// mixture after refresh). Stamp the graph, never the manifest. The ordinary
// full-index setup clears all GraphMarker rows before parsing; no old graph
// can acquire this marker before its keys are verified.
// Form 1 was emitted by a development candidate that could stamp a legacy
// graph after probing File/Directory only. It never proves a full rebuild.
const PATH_FORM: &str = "2";

pub(super) fn write_marker(store: &GraphStore) -> Result<(), String> {
    store
        .execute_query(&format!(
            "MERGE (m:GraphMarker {{id: 'repo_path_form'}}) SET m.value = {}",
            cypher_str(PATH_FORM)
        ))
        .map(|_| ())
}

/// Only a full index can prove the origin of every File, symbol and CallSite.
/// An old graph can retain legacy symbol IDs even when its File IDs currently
/// look canonical; no scan of selected labels can attest the full graph.
pub(crate) fn require_path_identity(store: &GraphStore) -> Result<(), String> {
    if store.has_node_table("GraphMarker")?
        && store
            .execute_query(&format!(
                "MATCH (m:GraphMarker {{id: 'repo_path_form', value: {}}}) RETURN m.id",
                cypher_str(PATH_FORM)
            ))?
            .rows
            .len()
            == 1
    {
        Ok(())
    } else {
        Err("graph lacks canonical repo-relative path identities; full reindex required (index_codebase with full: true)".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_windows_keys_match_git_ids_without_aliasing_unix_file_names() {
        let nested = r"src\main\App.java";
        assert_eq!(normalize_host_key(nested, true), "src/main/App.java");
        assert_eq!(
            normalize_host_key("src/main/App.java", true),
            "src/main/App.java"
        );
        assert_eq!(normalize_host_key(nested, false), nested);
        assert_eq!(
            repo_key(
                Path::new("root"),
                &Path::new("root").join("src").join("App.java")
            ),
            "src/App.java"
        );
    }
}

//! The id of a file under the root, and the file that a relative reference names.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::indexer::path_identity;

/// Repo-relative, forward-slash File id for a path under `root`.
pub(super) fn rel_id(root: &Path, file: &Path) -> String {
    path_identity::repo_key(root, file)
}

pub(super) fn basename(rel: &str) -> String {
    rel.rsplit('/').next().unwrap_or(rel).to_string()
}

pub(super) fn parent_dir(rel: &str) -> Option<String> {
    rel.rsplit_once('/').map(|(dir, _)| dir.to_string())
}

/// Resolves a relative reference `spec` (from the directory of `from_rel`) to an
/// indexed File id. Tries the file directly, then as an overlay directory
/// (`<spec>/kustomization.yaml|yml`). Returns the matched File id or None.
pub(super) fn resolve_path(
    from_rel: &str,
    spec: &str,
    file_ids: &HashSet<String>,
) -> Option<String> {
    let from_dir = Path::new(from_rel)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let joined = normalize(&from_dir.join(spec));
    let base = path_identity::file_key(&joined);
    if base.is_empty() {
        return None;
    }
    if file_ids.contains(&base) {
        return Some(base);
    }
    for suffix in [
        "/kustomization.yaml",
        "/kustomization.yml",
        "/kustomization",
    ] {
        let candidate = format!("{base}{suffix}");
        if file_ids.contains(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Lexically normalizes a path (resolves `.`/`..`) without touching the disk.
fn normalize(p: &Path) -> PathBuf {
    let mut out: Vec<std::ffi::OsString> = Vec::new();
    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(s) => out.push(s.to_os_string()),
            _ => {}
        }
    }
    let mut pb = PathBuf::new();
    for s in out {
        pb.push(s);
    }
    pb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_base_paths() {
        let ids: HashSet<String> = [
            "k8s/overlays/prod/kustomization.yaml",
            "k8s/base/kustomization.yaml",
            "k8s/base/deployment.yaml",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        // File reference from the overlay to a sibling file.
        assert_eq!(
            resolve_path(
                "k8s/overlays/prod/kustomization.yaml",
                "../../base/deployment.yaml",
                &ids
            ),
            Some("k8s/base/deployment.yaml".to_string())
        );
        // Base DIRECTORY reference resolves to its kustomization.yaml.
        assert_eq!(
            resolve_path("k8s/overlays/prod/kustomization.yaml", "../../base", &ids),
            Some("k8s/base/kustomization.yaml".to_string())
        );
        assert_eq!(
            resolve_path(
                "k8s/overlays/prod/kustomization.yaml",
                "./missing.yaml",
                &ids
            ),
            None
        );
    }
}

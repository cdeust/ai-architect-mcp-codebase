//! Safe allowlisted tar extraction for committed `.zst` graph artifacts
//! (`SEC-CB-005`).
//!
//! Replaces raw `tar::Archive::unpack(dest_parent)`, which allowed an
//! untrusted repository's committed `graph.zst` to:
//! 1. overwrite arbitrary sibling files in `output_dir` (e.g. `meta.json`,
//!    `search_index/vector_index.bin`, `wiki_skeleton.json`),
//! 2. plant symlinks or hardlinks pointing outside `output_dir`,
//! 3. exhaust up to 64 GiB of disk with a tiny zstd bomb.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

/// The operator's bound on what one committed artifact may expand to, in bytes.
/// An artifact comes from the repository, so from whoever wrote it, and a few
/// kilobytes of zstd can expand to a full disk.
pub(super) const MAX_BYTES_ENV: &str = "AP_ARTIFACT_MAX_BYTES";

/// The bound when the operator sets none (4 GiB). source: 50 times the largest
/// graph measured for `docs/configuration.md` without its dependencies; past
/// it the import is refused by name and the index is built from the sources.
const DEFAULT_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// What part of the bound one sidecar may take: 1/64, 64 MiB when the operator
/// sets none. A read tool holds a sidecar whole in memory, and never the graph.
/// source: measured for ADR-0061 on the indexes of architect-os, a 3,000-constant
/// tree and a one-file tree, where the larger sidecar is 1/163 of the graph at most.
const SIDECAR_SHARE: u64 = 64;

/// What an archive may hold.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    /// Bytes of all its files, once expanded.
    pub(super) bytes: u64,
    /// Entries. source: a graph is one file or a few, with two sidecars, however large the repository.
    pub(super) entries: usize,
}

impl Bounds {
    /// `raw` is the value of `MAX_BYTES_ENV`, when it is set.
    pub(super) fn new(raw: Option<&str>) -> Result<Self, String> {
        let bytes = match raw {
            None => DEFAULT_MAX_BYTES,
            Some(raw) => raw.parse().map_err(|e| {
                format!("artifact import: {MAX_BYTES_ENV}={raw:?} is not a byte count: {e}")
            })?,
        };
        Ok(Self {
            bytes,
            entries: 4_096,
        })
    }

    pub(super) fn of_operator() -> Result<Self, String> {
        Self::new(std::env::var(MAX_BYTES_ENV).ok().as_deref())
    }

    /// The tar stream of such an archive: a header block and a padding block for each entry. It bounds what the
    /// tar reader itself keeps in memory, a long entry name for example.
    pub(super) fn stream(&self) -> u64 {
        // source: POSIX.1-1988 ustar, blocks of 512 bytes.
        const BLOCKS_OF_AN_ENTRY: u64 = 2 * 512;
        self.bytes
            .saturating_add(self.entries as u64 * BLOCKS_OF_AN_ENTRY)
    }

    fn of_entry(&self, is_sidecar: bool) -> u64 {
        if is_sidecar {
            self.bytes / SIDECAR_SHARE
        } else {
            self.bytes
        }
    }
}

/// Extracts only allowlisted regular files and directories (`<graph_name>`,
/// `<graph_name>/...`, `file_manifest.json`, `index_coverage.json`) into a
/// private staging directory under `dest_parent`, then moves them into place.
pub(super) fn extract_allowlisted<R: Read>(
    archive: &mut tar::Archive<R>,
    dest_parent: &Path,
    graph_name: &str,
    allowed_sidecars: &[&str],
    bounds: Bounds,
) -> Result<(), String> {
    let stage = dest_parent.join(format!(
        ".artifact-import.tmp.{}.{}",
        std::process::id(),
        crate::atomic_file::random_suffix(8)
    ));
    crate::runtime_policy::check_write_allowed(&stage)?;
    fs::create_dir(&stage).map_err(|e| format!("artifact import: create staging dir: {e}"))?;

    let result = extract_into_stage(archive, &stage, graph_name, allowed_sidecars, bounds)
        .and_then(|()| commit_stage(&stage, dest_parent, graph_name, allowed_sidecars));

    let _ = fs::remove_dir_all(&stage);
    result
}

fn extract_into_stage<R: Read>(
    archive: &mut tar::Archive<R>,
    stage: &Path,
    graph_name: &str,
    allowed_sidecars: &[&str],
    bounds: Bounds,
) -> Result<(), String> {
    let entries = archive
        .entries()
        .map_err(|e| format!("artifact import: read tar entries: {e}"))?;
    let mut count: usize = 0;
    let mut total_bytes: u64 = 0;

    for entry_res in entries {
        count += 1;
        if count > bounds.entries {
            return Err(format!(
                "artifact import: more than {} entries, where a graph has a few files",
                bounds.entries
            ));
        }
        let mut entry = entry_res.map_err(|e| format!("artifact import: corrupt entry: {e}"))?;
        let etype = entry.header().entry_type();
        if !matches!(etype, tar::EntryType::Regular | tar::EntryType::Directory) {
            return Err(format!(
                "artifact import: refusing forbidden entry type {:?} (only regular files and directories are allowed)",
                etype
            ));
        }
        let rel = entry
            .path()
            .map_err(|e| format!("artifact import: invalid entry path: {e}"))?
            .into_owned();
        let clean_rel = validate_entry_path(&rel, etype, graph_name, allowed_sidecars)?;
        let dest = stage.join(&clean_rel);

        if etype == tar::EntryType::Directory {
            fs::create_dir_all(&dest)
                .map_err(|e| format!("artifact import: mkdir {}: {e}", clean_rel.display()))?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "artifact import: mkdir parent for {}: {e}",
                        clean_rel.display()
                    )
                })?;
            }
            let is_sidecar = !clean_rel.starts_with(graph_name);
            let remaining = bounds.of_entry(is_sidecar).min(bounds.bytes - total_bytes);
            let copied = copy_regular_capped(&mut entry, &dest, remaining)?;
            total_bytes += copied;
        }
    }
    Ok(())
}

fn validate_entry_path(
    rel: &Path,
    etype: tar::EntryType,
    graph_name: &str,
    allowed_sidecars: &[&str],
) -> Result<PathBuf, String> {
    let mut clean = PathBuf::new();
    let mut segments: Vec<&str> = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::CurDir => continue,
            Component::Normal(s) => {
                let s_str = s
                    .to_str()
                    .ok_or_else(|| "artifact import: non-UTF-8 entry path".to_string())?;
                segments.push(s_str);
                clean.push(s_str);
            }
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => {
                return Err(format!(
                    "artifact import: refusing non-relative entry path {:?}",
                    rel
                ));
            }
        }
    }
    let Some(&first) = segments.first() else {
        return Err("artifact import: empty entry path".to_string());
    };
    if first == graph_name {
        return Ok(clean);
    }
    if segments.len() == 1 && allowed_sidecars.contains(&first) {
        if etype != tar::EntryType::Regular {
            return Err(format!(
                "artifact import: sidecar entry '{first}' must be a regular file"
            ));
        }
        return Ok(clean);
    }
    Err(format!(
        "artifact import: refusing unallowlisted entry path {:?} (allowed: '{}' and {:?})",
        rel, graph_name, allowed_sidecars
    ))
}

fn copy_regular_capped<R: Read>(
    entry: &mut tar::Entry<'_, R>,
    dest: &Path,
    remaining: u64,
) -> Result<u64, String> {
    let mut file = create_exclusive_file(dest)?;
    let mut limited = entry.take(remaining.saturating_add(1));
    let copied = io::copy(&mut limited, &mut file)
        .map_err(|e| format!("artifact import: extract {}: {e}", dest.display()))?;
    if copied > remaining {
        return Err(format!(
            "artifact import: {} expands past the byte bound ({remaining} left); {MAX_BYTES_ENV} sets it",
            dest.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    Ok(copied)
}

fn create_exclusive_file(dest: &Path) -> Result<File, String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(dest)
        .map_err(|e| format!("artifact import: create {}: {e}", dest.display()))
}

fn commit_stage(
    stage: &Path,
    dest_parent: &Path,
    graph_name: &str,
    allowed_sidecars: &[&str],
) -> Result<(), String> {
    let staged_graph = stage.join(graph_name);
    if fs::symlink_metadata(&staged_graph).is_err() {
        return Err(format!(
            "artifact import: archive did not produce expected graph '{}'",
            graph_name
        ));
    }
    let final_graph = dest_parent.join(graph_name);
    crate::runtime_policy::check_write_allowed(&final_graph)?;
    remove_existing_path(&final_graph, "graph")?;
    fs::rename(&staged_graph, &final_graph)
        .map_err(|e| format!("artifact import: commit graph: {e}"))?;

    for sidecar in allowed_sidecars {
        let staged_sidecar = stage.join(sidecar);
        if fs::symlink_metadata(&staged_sidecar).is_ok() {
            let final_sidecar = dest_parent.join(sidecar);
            crate::runtime_policy::check_write_allowed(&final_sidecar)?;
            remove_existing_path(&final_sidecar, sidecar)?;
            fs::rename(&staged_sidecar, &final_sidecar)
                .map_err(|e| format!("artifact import: commit sidecar {sidecar}: {e}"))?;
        }
    }
    Ok(())
}

/// Removes an existing file, directory, or symlink at `path` without following
/// symlinks. Required on Windows where `fs::rename` does not overwrite an
/// existing destination, and safer than blind `remove_dir_all` everywhere.
fn remove_existing_path(path: &Path, label: &str) -> Result<(), String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("artifact import: stat existing {label}: {e}")),
    };
    let res = if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    res.map_err(|e| format!("artifact import: replace existing {label}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDECAR: &str = "file_manifest.json";

    /// Imports an archive holding a graph and a manifest of these sizes.
    fn import(graph: usize, sidecar: usize, max_bytes: u64) -> Result<(), String> {
        let mut tar = tar::Builder::new(Vec::new());
        for (name, size) in [("graph", graph), (SIDECAR, sidecar)] {
            let mut header = tar::Header::new_gnu();
            header.set_size(size as u64);
            header.set_mode(0o600);
            let bytes = vec![b'x'; size];
            tar.append_data(&mut header, name, &bytes[..]).unwrap();
        }
        let bytes = tar.into_inner().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let bounds = Bounds::new(Some(&max_bytes.to_string())).unwrap();
        let mut archive = tar::Archive::new(&bytes[..]);
        extract_allowlisted(&mut archive, dir.path(), "graph", &[SIDECAR], bounds)?;
        assert_eq!(fs::read(dir.path().join("graph")).unwrap().len(), graph);
        Ok(())
    }

    #[test]
    fn an_archive_past_the_bound_is_refused_by_name_and_the_operator_can_raise_it() {
        assert_eq!(import(6_300, 100, 6_400), Ok(()));
        let past = [
            (6_401, 0, "graph"),
            (6_301, 100, SIDECAR),
            (10, 101, SIDECAR),
        ];
        for (graph, sidecar, file) in past {
            let refused = import(graph, sidecar, 6_400).unwrap_err();
            assert!(
                refused.contains(&format!("{file} expands past")),
                "{refused}"
            );
            assert!(refused.contains(MAX_BYTES_ENV), "{refused}");
            assert_eq!(import(graph, sidecar, 64_000), Ok(()));
        }
    }

    #[test]
    fn a_bound_that_is_no_number_is_refused_rather_than_replaced() {
        let refused = Bounds::new(Some("4GiB")).unwrap_err();
        assert!(
            refused.contains("AP_ARTIFACT_MAX_BYTES=\"4GiB\""),
            "{refused}"
        );
    }
}

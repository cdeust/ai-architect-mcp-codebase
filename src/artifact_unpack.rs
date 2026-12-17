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

/// Hard ceiling on total decompressed bytes extracted from an artifact (4 GiB).
pub(super) const MAX_ARCHIVE_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Hard ceiling on tar entry count inside a single graph artifact.
pub(super) const MAX_ARCHIVE_ENTRIES: usize = 4_096;

/// Extracts only allowlisted regular files and directories (`<graph_name>`,
/// `<graph_name>/...`, `file_manifest.json`, `index_coverage.json`) into a
/// private staging directory under `dest_parent`, then moves them into place.
pub(super) fn extract_allowlisted<R: Read>(
    archive: &mut tar::Archive<R>,
    dest_parent: &Path,
    graph_name: &str,
    allowed_sidecars: &[&str],
) -> Result<(), String> {
    extract_allowlisted_with_caps(
        archive,
        dest_parent,
        graph_name,
        allowed_sidecars,
        MAX_ARCHIVE_BYTES,
        MAX_ARCHIVE_ENTRIES,
    )
}

pub(super) fn extract_allowlisted_with_caps<R: Read>(
    archive: &mut tar::Archive<R>,
    dest_parent: &Path,
    graph_name: &str,
    allowed_sidecars: &[&str],
    max_bytes: u64,
    max_entries: usize,
) -> Result<(), String> {
    let stage = dest_parent.join(format!(
        ".artifact-import.tmp.{}.{}",
        std::process::id(),
        crate::atomic_file::random_suffix(8)
    ));
    crate::runtime_policy::check_write_allowed(&stage)?;
    fs::create_dir(&stage).map_err(|e| format!("artifact import: create staging dir: {e}"))?;

    let result = extract_into_stage(
        archive,
        &stage,
        graph_name,
        allowed_sidecars,
        max_bytes,
        max_entries,
    )
    .and_then(|()| commit_stage(&stage, dest_parent, graph_name, allowed_sidecars));

    let _ = fs::remove_dir_all(&stage);
    result
}

fn extract_into_stage<R: Read>(
    archive: &mut tar::Archive<R>,
    stage: &Path,
    graph_name: &str,
    allowed_sidecars: &[&str],
    max_bytes: u64,
    max_entries: usize,
) -> Result<(), String> {
    let entries = archive
        .entries()
        .map_err(|e| format!("artifact import: read tar entries: {e}"))?;
    let mut count: usize = 0;
    let mut total_bytes: u64 = 0;

    for entry_res in entries {
        count += 1;
        if count > max_entries {
            return Err(format!(
                "artifact import: archive exceeds maximum entry count ({max_entries})"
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
            let remaining = max_bytes.saturating_sub(total_bytes);
            let copied = copy_regular_capped(&mut entry, &dest, remaining)?;
            total_bytes = total_bytes.saturating_add(copied);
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
        return Err("artifact import: archive exceeded decompressed byte ceiling".to_string());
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

//! The manifest that came with an imported graph.
//!
//! An artifact is a file of the repository, so its manifest was written by whoever committed it, and a few kilobytes
//! of zstd can expand to a document that fills the memory. A size of its own would be a guess: too small, it refuses
//! the manifest of a large repository. Something says what it can hold, though: the graph it accompanies. Every
//! walked file has a `File` node, a skipped one too, so a name that the graph does not hold contradicts it. Each
//! name is checked as it is read, so the number of entries is bounded by the graph (ADR-0061). The texts inside an
//! entry are not: the bytes that the unpacking of an artifact lets through bound them (`artifact`, 64 MiB unless
//! `AP_ARTIFACT_MAX_BYTES` says more).
//!
//! A manifest that this server wrote is read by [`manifest::load`], whatever its size. [`adopt`] is the only way from
//! one to the other.

use super::manifest::{self, FileManifest, FileState, MANIFEST_FILE, MANIFEST_SCHEMA_VERSION};
use crate::graph_store::GraphStore;
use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, Visitor};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::Path;

/// Checks the manifest at `path` against `store`, the graph it came with, and writes it again as one of this server.
/// The artifact of an index without a manifest has none, and that is no error.
///
/// The scope is left out. It says "this graph was built here with these settings", and the graph was built by
/// whoever exported it, so a later `analyze_codebase` must not reuse it (reviews of #478). The states of the files
/// stay: `index_codebase` fills from them.
pub fn adopt(store: &GraphStore, path: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(());
    }
    let files = store.execute_query("MATCH (f:File) RETURN f.id")?.rows;
    let files: HashSet<String> = files.into_iter().flatten().collect();
    let imported = read(path, &files);
    let imported = imported.map_err(|e| format!("artifact import: {MANIFEST_FILE}: {e}"))?;
    manifest::save(path, &imported)
}

fn read(path: &Path, files: &HashSet<String>) -> Result<FileManifest, String> {
    let (file, _) = manifest::open_regular(path).ok_or("not a regular file")?;
    let mut json = serde_json::Deserializer::from_reader(std::io::BufReader::new(file));
    let read = Manifest { files }.deserialize(&mut json);
    let read = read.and_then(|read| json.end().map(|()| read));
    let read = read.map_err(|e| e.to_string())?;
    if read.schema_version > MANIFEST_SCHEMA_VERSION {
        return Err(format!(
            "schema {} is newer than this server",
            read.schema_version
        ));
    }
    Ok(read)
}

struct Manifest<'a> {
    files: &'a HashSet<String>,
}

impl<'de> DeserializeSeed<'de> for Manifest<'_> {
    type Value = FileManifest;
    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<FileManifest, D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Manifest<'_> {
    type Value = FileManifest;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a file manifest")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<FileManifest, A::Error> {
        let (mut version, mut files) = (None, None);
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "schema_version" => version = Some(map.next_value()?),
                "files" => files = Some(map.next_value_seed(Files { graph: self.files })?),
                _ => drop(map.next_value::<IgnoredAny>()?),
            }
        }
        Ok(FileManifest {
            schema_version: version.ok_or_else(|| A::Error::missing_field("schema_version"))?,
            files: files.ok_or_else(|| A::Error::missing_field("files"))?,
            scope: None,
        })
    }
}

struct Files<'a> {
    graph: &'a HashSet<String>,
}

impl<'de> DeserializeSeed<'de> for Files<'_> {
    type Value = BTreeMap<String, FileState>;
    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Self::Value, D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Files<'_> {
    type Value = BTreeMap<String, FileState>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the state of each file")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut states = BTreeMap::new();
        while let Some(name) = map.next_key::<String>()? {
            if !self.graph.contains(&name) {
                let why = format!("{name:?} is not a file of the graph it came with");
                return Err(A::Error::custom(why));
            }
            states.insert(name, map.next_value()?);
        }
        Ok(states)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: usize) -> HashSet<String> {
        (0..n).map(|i| format!("src/dir/file_{i}.rs")).collect()
    }

    fn manifest_of(files: &HashSet<String>) -> FileManifest {
        let mut manifest = FileManifest::new();
        manifest.scope = Some(crate::indexer::IndexOptions::default().scope());
        for name in files {
            let state = FileState {
                mtime_ns: 1,
                size: 2,
                content_hash: manifest::hash_bytes(name.as_bytes()),
            };
            manifest.files.insert(name.clone(), state);
        }
        manifest
    }

    #[test]
    fn a_large_manifest_that_agrees_with_its_graph_is_kept_whole_without_its_scope() {
        let (dir, files) = (tempfile::tempdir().unwrap(), names(100_000));
        let (path, written) = (dir.path().join(MANIFEST_FILE), manifest_of(&files));
        manifest::save(&path, &written).unwrap();
        let read = read(&path, &files).expect("legitimate");
        assert_eq!(read.files, written.files);
        assert!(read.scope.is_none());
    }

    #[test]
    fn a_name_that_the_graph_does_not_hold_ends_the_reading_there() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MANIFEST_FILE);
        // Ends in the middle of the second name: only a reader that stops at the first one can say what is wrong.
        let state = r#"{"mtime_ns":1,"size":2,"content_hash":""}"#;
        let text = format!(r#"{{"schema_version":1,"files":{{"made/up.rs":{state},"mo"#);
        std::fs::write(&path, text).unwrap();
        let refused = read(&path, &names(3)).unwrap_err();
        let why = r#""made/up.rs" is not a file of the graph it came with"#;
        assert!(refused.starts_with(why), "{refused}");
    }

    #[test]
    fn what_is_not_a_manifest_of_this_server_is_refused_by_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MANIFEST_FILE);
        let cases = [
            ("not json", "expected"),
            (r#"{"schema_version":1}"#, "missing field `files`"),
            (r#"{"files":{}}"#, "missing field `schema_version`"),
            (r#"{"schema_version":99,"files":{}}"#, "schema 99 is newer"),
            (
                r#"{"schema_version":1,"files":{}} more"#,
                "trailing characters",
            ),
        ];
        for (text, why) in cases {
            std::fs::write(&path, text).unwrap();
            let refused = read(&path, &names(1)).unwrap_err();
            assert!(refused.contains(why), "{text}: {refused}");
        }
    }

    /// Opening a FIFO without a writer blocks, so an answer means that nothing opened it (Codex review of #478).
    #[test]
    #[cfg(unix)]
    fn a_manifest_that_is_no_regular_file_is_refused_without_being_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MANIFEST_FILE);
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
        assert_eq!(read(&path, &names(1)).unwrap_err(), "not a regular file");
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(dir.path().join("later.json"), &path).unwrap();
        assert_eq!(read(&path, &names(1)).unwrap_err(), "not a regular file");
    }
}

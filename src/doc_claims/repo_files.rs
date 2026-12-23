// doc_claims::repo_files: confined, cached reads of the files a claim names.
//
// A claim names a file relative to the repository root: the document it is
// anchored in, and, for a count or variant claim, the source files the graph
// points at. Every read goes through `RepoFiles::read`, which refuses a path
// that could leave the root (absolute, `..`, or a symbolic link resolving
// outside it) before touching the file, and caps its size.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use crate::decisions::doc_claims::Claim as Place;
use crate::parser::rust_item_gates::{enum_shapes, function_gates, EnumShape, FunctionGate};
use crate::parser::MAX_PARSE_BYTES;

/// Why a file under the root could not be read. The string is what a claim row
/// reports as its reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadError(pub(super) String);

/// What a Rust source declares, or why it could not be parsed.
type Parsed<T> = Result<Rc<[T]>, String>;

/// The canonical repository root, and the files read and parsed so far in one
/// call.
pub(super) struct RepoFiles {
    root: PathBuf,
    cache: BTreeMap<String, Result<String, ReadError>>,
    gates: HashMap<String, Parsed<FunctionGate>>,
    shapes: HashMap<String, Parsed<EnumShape>>,
}

impl RepoFiles {
    /// precondition: `root` exists and is a directory.
    pub(super) fn new(root: &Path) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|e| format!("repo_root cannot be resolved: {}: {e}", root.display()))?;
        if !root.is_dir() {
            return Err(format!("repo_root is not a directory: {}", root.display()));
        }
        Ok(Self {
            root,
            cache: BTreeMap::new(),
            gates: HashMap::new(),
            shapes: HashMap::new(),
        })
    }

    /// The text of `rel`, read at most once per call.
    ///
    /// The size cap is the parser's (`MAX_PARSE_BYTES`, 1 MiB, issue #148): the
    /// same bound every other untrusted file read in this server applies.
    pub(super) fn read(&mut self, rel: &str) -> Result<&str, ReadError> {
        if !self.cache.contains_key(rel) {
            let loaded = self.load(rel);
            self.cache.insert(rel.to_string(), loaded);
        }
        match &self.cache[rel] {
            Ok(text) => Ok(text.as_str()),
            Err(e) => Err(e.clone()),
        }
    }

    /// The build conditions of the functions of a Rust source, sorted by line
    /// and parsed at most once per call.
    pub(super) fn function_gates(&mut self, rel: &str) -> Result<Parsed<FunctionGate>, ReadError> {
        if let Some(parsed) = self.gates.get(rel) {
            return Ok(parsed.clone());
        }
        let parsed = function_gates(self.read(rel)?).map(|mut gates| {
            gates.sort_by_key(|it| it.line);
            gates.into()
        });
        self.gates.insert(rel.to_string(), parsed.clone());
        Ok(parsed)
    }

    /// The enums of a Rust source, parsed at most once per call.
    pub(super) fn enum_shapes(&mut self, rel: &str) -> Result<Parsed<EnumShape>, ReadError> {
        if let Some(parsed) = self.shapes.get(rel) {
            return Ok(parsed.clone());
        }
        let parsed = enum_shapes(self.read(rel)?).map(Into::into);
        self.shapes.insert(rel.to_string(), parsed.clone());
        Ok(parsed)
    }

    /// Whether `rel` names a regular file inside the root.
    pub(super) fn exists(&self, rel: &str) -> Result<bool, ReadError> {
        match self.confine(rel) {
            Ok(path) => Ok(path.is_file()),
            Err(e) if e.0 == "file_not_found" => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn load(&self, rel: &str) -> Result<String, ReadError> {
        let path = self.confine(rel)?;
        let size = fs::metadata(&path)
            .map_err(|_| ReadError("file_not_found".into()))?
            .len();
        if size > MAX_PARSE_BYTES {
            return Err(ReadError(format!(
                "file_too_large: {size} bytes > {MAX_PARSE_BYTES}"
            )));
        }
        let bytes = fs::read(&path).map_err(|_| ReadError("file_unreadable".into()))?;
        String::from_utf8(bytes).map_err(|_| ReadError("file_not_utf8".into()))
    }

    /// The canonical path of `rel`, refused unless it stays inside the root.
    fn confine(&self, rel: &str) -> Result<PathBuf, ReadError> {
        if rel.is_empty() || rel.contains('\0') {
            return Err(ReadError("path_empty_or_invalid".into()));
        }
        let path = Path::new(rel);
        if path.is_absolute() {
            return Err(ReadError("path_absolute".into()));
        }
        if path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(ReadError("path_leaves_repo_root".into()));
        }
        let canonical = self
            .root
            .join(path)
            .canonicalize()
            .map_err(|_| ReadError("file_not_found".into()))?;
        if !canonical.starts_with(&self.root) {
            return Err(ReadError("path_leaves_repo_root".into()));
        }
        Ok(canonical)
    }
}

/// What is at 1-based `line` of `content`, and how many lines there are. A text
/// of several lines must start on `line` and may span the lines that follow.
pub(super) fn look_at(content: &str, line: u64, text: &str) -> (Place, usize) {
    let lines: Vec<&str> = content.lines().collect();
    let start = (line as usize)
        .checked_sub(1)
        .filter(|index| *index < lines.len());
    let window = start.map(|start| {
        let end = (start + text.split('\n').count()).min(lines.len());
        lines[start..end].join("\n")
    });
    let place = Place {
        file_read: true,
        text_given: !text.trim().is_empty(),
        line_in_file: window.is_some(),
        text_at_line: window.is_some_and(|it| it.contains(text)),
        ..Place::default()
    };
    (place, lines.len())
}

#[cfg(test)]
#[path = "repo_files_tests.rs"]
mod tests;

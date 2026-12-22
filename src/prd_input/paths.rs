//! The files and directories of the graph that a text cites, and the scope they give to a name.
use super::matching::{Reason, Unresolved};
use crate::graph_store::GraphStore;
use lbug::{LogicalType, Value};

/// A word that names a path. A mixed-case ending is a member access (`process.execArgv`), and a leading `@` with a
/// slash is a package (`@scope/name`): neither is a file.
pub(super) fn is_path(token: &str) -> bool {
    if token.starts_with('@') || token.ends_with("()") || token.contains("::") {
        return false;
    }
    token.contains('/')
        || token.rsplit_once('.').is_some_and(|(stem, ext)| {
            let one_case = !(ext.contains(|c: char| c.is_ascii_lowercase())
                && ext.contains(|c: char| c.is_ascii_uppercase()));
            !stem.is_empty()
                && one_case
                && ext.starts_with(char::is_alphabetic)
                && ext.chars().all(char::is_alphanumeric)
        })
}

fn is_ending(path: &str) -> bool {
    path.starts_with('.') && !path.contains('/')
}

enum Held {
    File(String),
    Directory,
    Nothing(Reason),
}

/// Each cited path with what the graph holds there.
pub(super) struct CitedPaths(Vec<(String, Held)>);

/// The declarations a name may designate: anywhere, or in these files and under these directories.
#[derive(Default)]
pub(super) struct FileScope {
    files: Vec<String>,
    directories: Vec<String>,
}

pub(super) fn strings(values: &[String]) -> Value {
    Value::List(
        LogicalType::String,
        values.iter().map(|s| Value::String(s.clone())).collect(),
    )
}

impl CitedPaths {
    pub fn look_up(store: &GraphStore, cited: &[String]) -> Result<Self, String> {
        let mut out = Vec::new();
        for path in cited {
            out.push((path.clone(), held(store, path)?));
        }
        Ok(Self(out))
    }

    /// The paths that exist, a file name alone completed with its directory.
    pub fn matched(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (cited, held) in &self.0 {
            let path = match held {
                Held::File(path) => path,
                Held::Directory => cited,
                Held::Nothing(_) => continue,
            };
            if !out.contains(path) {
                out.push(path.clone());
            }
        }
        out
    }

    pub fn unresolved(&self) -> impl Iterator<Item = Unresolved> + '_ {
        self.0.iter().filter_map(|(cited, held)| match held {
            Held::Nothing(reason) => Some(Unresolved::new(cited, *reason)),
            _ => None,
        })
    }

    /// A path the graph does not hold stays in the scope, where nothing matches it: it never widens the search.
    /// An ending of file names (`.test.ts`) is no place, so it says nothing of where a name is.
    pub fn scope(&self, cited: &[String]) -> FileScope {
        let mut scope = FileScope::default();
        for (path, held) in self.0.iter().filter(|(path, _)| cited.contains(path)) {
            match held {
                Held::File(file) => scope.files.push(file.clone()),
                Held::Directory => scope.directories.push(directory(path)),
                Held::Nothing(_) if is_ending(path) => {}
                Held::Nothing(_) => scope.files.push(path.clone()),
            }
        }
        scope
    }
}

impl FileScope {
    pub fn is_anywhere(&self) -> bool {
        self.files.is_empty() && self.directories.is_empty()
    }

    /// The condition on `id`, an identity that starts with its file, and the values it reads.
    pub fn condition(&self, id: &str) -> (String, Vec<(&'static str, Value)>) {
        if self.is_anywhere() {
            return (String::new(), Vec::new());
        }
        let text = format!(
            "AND (split_part({id}, '::', 1) IN $files \
             OR any(d IN $directories WHERE starts_with({id}, d)))"
        );
        let values = vec![
            ("files", strings(&self.files)),
            ("directories", strings(&self.directories)),
        ];
        (text, values)
    }
}

fn directory(path: &str) -> String {
    format!("{}/", path.trim_end_matches('/'))
}

/// An exact path, else a file name alone that one file has, else a directory.
fn held(store: &GraphStore, path: &str) -> Result<Held, String> {
    let ask = |condition: &str, value: String| {
        let query = format!("MATCH (f:File) WHERE {condition} RETURN f.path LIMIT 2");
        store
            .query_prepared_params(&query, vec![("value", Value::String(value))])
            .map(|answer| answer.rows)
    };
    if !ask("f.path = $value", path.into())?.is_empty() {
        return Ok(Held::File(path.into()));
    }
    if !path.contains('/') {
        match ask("f.name = $value", path.into())?.as_slice() {
            [] => {}
            [file] => return Ok(Held::File(file[0].clone())),
            _ => return Ok(Held::Nothing(Reason::SeveralFiles)),
        }
    }
    if !ask("starts_with(f.path, $value)", directory(path))?.is_empty() {
        return Ok(Held::Directory);
    }
    Ok(Held::Nothing(Reason::NoPath))
}

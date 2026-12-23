//! The files and directories of the graph that a text cites, and the scope they give to a name.
use super::matching::{Reason, Unresolved};
use super::references::Distinct;
use crate::decisions::prd_reference::{self, Bound, Cited, Located};
use crate::graph_store::GraphStore;
use std::collections::{HashMap, HashSet};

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

impl Held {
    /// The file with its directory, which the text can leave out.
    fn file_or<'a>(&'a self, cited: &'a str) -> &'a str {
        match self {
            Held::File(path) => path,
            _ => cited,
        }
    }
}

/// Each cited path with what the graph holds there.
pub(super) struct CitedPaths<'a> {
    cited: &'a [String],
    held: HashMap<&'a str, Held>,
}

/// The declarations a name may designate: anywhere, or in these files and under these directories.
#[derive(Default)]
pub(super) struct FileScope {
    files: HashSet<String>,
    directories: Vec<String>,
}

impl<'a> CitedPaths<'a> {
    /// An exact path, else a file name alone that one file has, else a directory. The files of the graph are
    /// read once, and each cited path is then a lookup by hash.
    pub fn look_up(store: &GraphStore, cited: &'a [String]) -> Result<Self, String> {
        let files = Files::read(store, cited)?;
        let held = cited.iter().map(|p| Ok((p.as_str(), files.held(p)?)));
        let held = held.collect::<Result<_, String>>()?;
        Ok(Self { cited, held })
    }

    /// The paths that exist, a file name alone completed with its directory.
    pub fn matched(&self) -> Vec<String> {
        let mut out = Distinct::default();
        for cited in self.cited {
            match &self.held[cited.as_str()] {
                Held::File(path) => out.add(path),
                Held::Directory => out.add(cited),
                Held::Nothing(_) => {}
            }
        }
        out.into_values()
    }

    pub fn unresolved(&self) -> impl Iterator<Item = Unresolved> + '_ {
        let cited = self.cited.iter();
        cited.filter_map(|cited| match self.held[cited.as_str()] {
            Held::Nothing(reason) => Some(Unresolved::new(cited, reason)),
            _ => None,
        })
    }

    /// A path the graph does not hold stays in the scope, where nothing matches it: it never widens the search.
    /// An ending of file names (`.test.ts`) is no place, so it says nothing of where a name is.
    pub fn scope(&self, cited: &[String]) -> Result<FileScope, String> {
        let mut scope = FileScope::default();
        for path in cited {
            let held = &self.held[path.as_str()];
            let located = Located {
                is_a_file: matches!(held, Held::File(_)),
                is_a_directory: matches!(held, Held::Directory),
                is_an_ending: is_ending(path),
            };
            match located.decide()? {
                Bound::InFile | Bound::InNothing => {
                    scope.files.insert(held.file_or(path).into());
                }
                Bound::Below => scope.directories.push(directory(path)),
                Bound::Unbound => {}
            }
        }
        Ok(scope)
    }
}

impl FileScope {
    pub fn is_anywhere(&self) -> bool {
        self.files.is_empty() && self.directories.is_empty()
    }

    /// Whether `id`, an identity that starts with its file, is in the scope.
    pub fn holds(&self, id: &str) -> bool {
        let file = id.split("::").next().unwrap_or_default();
        self.is_anywhere()
            || self.files.contains(file)
            || self.directories.iter().any(|d| id.starts_with(d))
    }
}

fn directory(path: &str) -> String {
    format!("{}/", path.trim_end_matches('/'))
}

/// The part of the files of the graph that the cited paths ask about.
#[derive(Default)]
struct Files {
    paths: HashSet<String>,
    /// For each cited file name, the file that has it, or `None` when several do.
    names: HashMap<String, Option<String>>,
    directories: HashSet<String>,
}

impl Files {
    fn read(store: &GraphStore, cited: &[String]) -> Result<Self, String> {
        let mut out = Self::default();
        if cited.is_empty() {
            return Ok(out);
        }
        let exact: HashSet<&str> = cited.iter().map(String::as_str).collect();
        let below: HashSet<String> = cited.iter().map(|path| directory(path)).collect();
        for row in store
            .execute_query("MATCH (f:File) RETURN f.path, f.name")?
            .rows
        {
            let [path, name] = row.as_slice() else {
                continue;
            };
            for (slash, _) in path.match_indices('/') {
                if let Some(directory) = below.get(&path[..=slash]) {
                    out.directories.insert(directory.clone());
                }
            }
            if exact.contains(name.as_str()) {
                let several = out.names.contains_key(name);
                let only = (!several).then(|| path.clone());
                out.names.insert(name.clone(), only);
            }
            if exact.contains(path.as_str()) {
                out.paths.insert(path.clone());
            }
        }
        Ok(out)
    }

    fn held(&self, path: &str) -> Result<Held, String> {
        let named = self.names.get(path);
        let cited = Cited {
            is_a_file: self.paths.contains(path),
            has_a_slash: path.contains('/'),
            one_file_has_the_name: matches!(named, Some(Some(_))),
            several_files_have_the_name: matches!(named, Some(None)),
            is_a_directory: self.directories.contains(&directory(path)),
        };
        Ok(match cited.decide()? {
            prd_reference::Held::File => Held::File(path.into()),
            prd_reference::Held::NamedFile => {
                let file = named.cloned().flatten();
                Held::File(file.ok_or_else(|| format!("no file of the graph is named {path}"))?)
            }
            prd_reference::Held::Directory => Held::Directory,
            prd_reference::Held::SeveralFiles => Held::Nothing(Reason::SeveralFiles),
            prd_reference::Held::NoPath => Held::Nothing(Reason::NoPath),
        })
    }
}

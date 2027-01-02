//! The full names of packages and of classes (JLS §6.7), as a tree: each identifier is held once, under the name before it.
//! What a file names a thousand times in its package, or through an import, is thus neither copied nor read again.
use super::types::Ty;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError, RwLock};

/// A full name. Two equal ones are the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Path(u32);

/// What holds the packages, and the classes of the unnamed package.
pub(super) const ROOT: Path = Path(0);

/// What holds the classes of which only the simple name is known.
const GUESSED: Path = Path(1);

/// Who writes what stands under a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// The project, or a build that generates code from it: a package of the project has the same first two identifiers.
    Project,
    Library,
    Unknown,
}

struct Node<N> {
    outer: Path,
    name: N,
    owner: Owner,
}

/// The names that no declaration and no import of the project gives, each when a source first says it.
#[derive(Default)]
struct Late {
    nodes: Vec<Node<Arc<str>>>,
    of: HashMap<Path, HashMap<Arc<str>, Path>>,
}

pub(super) struct Paths<'a> {
    nodes: Vec<Node<&'a str>>,
    of: HashMap<(Path, &'a str), Path>,
    /// The first two identifiers of each package of the project, and the first one.
    owners: HashSet<Path>,
    heads: HashSet<Path>,
    late: RwLock<Late>,
}

impl<'a> Paths<'a> {
    pub(super) fn new() -> Self {
        let node = |outer, name| Node {
            outer,
            name,
            owner: Owner::Unknown,
        };
        Self {
            nodes: vec![node(ROOT, ""), node(GUESSED, "?")],
            of: HashMap::new(),
            owners: HashSet::new(),
            heads: HashSet::new(),
            late: RwLock::default(),
        }
    }

    pub(super) fn add(&mut self, outer: Path, name: &'a str) -> Path {
        let next = Path(self.nodes.len() as u32);
        let found = *self.of.entry((outer, name)).or_insert(next);
        if found == next {
            self.nodes.push(Node {
                outer,
                name,
                owner: Owner::Unknown,
            });
        }
        found
    }

    pub(super) fn add_all(&mut self, text: &'a str) -> Path {
        let names = text.split('.').filter(|it| !it.is_empty());
        names.fold(ROOT, |outer, name| self.add(outer, name))
    }

    /// A package that the project declares.
    pub(super) fn add_package(&mut self, text: &'a str) -> Path {
        let mut owner = ROOT;
        let names = text.split('.').filter(|it| !it.is_empty());
        for (index, name) in names.take(2).enumerate() {
            owner = self.add(owner, name);
            if index == 0 {
                self.heads.insert(owner);
            }
        }
        self.owners.insert(owner);
        self.add_all(text)
    }

    /// Says of each name who writes what it holds, once every package is there.
    pub(super) fn close(&mut self) {
        // A name stands after the one before it.
        for index in 2..self.nodes.len() {
            let path = Path(index as u32);
            let node = &self.nodes[index];
            let outer = self.nodes[node.outer.0 as usize].outer;
            self.nodes[index].owner = self.owner_of(path, (node.outer, node.name), outer);
        }
    }

    /// Who writes what `path` holds, `outer` being what holds the name before it. JLS §6.1: a package is written in small
    /// letters, a class is not.
    fn owner_of(&self, path: Path, (before, name): (Path, &str), outer: Path) -> Owner {
        let is_first = before == ROOT;
        let is_second = !is_first && outer == ROOT && !name.starts_with(char::is_uppercase);
        match self.owners.contains(&path) {
            _ if !is_first && !is_second => self.owner(before),
            true => Owner::Project,
            false => Owner::Library,
        }
    }

    fn read<T>(
        &self,
        path: Path,
        known: impl FnOnce(&Node<&'a str>) -> T,
        late: impl FnOnce(&Node<Arc<str>>) -> T,
    ) -> T {
        let index = path.0 as usize;
        if let Some(node) = self.nodes.get(index) {
            return known(node);
        }
        let all = self.late.read().unwrap_or_else(PoisonError::into_inner);
        late(&all.nodes[index - self.nodes.len()])
    }

    fn owner(&self, path: Path) -> Owner {
        self.read(path, |it| it.owner, |it| it.owner)
    }

    /// The name before the last identifier.
    pub(super) fn outer(&self, path: Path) -> Path {
        self.read(path, |it| it.outer, |it| it.outer)
    }

    /// What `ask` says of the last identifier.
    pub(super) fn named<T>(&self, path: Path, ask: impl Fn(&str) -> T) -> T {
        self.read(path, |it| ask(it.name), |it| ask(&it.name))
    }

    /// The name that a declaration or an import of the project gives, or the Java API.
    pub(super) fn known(&self, outer: Path, name: &str) -> Option<Path> {
        self.of.get(&(outer, name)).copied()
    }

    pub(super) fn known_all(&self, text: &str) -> Option<Path> {
        let mut names = text.split('.');
        names.try_fold(ROOT, |outer, name| self.known(outer, name))
    }

    /// `name` under `outer`, whatever it is.
    pub(super) fn under(&self, outer: Path, name: &str) -> Path {
        if let Some(found) = self.known(outer, name) {
            return found;
        }
        let find = |all: &Late| all.of.get(&outer)?.get(name).copied();
        let found = find(&self.late.read().unwrap_or_else(PoisonError::into_inner));
        if let Some(found) = found {
            return found;
        }
        let before = self.outer(outer);
        // No package of the project is late, so this one is not among them, whatever its place.
        let owner = self.owner_of(Path(u32::MAX), (outer, name), before);
        let mut all = self.late.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = find(&all) {
            return found;
        }
        let path = Path((self.nodes.len() + all.nodes.len()) as u32);
        let name: Arc<str> = name.into();
        all.nodes.push(Node {
            outer,
            name: name.clone(),
            owner,
        });
        all.of.entry(outer).or_default().insert(name, path);
        path
    }

    /// A class of which nothing but the simple name is known.
    pub(super) fn guessed(&self, name: &str) -> Ty {
        Ty::outside(self.under(GUESSED, name))
    }

    pub(super) fn is_guessed(&self, path: Path) -> bool {
        self.owner(path) == Owner::Unknown
    }

    /// Whether a class without source belongs to a library, and not to code that a build generates from the project: its
    /// full name is known, and no package of the project shares its first two identifiers.
    pub(super) fn is_foreign(&self, path: Path) -> bool {
        let outer = self.outer(path);
        outer != ROOT && self.owner(outer) == Owner::Library
    }

    /// Whether a package of the project starts with this identifier.
    pub(super) fn starts_a_package(&self, name: &str) -> bool {
        let found = self.known(ROOT, name);
        found.is_some_and(|it| self.heads.contains(&it))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_whoever_says_it() {
        let mut paths = Paths::new();
        let package = paths.add_package("com.acme.shop");
        let class = paths.add(package, "Cart");
        let import = paths.add_all("org.lib.Util");
        paths.close();
        assert_eq!(paths.known_all("com.acme.shop.Cart"), Some(class));
        assert_eq!(paths.known_all("com.acme.shop.Other"), None);
        let other = paths.under(package, "Other");
        assert_eq!(other, paths.under(package, "Other"));
        assert_ne!(other, paths.under(class, "Other"));
        assert!(paths.named(other, |it| it == "Other"));
        assert_eq!(paths.outer(other), package);
        assert!(paths.starts_a_package("com") && !paths.starts_a_package("org"));
        let foreign = |text: &str| {
            let names = text.split('.');
            paths.is_foreign(names.fold(ROOT, |outer, name| paths.under(outer, name)))
        };
        assert!(paths.is_foreign(import));
        for text in ["org.lib.Other", "org.lib.Util.In", "com.other.X", "com.X"] {
            assert!(foreign(text), "{text}");
        }
        for text in ["com.acme.X", "com.acme.gen.X.Y", "X", "org"] {
            assert!(!foreign(text), "{text}");
        }
        let Ty::Outside(guess, _) = paths.guessed("Cart") else {
            panic!("a class without source");
        };
        assert!(paths.is_guessed(guess) && !paths.is_guessed(other));
        assert!(!paths.is_foreign(guess) && !paths.is_foreign(paths.under(guess, "In")));
    }
}

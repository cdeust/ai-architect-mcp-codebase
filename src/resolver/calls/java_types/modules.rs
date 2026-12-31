//! The modules of a build, and which of them a file sees (JLS §7.3; [`crate::java_unit::BuildFile`]).
use super::world::File;
use crate::java_unit::{is_gradle, module_key, BuildFile};
use std::collections::{HashMap, HashSet, VecDeque};

/// How a file sees another one, the nearest last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Sight {
    /// The build says that the compiler of the first file does not read the second.
    Hidden,
    /// No build file tells.
    Unknown,
    /// By a dependency, this far from the head of the class path, counted from the end.
    Visible(u32),
    /// In the same module.
    Own,
}

#[derive(Default)]
pub(super) struct Modules {
    /// The module of each file, by the directory of the nearest build file above.
    of_file: Vec<Option<u32>>,
    /// The place of each module that a module sees on its class path; none when its build file does not say all.
    seen: Vec<Option<HashMap<u32, u32>>>,
}

impl Modules {
    /// Takes the build files out of `files`.
    pub(super) fn take(files: &mut [File]) -> Vec<(String, BuildFile)> {
        let builds = files
            .iter_mut()
            .filter_map(|it| Some((it.path.clone(), it.unit.build.take()?)));
        builds.collect()
    }

    pub(super) fn new(builds: &[(String, BuildFile)], files: &[File]) -> Self {
        let mut modules: Vec<Module> = Vec::new();
        let mut shared: Vec<&BuildFile> = Vec::new();
        for (path, build) in builds {
            let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
            // Of Gradle, any other name is that of a script which other build files apply.
            if is_gradle(name) && !is_build_script(directory, name) {
                shared.push(build);
                continue;
            }
            match modules.iter_mut().find(|it| it.directory == directory) {
                Some(it) => it.builds.push(build),
                None => modules.push(Module {
                    directory,
                    builds: vec![build],
                }),
            }
        }
        let index = Index::new(&modules);
        let direct: Vec<Option<Vec<u32>>> = (0..modules.len())
            .map(|it| index.uses(it, &shared))
            .collect();
        let seen = (0..modules.len() as u32)
            .map(|it| class_path(it, &direct))
            .collect();
        let by_directory: HashMap<&str, u32> = modules
            .iter()
            .enumerate()
            .map(|(i, it)| (it.directory, i as u32))
            .collect();
        let of_file = files
            .iter()
            .map(|it| above(&it.path).find_map(|it| by_directory.get(it).copied()));
        Modules {
            of_file: of_file.collect(),
            seen,
        }
    }

    /// How the file `from` sees the file `to`.
    pub(super) fn sight(&self, from: u32, to: u32) -> Sight {
        let module = |file: u32| self.of_file.get(file as usize).copied().flatten();
        let (Some(from), Some(to)) = (module(from), module(to)) else {
            return Sight::Unknown;
        };
        if from == to {
            return Sight::Own;
        }
        match &self.seen[from as usize] {
            None => Sight::Unknown,
            Some(seen) => seen
                .get(&to)
                .map_or(Sight::Hidden, |it| Sight::Visible(u32::MAX - it)),
        }
    }
}

struct Module<'b> {
    directory: &'b str,
    builds: Vec<&'b BuildFile>,
}

/// `build.gradle`, or `core.gradle` in the directory `core`, as some builds name it.
fn is_build_script(directory: &str, name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    stem == "build" || !stem.is_empty() && directory.rsplit('/').next() == Some(stem)
}

/// Each directory above a file, the nearest first.
fn above(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(parent(path), |it| parent(it))
}

fn parent(path: &str) -> Option<&str> {
    (!path.is_empty()).then(|| path.rsplit_once('/').map_or("", |it| it.0))
}

struct Index<'m, 'b> {
    modules: &'m [Module<'b>],
    /// None for a name that two modules have.
    by_artifact: HashMap<&'b str, Option<u32>>,
    /// By the last part of the key of the directory.
    by_key: HashMap<String, Vec<(String, u32)>>,
}

impl<'m, 'b> Index<'m, 'b> {
    fn new(modules: &'m [Module<'b>]) -> Self {
        let (mut by_artifact, mut by_key) = (HashMap::new(), HashMap::<String, Vec<_>>::new());
        for (i, it) in modules.iter().enumerate() {
            for build in it.builds.iter().filter(|it| !it.name.is_empty()) {
                let same = by_artifact.entry(&*build.name);
                same.and_modify(|it| *it = None).or_insert(Some(i as u32));
            }
            let key = module_key(it.directory);
            let last = key.rsplit('/').next().unwrap_or_default().to_owned();
            by_key.entry(last).or_default().push((key, i as u32));
        }
        Index {
            modules,
            by_artifact,
            by_key,
        }
    }

    /// The modules that one asks for, itself or by what it inherits, in order; none when it may ask for more.
    fn uses(&self, module: usize, shared: &[&BuildFile]) -> Option<Vec<u32>> {
        let mut found = Vec::new();
        let mut builds: VecDeque<&BuildFile> =
            self.modules[module].builds.iter().copied().collect();
        let is_maven = builds.iter().any(|it| !it.name.is_empty());
        if !is_maven {
            // `subprojects { .. }` in a build file above says something of this one too.
            let directory = self.modules[module].directory;
            let outer =
                above(directory).filter_map(|on| self.modules.iter().find(|it| it.directory == on));
            builds.extend(outer.flat_map(|it| it.builds.iter().copied()));
            builds.extend(shared);
        }
        let mut read: HashSet<*const BuildFile> = HashSet::new();
        while let Some(build) = builds.pop_front() {
            if !read.insert(build) {
                continue;
            }
            if build.is_open {
                return None;
            }
            for it in &build.uses {
                if !is_maven {
                    found.extend(self.by_directory(it, self.modules[module].directory)?);
                } else if let Some(one) = self.by_artifact.get(&**it) {
                    found.push((*one)?);
                }
            }
            if let Some(parent) = self.by_artifact.get(&*build.parent) {
                builds.extend(self.modules[(*parent)? as usize].builds.iter().copied());
            }
        }
        Some(found)
    }

    /// The module of that key: the directory of that path, else the nearest to `from` that ends so, as in a build inside
    /// another. None when there is none.
    fn by_directory(&self, key: &str, from: &str) -> Option<Option<u32>> {
        if key.is_empty() {
            return Some(None);
        }
        let last = key.rsplit('/').next()?;
        let ends = |it: &&(String, u32)| {
            let before = it.0.strip_suffix(key);
            before.is_some_and(|it| it.is_empty() || it.ends_with('/'))
        };
        let from = module_key(from);
        let near = |it: &&(String, u32)| {
            let pairs = it.0.split('/').zip(from.split('/'));
            (it.0 == key, pairs.take_while(|(a, b)| a == b).count())
        };
        let found = self
            .by_key
            .get(last)?
            .iter()
            .filter(ends)
            .max_by_key(near)?;
        Some(Some(found.1))
    }
}

/// The modules on the class path of one, by their place: its own dependencies first, then those that these bring.
/// source: maven.apache.org, "Introduction to the Dependency Mechanism": the nearest definition, then the first
fn class_path(module: u32, direct: &[Option<Vec<u32>>]) -> Option<HashMap<u32, u32>> {
    direct[module as usize].as_ref()?;
    let mut seen = HashMap::from([(module, 0)]);
    let mut open = VecDeque::from([module]);
    while let Some(at) = open.pop_front() {
        // What a dependency brings that its build file does not say may be anything.
        for next in direct[at as usize].as_ref()? {
            let place = seen.len() as u32;
            if let std::collections::hash_map::Entry::Vacant(it) = seen.entry(*next) {
                it.insert(place);
                open.push_back(*next);
            }
        }
    }
    Some(seen)
}

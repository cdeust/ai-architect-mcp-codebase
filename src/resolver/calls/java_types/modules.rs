//! The modules of a build, and which of them a file sees (JLS §7.3; [`crate::java_unit::BuildFile`]).
use super::class_path::{class_path, Asked, Doubt, Edge, Seen};
use super::gradle_modules::Gradle;
use super::maven_modules::Maven;
use super::module_index::{Artifacts, Keys};
use super::world::File;
use crate::java_unit::{is_gradle, BuildFile};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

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
    /// What each module sees on its class path, by module; none when its build file does not say all.
    seen: Vec<Option<HashMap<u32, Seen>>>,
    /// The oldest release of Java whose API the sources of each module may see; zero when its build file does not say.
    releases: Vec<u8>,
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
        let mut places: HashMap<&str, usize> = HashMap::new();
        for (path, build) in builds {
            let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
            // Of Gradle, any other name is that of a script which other build files apply.
            if is_gradle(name) && !is_build_script(directory, name) {
                shared.push(build);
                continue;
            }
            let index = *places.entry(directory).or_insert(modules.len());
            if index == modules.len() {
                modules.push(Module {
                    directory,
                    builds: Vec::new(),
                });
            }
            modules[index].builds.push(build);
        }
        let by_directory: HashMap<&str, u32> =
            modules.iter().map(|it| it.directory).zip(0..).collect();
        let (artifacts, keys) = (Artifacts::new(&modules), Keys::new(&modules));
        let maven = Maven::new(&modules, &artifacts, &keys);
        let gradle = Gradle::new(&modules, &shared, (&by_directory, &keys, &artifacts));
        let mut lists = Lists::default();
        let uses = |it| match maven.is_one(it) {
            true => maven.uses(it, &mut lists),
            false => gradle.uses(it, &mut lists),
        };
        let direct: Vec<Option<Asked>> = (0..modules.len()).map(uses).collect();
        let seen = (0..modules.len() as u32)
            .map(|it| class_path(it, &direct))
            .collect();
        let release = |it| match maven.is_one(it) {
            true => maven.release(it),
            false => gradle.release(it),
        };
        let releases = (0..modules.len()).map(|it| release(it).unwrap_or(0));
        let releases = releases.collect();
        let of_file = files
            .iter()
            .map(|it| above(&it.path).find_map(|it| by_directory.get(it).copied()));
        Modules {
            of_file: of_file.collect(),
            seen,
            releases,
        }
    }

    /// The oldest release of Java that may compile this file.
    pub(super) fn oldest_release(&self, file: u32) -> u8 {
        let module = self.of_file.get(file as usize).copied().flatten();
        module.map_or(0, |it| self.releases[it as usize])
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
                .map_or(Sight::Hidden, |it| Sight::Visible(u32::MAX - it.place)),
        }
    }

    /// Whether the build leaves open that `from`, a source of the tests or not, sees this `to`: another artifact may have
    /// a class of the same name.
    pub(super) fn is_doubted(&self, from: u32, to: u32, of_tests: bool) -> bool {
        let module = |file: u32| self.of_file.get(file as usize).copied().flatten();
        let (Some(from), Some(to)) = (module(from), module(to)) else {
            return false;
        };
        let seen = self.seen[from as usize].as_ref();
        seen.and_then(|it| it.get(&to))
            .is_some_and(|it| it.doubt == Doubt::Other || it.doubt == Doubt::OfTests && !of_tests)
    }
}

/// A directory with build files.
pub(super) struct Module<'b> {
    pub(super) directory: &'b str,
    pub(super) builds: Vec<&'b BuildFile>,
}

/// `build.gradle`, or `core.gradle` in the directory `core`, as some builds name it.
fn is_build_script(directory: &str, name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    stem == "build" || !stem.is_empty() && directory.rsplit('/').next() == Some(stem)
}

/// Each directory above a file, the nearest first.
pub(super) fn above(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(parent(path), |it| parent(it))
}

fn parent(path: &str) -> Option<&str> {
    (!path.is_empty()).then(|| path.rsplit_once('/').map_or("", |it| it.0))
}

/// The lists of dependencies, each once: what a script says for every module is one list for all of them.
#[derive(Default)]
pub(super) struct Lists(HashSet<Arc<[Edge]>>);

impl Lists {
    pub(super) fn shared(&mut self, edges: Vec<Edge>) -> Arc<[Edge]> {
        if let Some(found) = self.0.get(&*edges) {
            return found.clone();
        }
        let made: Arc<[Edge]> = edges.into();
        self.0.insert(made.clone());
        made
    }
}

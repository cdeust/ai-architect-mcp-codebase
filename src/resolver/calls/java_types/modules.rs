//! The modules of a build, and which of them a file sees (JLS §7.3; [`crate::java_unit::BuildFile`]).
use super::world::File;
use crate::java_unit::{is_gradle, module_key, of_gradle, of_maven, Artifact, BuildFile, Parent};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};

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

/// A module on the class path of another one.
#[derive(Debug, Clone, Copy)]
struct Seen {
    place: u32,
    doubt: Doubt,
}

/// What a build file leaves open of a dependency, the worst last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Doubt {
    None,
    /// Only the tests of the module see it.
    OfTests,
    /// It may be an artifact that is none of the modules.
    Other,
}

/// The most modules that one sees before its class path counts as unknown: each module keeps its own list.
/// source: a policy value, far over what real builds have: at most 37 build files in one of twelve public applications
/// (1 January 2027). Without a bound, a chain of 8,000 modules took 676 MB.
const WIDEST: usize = 1_024;
/// A policy value: how many build files one may inherit from, so that a cycle, which no build accepts, ends.
const DEEPEST: usize = 32;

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
        let index = Index::new(&modules);
        let direct: Vec<Option<Asked>> = (0..modules.len())
            .map(|it| index.uses(it, &shared))
            .collect();
        let seen = (0..modules.len() as u32)
            .map(|it| class_path(it, &direct))
            .collect();
        let releases = (0..modules.len()).map(|it| index.release(it, &shared).unwrap_or(0));
        let releases = releases.collect();
        let of_file = files
            .iter()
            .map(|it| above(&it.path).find_map(|it| index.by_directory.get(it).copied()));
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

/// What a build file asks for, by module.
#[derive(Debug, Clone, Copy)]
struct Edge {
    to: u32,
    doubt: Doubt,
    /// It does not go on to the modules that depend on this one.
    is_kept: bool,
}

/// What a build file says of the version of a module that a dependency does not write.
#[derive(Debug, Clone, Copy)]
struct Given {
    /// It may be another one than that of the module.
    doubt: Doubt,
    scope: Doubt,
    is_kept: bool,
    /// What was not read may give another one before it.
    is_open: bool,
}

/// What one module asks for.
#[derive(Default)]
struct Asked {
    edges: Vec<Edge>,
    managed: HashMap<u32, Given>,
}

struct Index<'m, 'b> {
    modules: &'m [Module<'b>],
    /// The modules of Maven, by the name of their artifact alone.
    by_artifact: HashMap<&'b str, Vec<(&'b Artifact, u32)>>,
    by_directory: HashMap<&'b str, u32>,
    /// By the last part of the key of the directory.
    by_key: HashMap<String, Vec<(String, u32)>>,
}

impl<'m, 'b> Index<'m, 'b> {
    fn new(modules: &'m [Module<'b>]) -> Self {
        let mut made = Index {
            modules,
            by_artifact: HashMap::new(),
            by_directory: HashMap::new(),
            by_key: HashMap::new(),
        };
        for (i, it) in modules.iter().enumerate() {
            let own = it.builds.iter().map(|it| &it.artifact);
            for artifact in own.filter(|it| !it.name.is_empty()) {
                let same = made.by_artifact.entry(&*artifact.name).or_default();
                same.push((artifact, i as u32));
            }
            made.by_directory.insert(it.directory, i as u32);
            let key = module_key(it.directory);
            let last = key.rsplit('/').next().unwrap_or_default().to_owned();
            made.by_key.entry(last).or_default().push((key, i as u32));
        }
        made
    }

    /// The module that these coordinates name, and whether they may name an artifact that is none of the modules. None of
    /// them: no module. Nothing at all when several have them.
    fn artifact(&self, it: &Artifact) -> Option<Option<(u32, Doubt)>> {
        let is_open = |it: &str| it.is_empty() || it.contains('$');
        let named = self.by_artifact.get(&*it.name).into_iter().flatten();
        let mut named = named.filter(|(module, _)| {
            module.group == it.group || is_open(&module.group) || is_open(&it.group)
        });
        let Some((module, index)) = named.next() else {
            return Some(None);
        };
        if named.next().is_some() {
            return None;
        }
        // A dependency without a version takes the one that `managed` gives it, and `of_maven` asks whether one does.
        let is_same =
            module.group == it.group && (it.version.is_empty() || module.version == it.version);
        let doubt = if is_same { Doubt::None } else { Doubt::Other };
        Some(Some((*index, doubt)))
    }

    /// The modules that one asks for, itself or by what it inherits, in order; none when it may ask for more.
    fn uses(&self, module: usize, shared: &[&BuildFile]) -> Option<Asked> {
        let own = &self.modules[module].builds;
        if own.iter().any(|it| !it.artifact.name.is_empty()) {
            return self.of_maven(own);
        }
        // `subprojects { .. }` in a build file above says something of this one too.
        let directory = self.modules[module].directory;
        let outer = above(directory).filter_map(|it| self.by_directory.get(it));
        let outer = outer.flat_map(|it| &self.modules[*it as usize].builds);
        let mut found = Vec::new();
        for build in own.iter().chain(outer).chain(shared) {
            if build.is_open {
                return None;
            }
            for it in &build.uses {
                let to = self.by_directory(&it.of.name, directory)?;
                found.extend(to.map(|to| Edge {
                    to,
                    doubt: Doubt::None,
                    is_kept: false,
                }));
            }
        }
        Some(Asked {
            edges: found,
            ..Asked::default()
        })
    }

    /// The oldest release of Java that may compile the sources of a module, when its build says one.
    fn release(&self, module: usize, shared: &[&BuildFile]) -> Option<u8> {
        let own = &self.modules[module].builds;
        let (mut chain, mut last) = (Vec::new(), Parent::Nothing);
        let mut next = own.iter().find(|it| !it.artifact.name.is_empty()).copied();
        if next.is_none() {
            let directory = self.modules[module].directory;
            let outer = above(directory).filter_map(|it| self.by_directory.get(it));
            let outer = outer.flat_map(|it| &self.modules[*it as usize].builds);
            let around: Vec<_> = outer.chain(shared).map(|it| &it.java).collect();
            let own: Vec<_> = own.iter().map(|it| &it.java).collect();
            return of_gradle(&own, &around);
        }
        while let Some(build) = next {
            if chain.len() >= DEEPEST {
                return None;
            }
            chain.push(&build.java);
            last = match &*build.parent.name {
                "" => Parent::Nothing,
                "spring-boot-starter-parent" => Parent::Spring,
                _ => Parent::Unread,
            };
            next = match self.artifact(&build.parent)? {
                Some((parent, Doubt::None)) => {
                    let mut builds = self.modules[parent as usize].builds.iter();
                    builds.find(|it| !it.artifact.name.is_empty()).copied()
                }
                Some(_) => return None,
                None => None,
            };
        }
        of_maven(&chain, last)
    }

    fn of_maven(&self, own: &[&'b BuildFile]) -> Option<Asked> {
        let managed = self.managed(own)?;
        let mut found = Vec::new();
        for build in self.inherited(own)?.0 {
            if build.is_open {
                return None;
            }
            for it in &build.uses {
                let Some((to, doubt)) = self.artifact(&it.of)? else {
                    continue;
                };
                let given = managed.get(&to);
                // A version that the dependency writes counts before any other.
                let is_sure = !it.of.version.is_empty()
                    || given.is_some_and(|it| !it.is_open && it.doubt != Doubt::Other);
                let doubt = match (it.is_special || !is_sure, it.is_of_tests) {
                    (true, _) => Doubt::Other,
                    (_, true) => doubt.max(Doubt::OfTests),
                    _ => doubt,
                };
                let scope = given.map_or(Doubt::None, |it| it.scope);
                found.push(Edge {
                    to,
                    doubt: doubt.max(scope),
                    is_kept: it.is_kept || given.is_some_and(|it| it.is_kept),
                });
            }
        }
        Some(Asked {
            edges: found,
            managed,
        })
    }

    /// The modules that these build files, what they inherit and the lists that they import give a version to.
    fn managed(&self, own: &[&'b BuildFile]) -> Option<HashMap<u32, Given>> {
        let (mut found, mut read) = (HashMap::new(), Vec::new());
        self.manage(own, &mut false, &mut found, &mut read)?;
        Some(found)
    }

    /// Adds what these build files manage and `found` has not. What one writes counts before what its parent does, that before
    /// each list, and the first list before the next. `is_open`: something before them was not read.
    /// source: maven.apache.org, "Introduction to the Dependency Mechanism", "Importing Dependencies"; maven-model-builder
    /// 3.9, `DefaultModelBuilder.build`, which merges the parents before it imports the lists, and
    /// `DefaultDependencyManagementImporter`, which keeps the version that is already there.
    fn manage(
        &self,
        own: &[&'b BuildFile],
        is_open: &mut bool,
        found: &mut HashMap<u32, Given>,
        read: &mut Vec<&'b BuildFile>,
    ) -> Option<()> {
        let (chain, is_whole) = self.inherited(own)?;
        for build in &chain {
            let mut of_build: HashMap<u32, Given> = HashMap::new();
            for it in &build.managed {
                let Some((to, doubt)) = self.artifact(&it.of)? else {
                    continue;
                };
                let scope = [Doubt::None, Doubt::OfTests][usize::from(it.is_of_tests)];
                let given = of_build.entry(to).or_insert(Given {
                    doubt,
                    scope,
                    is_kept: it.is_kept,
                    is_open: *is_open,
                });
                given.doubt = given.doubt.max(doubt);
            }
            for (to, given) in of_build {
                found.entry(to).or_insert(given);
            }
        }
        *is_open |= !is_whole;
        for it in chain.iter().flat_map(|it| &it.lists) {
            let Some((list, Doubt::None)) = self.artifact(it)? else {
                // The list of another version gives what is not read.
                *is_open |= !is_of_spring(it);
                continue;
            };
            for build in &self.modules[list as usize].builds {
                if read.iter().any(|it| std::ptr::eq(*it, *build)) {
                    continue;
                }
                if read.len() >= DEEPEST {
                    return None;
                }
                read.push(build);
                self.manage(&[build], is_open, found, read)?;
            }
        }
        Some(())
    }

    /// These build files and those that they inherit from, the nearest first, and whether the last of these inherits from
    /// nothing. None when one of another version than the one of the project may be meant, or when there are too many.
    fn inherited(&self, own: &[&'b BuildFile]) -> Option<(Vec<&'b BuildFile>, bool)> {
        let (mut found, mut is_whole) = (Vec::<&BuildFile>::new(), true);
        let mut next: VecDeque<&BuildFile> = own.iter().copied().collect();
        while let Some(build) = next.pop_front() {
            if found.iter().any(|it| std::ptr::eq(*it, build)) {
                continue;
            }
            if found.len() >= DEEPEST {
                return None;
            }
            found.push(build);
            match self.artifact(&build.parent)? {
                Some((_, Doubt::Other)) => return None,
                Some((parent, _)) => {
                    next.extend(self.modules[parent as usize].builds.iter().copied());
                }
                None => is_whole &= build.parent.name.is_empty() || is_of_spring(&build.parent),
            }
        }
        Some((found, is_whole))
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

/// The parent and the list of Spring Boot, which most projects read from outside. Both are published, and give versions to
/// Spring and to the libraries that it lists, none of which is a module of who uses them.
/// source: docs.spring.io/spring-boot, "Dependency Versions", "Managed Dependency Coordinates"
fn is_of_spring(it: &Artifact) -> bool {
    let names = ["spring-boot-starter-parent", "spring-boot-dependencies"];
    &*it.group == "org.springframework.boot" && names.contains(&&*it.name)
}

/// The modules on the class path of one, by their place: its own dependencies first, then those that these bring.
/// source: maven.apache.org, "Introduction to the Dependency Mechanism": the nearest definition, then the first
fn class_path(module: u32, direct: &[Option<Asked>]) -> Option<HashMap<u32, Seen>> {
    let own = Seen {
        place: 0,
        doubt: Doubt::None,
    };
    let managed = &direct[module as usize].as_ref()?.managed;
    let mut seen = HashMap::from([(module, own)]);
    let mut open = VecDeque::from([(module, Doubt::None)]);
    while let Some((at, doubt)) = open.pop_front() {
        // What a dependency brings that its build file does not say may be anything.
        for it in &direct[at as usize].as_ref()?.edges {
            let is_kept = it.is_kept && at != module;
            let doubt = if is_kept {
                Doubt::Other
            } else {
                it.doubt.max(doubt)
            };
            // The module gives their versions to the dependencies of its dependencies too (the same page, "Dependency
            // Management").
            let given = managed.get(&it.to).filter(|_| at != module);
            let doubt = given.map_or(doubt, |it| doubt.max(it.doubt).max(it.scope));
            let place = seen.len() as u32;
            match seen.entry(it.to) {
                Entry::Occupied(mut it) => {
                    let before = it.get().doubt;
                    it.get_mut().doubt = before.min(doubt);
                }
                Entry::Vacant(free) => {
                    free.insert(Seen { place, doubt });
                    open.push_back((it.to, doubt));
                }
            }
        }
        if seen.len() > WIDEST {
            return None;
        }
    }
    Some(seen)
}

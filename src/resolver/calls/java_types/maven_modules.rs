//! What the modules of a build of Maven ask for, with what they inherit and the versions that they are given.
//! source: maven.apache.org/pom.html, "Inheritance" and "Dependency Management"
use super::class_path::{Asked, Doubt, Edge, Given, Layer, Managed, WIDEST};
use super::gradle_modules::excludes;
use super::module_index::{Artifacts, Keys};
use super::modules::{Lists, Module};
use crate::java_unit::{of_maven, Artifact, BuildFile, Parent, Told};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// A policy value: how many build files one may inherit from, so that a cycle, which no build accepts, ends.
const DEEPEST: usize = 32;

/// A build file with what was read of it once for all the modules that inherit from it.
struct Read<'b> {
    build: &'b BuildFile,
    is_cut: OnceCell<bool>,
    needs: OnceCell<Option<Vec<Need>>>,
    managed: OnceCell<Option<Arc<HashMap<u32, Given>>>>,
    lists: OnceCell<Option<Vec<List>>>,
    told: OnceCell<Told<'b>>,
}

/// A module that a build file asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Need {
    to: u32,
    doubt: Doubt,
    has_version: bool,
    is_special: bool,
    is_of_tests: bool,
    is_kept: bool,
}

/// A list of versions that a build file imports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum List {
    Of(u32),
    /// The list of another version, or of no module, gives what is not read.
    Unread,
}

pub(super) struct Maven<'m, 'b> {
    modules: &'m [Module<'b>],
    artifacts: &'m Artifacts<'b>,
    keys: &'m Keys,
    /// The build files of each module, by their places in `read`.
    builds: Vec<std::ops::Range<usize>>,
    read: Vec<Read<'b>>,
}

impl<'m, 'b> Maven<'m, 'b> {
    pub(super) fn new(
        modules: &'m [Module<'b>],
        artifacts: &'m Artifacts<'b>,
        keys: &'m Keys,
    ) -> Self {
        let (mut builds, mut read) = (Vec::new(), Vec::new());
        for it in modules {
            let start = read.len();
            read.extend(it.builds.iter().map(|build| Read {
                build,
                is_cut: OnceCell::new(),
                needs: OnceCell::new(),
                managed: OnceCell::new(),
                lists: OnceCell::new(),
                told: OnceCell::new(),
            }));
            builds.push(start..read.len());
        }
        Maven {
            modules,
            artifacts,
            keys,
            builds,
            read,
        }
    }

    /// Whether the module has a build file of Maven.
    pub(super) fn is_one(&self, module: usize) -> bool {
        let mut own = self.modules[module].builds.iter();
        own.any(|it| !it.artifact.name.is_empty())
    }

    /// The modules that one asks for, itself or by what it inherits, in order; none when it may ask for more.
    pub(super) fn uses(&self, module: usize, lists: &mut Lists) -> Option<Asked> {
        let own = self.builds[module].clone();
        let mut managed = Managed::default();
        self.manage(own.clone(), &mut managed, &mut HashSet::new())?;
        let mut found = Vec::new();
        for at in self.inherited(own)?.0 {
            if self.read[at].build.is_open {
                return None;
            }
            let (mut edges, mut seen) = (Vec::new(), HashSet::new());
            for it in self.needs(at)? {
                let edge = it.given(&managed);
                if seen.insert(edge) {
                    edges.push(edge);
                }
            }
            if !edges.is_empty() {
                found.push(lists.shared(edges));
            }
        }
        Some(Asked {
            lists: found,
            managed,
        })
    }

    /// What a build file asks for, each once. None when one of them may be several modules, and for more modules than a
    /// class path may have.
    fn needs(&self, at: usize) -> Option<&[Need]> {
        let read = &self.read[at];
        let found = read.needs.get_or_init(|| {
            let (mut seen, mut targets) = (HashSet::new(), HashSet::new());
            let mut found = Vec::new();
            for it in &read.build.uses {
                let Some((to, doubt)) = self.artifacts.find(&it.of)? else {
                    continue;
                };
                let need = Need {
                    to,
                    doubt,
                    has_version: !it.of.version.is_empty(),
                    is_special: it.is_special,
                    is_of_tests: it.is_of_tests,
                    is_kept: it.is_kept,
                };
                if seen.insert(need) {
                    found.push(need);
                    targets.insert(to);
                }
                if targets.len() > WIDEST {
                    return None;
                }
            }
            Some(found)
        });
        found.as_deref()
    }

    /// Adds what these build files manage after what `found` has: what one writes counts before what its parent does, that
    /// before each list, and the first list before the next.
    /// source: maven.apache.org, "Introduction to the Dependency Mechanism", "Importing Dependencies"; maven-model-builder
    /// 3.9, `DefaultModelBuilder.build`, which merges the parents before it imports the lists, and
    /// `DefaultDependencyManagementImporter`, which keeps the version that is already there.
    fn manage(
        &self,
        own: std::ops::Range<usize>,
        found: &mut Managed,
        imported: &mut HashSet<usize>,
    ) -> Option<()> {
        let (chain, is_whole) = self.inherited(own)?;
        for at in &chain {
            let read = &self.read[*at];
            let is_cut = || excludes(read.build, self.keys, self.artifacts);
            found.is_cut |= *read.is_cut.get_or_init(is_cut);
            let given = read.managed.get_or_init(|| self.given(read.build));
            let given = given.clone()?;
            if !given.is_empty() {
                found.layers.push(Layer {
                    given,
                    is_open: found.is_open,
                });
            }
        }
        found.is_open |= !is_whole;
        for at in chain {
            let read = &self.read[at];
            let lists = read.lists.get_or_init(|| self.lists(read.build));
            for it in lists.as_ref()? {
                let List::Of(list) = it else {
                    found.is_open = true;
                    continue;
                };
                for build in self.builds[*list as usize].clone() {
                    if imported.contains(&build) {
                        continue;
                    }
                    if imported.len() >= DEEPEST {
                        return None;
                    }
                    imported.insert(build);
                    self.manage(build..build + 1, found, imported)?;
                }
            }
        }
        Some(())
    }

    /// The modules that a build file itself gives a version to.
    fn given(&self, build: &BuildFile) -> Option<Arc<HashMap<u32, Given>>> {
        let mut found: HashMap<u32, Given> = HashMap::new();
        for it in &build.managed {
            let Some((to, doubt)) = self.artifacts.find(&it.of)? else {
                continue;
            };
            let scope = [Doubt::None, Doubt::OfTests][usize::from(it.is_of_tests)];
            let given = found.entry(to).or_insert(Given {
                doubt,
                scope,
                is_kept: it.is_kept,
            });
            given.doubt = given.doubt.max(doubt);
        }
        Some(Arc::new(found))
    }

    /// The lists that a build file imports, each once: the second time it gives nothing more. None when one may be several
    /// modules, and for more of them than are read.
    fn lists(&self, build: &BuildFile) -> Option<Vec<List>> {
        let (mut seen, mut found) = (HashSet::new(), Vec::new());
        for it in &build.lists {
            let list = match self.artifacts.find(it)? {
                Some((list, Doubt::None)) => List::Of(list),
                _ if is_of_spring(it) => continue,
                _ => List::Unread,
            };
            if seen.insert(list) {
                found.push(list);
            }
            if found.len() > DEEPEST + 1 {
                return None;
            }
        }
        Some(found)
    }

    /// These build files and those that they inherit from, the nearest first, and whether the last of these inherits from
    /// nothing. None when one of another version than the one of the project may be meant, or when there are too many.
    fn inherited(&self, own: std::ops::Range<usize>) -> Option<(Vec<usize>, bool)> {
        let (mut found, mut is_whole) = (Vec::new(), true);
        let mut next: VecDeque<std::ops::Range<usize>> = VecDeque::from([own]);
        while let Some(at) = next.front_mut().and_then(Iterator::next).or_else(|| {
            next.pop_front();
            next.front_mut().and_then(Iterator::next)
        }) {
            if found.contains(&at) {
                continue;
            }
            if found.len() >= DEEPEST {
                return None;
            }
            found.push(at);
            let parent = &self.read[at].build.parent;
            match self.artifacts.find(parent)? {
                Some((_, Doubt::Other)) => return None,
                Some((parent, _)) => next.push_back(self.builds[parent as usize].clone()),
                None => is_whole &= parent.name.is_empty() || is_of_spring(parent),
            }
        }
        Some((found, is_whole))
    }

    /// The oldest release of Java that may compile the sources of a module, when its build says one.
    pub(super) fn release(&self, module: usize) -> Option<u8> {
        let (mut chain, mut last) = (Vec::new(), Parent::Nothing);
        let first = |module: usize| {
            let mut builds = self.builds[module].clone();
            builds.find(|it| !self.read[*it].build.artifact.name.is_empty())
        };
        let mut next = first(module);
        while let Some(at) = next {
            if chain.len() >= DEEPEST {
                return None;
            }
            let read = &self.read[at];
            chain.push(read.told.get_or_init(|| Told::of(&read.build.java)));
            last = match &*read.build.parent.name {
                "" => Parent::Nothing,
                "spring-boot-starter-parent" => Parent::Spring,
                _ => Parent::Unread,
            };
            next = match self.artifacts.find(&read.build.parent)? {
                Some((parent, Doubt::None)) => first(parent as usize),
                Some(_) => return None,
                None => None,
            };
        }
        of_maven(&chain, last)
    }
}

impl Need {
    /// The dependency of a module that gives these versions.
    fn given(&self, managed: &Managed) -> Edge {
        let given = managed.get(self.to);
        // A version that the dependency writes counts before any other.
        let is_sure = self.has_version
            || given.is_some_and(|(it, is_open)| !is_open && it.doubt != Doubt::Other);
        let doubt = match (self.is_special || !is_sure, self.is_of_tests) {
            (true, _) => Doubt::Other,
            (_, true) => self.doubt.max(Doubt::OfTests),
            _ => self.doubt,
        };
        let scope = given.map_or(Doubt::None, |it| it.0.scope);
        Edge {
            to: self.to,
            doubt: doubt.max(scope),
            is_kept: self.is_kept || given.is_some_and(|it| it.0.is_kept),
        }
    }
}

/// The parent and the list of Spring Boot, which most projects read from outside. Both are published, and give versions to
/// Spring and to the libraries that it lists, none of which is a module of who uses them.
/// source: docs.spring.io/spring-boot, "Dependency Versions", "Managed Dependency Coordinates"
fn is_of_spring(it: &Artifact) -> bool {
    let names = ["spring-boot-starter-parent", "spring-boot-dependencies"];
    &*it.group == "org.springframework.boot" && names.contains(&&*it.name)
}

//! Every class that a source shows, and what each one inherits.
use super::imports::Imports;
use super::library::Library;
use super::modules::{Modules, Sight};
use super::paths::{Path, Paths, ROOT};
use super::signatures::Declared;
use super::types::{box_name, ClassId, MethodId, Ty, VarId, BOXED};
use crate::java_unit::{Method, Prim, TypeDecl, TypeKind, Unit};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

/// How many classes of one name are compared for a file that declares none of them. Past them the choice is only likely.
/// source: a policy value: a repository of exercises has hundreds of `Solution`, and each file that names one asks.
const MOST_COPIES: usize = 1_024;

/// One Java file of the graph.
pub(super) struct File {
    pub(super) path: String,
    pub(super) unit: Unit,
}

/// The types of the signature of one method.
#[derive(Debug, Clone)]
pub(super) struct Signature {
    /// Shared with every call that may mean the method, as the bounds are.
    pub(super) params: Arc<[Ty]>,
    pub(super) result: Ty,
    /// The bounds of each type parameter.
    pub(super) bounds: Arc<[Declared]>,
    /// None of these types names a type parameter of a class: they are the same seen through any receiver.
    pub(super) is_closed: bool,
    /// How many types they are made of.
    pub(super) size: usize,
}

/// A class with all its supertypes, itself first, then its superclasses, then the interfaces.
#[derive(Debug, Default)]
pub(super) struct Ancestry {
    /// Each with its arguments, in the variables of the class.
    pub(super) all: Vec<(ClassId, Arc<[Ty]>)>,
    /// The supertypes that no source shows: they may declare any member.
    pub(super) outside: Vec<Ty>,
    /// The supertypes that come by a link of the Java API that is younger than they are, with its release.
    pub(super) late: Vec<(ClassId, super::ages::Release)>,
    /// One of the superclasses is among them. It may have the methods of an interface of the project.
    pub(super) is_cut: bool,
}

/// The members of one name that a class declares itself, by their place.
#[derive(Default)]
pub(super) struct Named {
    pub(super) methods: Vec<u32>,
    pub(super) field: Option<u32>,
}

/// What is computed once for each class.
#[derive(Default)]
pub(super) struct Facts<'a> {
    pub(super) by_name: OnceLock<HashMap<&'a str, Named>>,
    pub(super) ancestry: OnceLock<Ancestry>,
    pub(super) signatures: OnceLock<Vec<Signature>>,
    pub(super) fields: OnceLock<Vec<Ty>>,
    pub(super) bounds: OnceLock<Vec<Declared>>,
    /// What `super` names.
    pub(super) superclass: OnceLock<Ty>,
    /// The type of `this`.
    pub(super) this: OnceLock<Ty>,
    /// The arguments through which the members of the raw type are seen (JLS §4.8).
    pub(super) raw: OnceLock<Arc<[Ty]>>,
    /// The place of each type parameter of the class and of its methods, by the method and the name.
    pub(super) vars: OnceLock<HashMap<(Option<u32>, &'a str), u16>>,
    pub(super) function: OnceLock<Option<super::functions::Functions>>,
}

/// The copy of a class that a file means, and whether it is sure, by the first copy of its name and the file.
type Nearest = HashMap<(ClassId, u32), Option<(ClassId, bool)>>;

/// The classes of one full name: those of the project, in the order of their files, and that of the Java API.
#[derive(Default)]
struct OfName {
    classes: Vec<ClassId>,
    api: Option<u32>,
}

pub(super) struct World<'a> {
    pub(super) files: &'a [File],
    pub(super) library: &'a Library,
    /// The first class of each file.
    pub(super) starts: Vec<u32>,
    /// The file of each class of the project.
    pub(super) file_of: Vec<u32>,
    pub(super) paths: Paths<'a>,
    /// The classes of each full name.
    names: HashMap<Path, OfName>,
    /// The package of each file.
    pub(super) packages: Vec<Path>,
    /// The name of each class of the Java API, and its package.
    pub(super) api_paths: Vec<Path>,
    api_packages: Vec<Path>,
    /// The types that stand in the body of a class, by name: its members, and those of its methods.
    pub(super) inside: HashMap<(ClassId, &'a str), Vec<ClassId>>,
    /// The first member type of each name in the body of a class.
    pub(super) members: HashMap<(ClassId, &'a str), ClassId>,
    pub(super) imports: Vec<Imports<'a>>,
    /// The first class of the same full name: two copies of a class are one type for the compiler of each.
    pub(super) same_as: Vec<ClassId>,
    /// The classes that have a copy, by the first of them.
    pub(super) copies: HashMap<ClassId, Vec<ClassId>>,
    /// Which class of a name each file sees, by the first class of that name and the file.
    nearest: RwLock<Nearest>,
    /// The directory that holds the packages of each file.
    pub(super) roots: Vec<&'a str>,
    pub(super) modules: Modules,
    pub(super) facts: Vec<Facts<'a>>,
    pub(super) object: Ty,
    pub(super) string: Ty,
    /// The class of each boxed primitive type.
    pub(super) boxes: Vec<(Prim, Ty)>,
}

impl<'a> World<'a> {
    pub(super) fn new(files: &'a [File], library: &'a Library, modules: Modules) -> Self {
        let mut world = World {
            files,
            library,
            starts: Vec::with_capacity(files.len()),
            file_of: Vec::new(),
            paths: Paths::new(),
            names: HashMap::new(),
            packages: Vec::with_capacity(files.len()),
            api_paths: Vec::with_capacity(library.len()),
            api_packages: Vec::with_capacity(library.len()),
            inside: HashMap::new(),
            members: HashMap::new(),
            imports: Vec::with_capacity(files.len()),
            same_as: Vec::new(),
            copies: HashMap::new(),
            nearest: Default::default(),
            roots: files.iter().map(root_of).collect(),
            modules,
            facts: Vec::new(),
            object: Ty::Unknown,
            string: Ty::Unknown,
            boxes: Vec::new(),
        };
        for (index, file) in files.iter().enumerate() {
            world.add_file(index as u32, file);
        }
        world.add_library();
        world.paths.close();
        let copied = world.names.values().map(|it| &it.classes);
        let copied = copied.filter(|it| it.len() > 1);
        world.copies = copied.map(|it| (it[0], it.clone())).collect();
        let count = world.file_of.len() + library.len();
        world.facts.resize_with(count, Facts::default);
        world.object = world.named("java.lang.Object");
        world.string = world.named("java.lang.String");
        let boxes = BOXED.map(|it| (it, world.named(box_name(it))));
        world.boxes = boxes.to_vec();
        for class in 0..world.file_of.len() as u32 {
            super::ancestry::fill(&world, ClassId(class));
        }
        world
    }

    fn add_file(&mut self, index: u32, file: &'a File) {
        let start = self.file_of.len() as u32;
        self.starts.push(start);
        let package = self.paths.add_package(&file.unit.package);
        self.packages.push(package);
        let imports = Imports::of(&file.unit, &mut self.paths);
        self.imports.push(imports);
        let mut names: Vec<Option<Path>> = Vec::with_capacity(file.unit.types.len());
        for (i, decl) in file.unit.types.iter().enumerate() {
            let id = ClassId(start + i as u32);
            self.file_of.push(index);
            if let Some(parent) = decl.parent {
                let named = (ClassId(start + parent), &*decl.name);
                self.inside.entry(named).or_default().push(id);
                if !decl.is_local {
                    self.members.entry(named).or_insert(id);
                }
            }
            let outer = match decl.parent {
                _ if decl.is_local => None,
                None => Some(package),
                Some(parent) => names.get(parent as usize).copied().flatten(),
            };
            let name = outer.map(|it| self.paths.add(it, &decl.name));
            let same = name.map_or(id, |name| {
                let list = &mut self.names.entry(name).or_default().classes;
                list.push(id);
                list[0]
            });
            self.same_as.push(same);
            names.push(name);
        }
    }

    fn add_library(&mut self) {
        let library: &'a Library = self.library;
        for index in 0..library.len() as u32 {
            let (mut path, mut package, mut is_package) = (ROOT, ROOT, true);
            for name in library.name(index).split('.') {
                is_package &= !name.starts_with(char::is_uppercase);
                path = self.paths.add(path, name);
                if is_package {
                    package = path;
                }
            }
            self.names.entry(path).or_default().api = Some(index);
            self.api_paths.push(path);
            self.api_packages.push(package);
        }
    }

    pub(super) fn is_project(&self, class: ClassId) -> bool {
        (class.0 as usize) < self.file_of.len()
    }

    pub(super) fn file(&self, class: ClassId) -> Option<u32> {
        self.file_of.get(class.0 as usize).copied()
    }

    pub(super) fn unit(&self, class: ClassId) -> &'a Unit {
        match self.file(class) {
            Some(file) => &self.files[file as usize].unit,
            None => {
                let library: &'a Library = self.library;
                library.unit(class.0 - self.file_of.len() as u32)
            }
        }
    }

    fn index(&self, class: ClassId) -> usize {
        let start = self.file(class).map(|file| self.starts[file as usize]);
        start.map_or(0, |start| (class.0 - start) as usize)
    }

    pub(super) fn decl(&self, class: ClassId) -> &'a TypeDecl {
        &self.unit(class).types[self.index(class)]
    }

    pub(super) fn method(&self, id: MethodId) -> &'a Method {
        &self.decl(id.class).methods[id.index as usize]
    }

    /// What the class itself declares of that name.
    pub(super) fn own(&self, class: ClassId, name: &str) -> &Named {
        static NONE: Named = Named {
            methods: Vec::new(),
            field: None,
        };
        let all = self.facts[class.0 as usize].by_name.get_or_init(|| {
            let (decl, mut all) = (self.decl(class), HashMap::<&str, Named>::new());
            for (index, it) in decl.methods.iter().enumerate() {
                all.entry(&it.name).or_default().methods.push(index as u32);
            }
            for (index, it) in decl.fields.iter().enumerate() {
                let field = &mut all.entry(&it.name).or_default().field;
                field.get_or_insert(index as u32);
            }
            all
        });
        all.get(name).unwrap_or(&NONE)
    }

    /// The class that holds `class`. The classes of the API stand alone: their signatures name everything in full.
    pub(super) fn parent(&self, class: ClassId) -> Option<ClassId> {
        let start = self.starts[self.file(class)? as usize];
        self.decl(class).parent.map(|it| ClassId(start + it))
    }

    pub(super) fn outermost(&self, class: ClassId) -> ClassId {
        let mut at = class;
        while let Some(parent) = self.parent(at) {
            at = parent;
        }
        at
    }

    /// The package of a class.
    pub(super) fn package(&self, class: ClassId) -> Path {
        match self.file(class) {
            Some(file) => self.packages[file as usize],
            None => self.api_packages[class.0 as usize - self.file_of.len()],
        }
    }

    /// The class of that full name, as the file `from` sees it.
    pub(super) fn find(&self, name: &str, from: u32) -> Option<ClassId> {
        self.find_at(self.paths.known_all(name)?, from)
    }

    pub(super) fn find_in(&self, outer: Path, name: &str, from: u32) -> Option<ClassId> {
        self.find_at(self.paths.known(outer, name)?, from)
    }

    pub(super) fn find_at(&self, path: Path, from: u32) -> Option<ClassId> {
        let named = self.names.get(&path)?;
        // A project without a file of Java still asks for `java.lang.Object`.
        let own = Some(&named.classes).filter(|it| !it.is_empty());
        let found = own.and_then(|it| self.nearest(it, from)).map(|it| it.0);
        found.or_else(|| {
            let api = named.api?;
            Some(ClassId(self.file_of.len() as u32 + api))
        })
    }

    /// Among classes of one name, the one that `from` sees; and whether it can be no other. None when its build shows none
    /// of them to it: the class is then that of an artifact, or one that a build generates.
    fn nearest(&self, list: &[ClassId], from: u32) -> Option<(ClassId, bool)> {
        // The classes stand in the order of their files, and a file means its own before any other.
        let start = self.starts[from as usize];
        let at = list.partition_point(|it| it.0 < start);
        let is_own = |it: &&ClassId| self.file(**it) == Some(from);
        if let Some(own) = list.get(at).filter(is_own) {
            let is_alone = list.get(at + 1).filter(is_own).is_none();
            let of_tests = is_of_tests(self.roots[from as usize]);
            return Some((
                *own,
                is_alone && !self.modules.is_doubted(from, from, of_tests),
            ));
        }
        let [first, _, ..] = list else {
            return self.nearest_of(list, from);
        };
        let key = (*first, from);
        let known = self.nearest.read().ok()?.get(&key).copied();
        known.unwrap_or_else(|| {
            let found = if list.len() > MOST_COPIES {
                // The files stand in the order of their paths: the nearest are around it. It may still be another.
                let low = at.saturating_sub(MOST_COPIES / 2);
                let near = &list[low..list.len().min(low + MOST_COPIES)];
                let found = self.nearest_of(near, from);
                Some((found.map_or(*first, |it| it.0), false))
            } else {
                self.nearest_of(list, from)
            };
            if let Ok(mut all) = self.nearest.write() {
                all.insert(key, found);
            }
            found
        })
    }

    fn nearest_of(&self, list: &[ClassId], from: u32) -> Option<(ClassId, bool)> {
        let list = list.iter().filter(|it| !self.is_unseen(**it, from));
        let near = |id: &ClassId| {
            let file = self.file_of[id.0 as usize];
            let (a, b) = (self.roots[file as usize], self.roots[from as usize]);
            let sight = self.modules.sight(from, file);
            let is_apart = self.is_apart(*id, from);
            let pairs = a.split('/').zip(b.split('/'));
            let shared = pairs.take_while(|(a, b)| a == b).count();
            (file == from, a == b, !is_apart, sight, shared)
        };
        let best = list.clone().map(near).max()?;
        if best.3 == Sight::Hidden && !best.0 && !best.1 {
            return None;
        }
        let mut found = list.clone().filter(|it| near(it) == best);
        let first = found.next().copied()?;
        let is_told = best.0 || best.1 || best.3 >= Sight::Visible(0);
        // Of several on the class path the first counts, and an exclusion that no one reads may change the order.
        let seen = |it: &&ClassId| near(it).2 && near(it).3 >= Sight::Visible(0);
        let is_alone =
            best.0 || best.1 || best.3 == Sight::Own || list.clone().filter(seen).count() == 1;
        let is_sure = list.count() == 1 || is_told && is_alone && found.next().is_none();
        let (file, of_tests) = (
            self.file_of[first.0 as usize],
            is_of_tests(self.roots[from as usize]),
        );
        let is_doubted = self.modules.is_doubted(from, file, of_tests);
        Some((first, is_sure && best.2 && !is_doubted))
    }

    /// Whether the file `from` can only mean this copy of the class.
    pub(super) fn is_the_one(&self, class: ClassId, from: u32) -> bool {
        let outer = self.outermost(class);
        let first = self.same_as.get(outer.0 as usize);
        let copies = first.and_then(|first| self.copies.get(first));
        match copies {
            Some(list) => self.nearest(list, from) == Some((outer, true)),
            None => !self.is_project(outer) || self.nearest(&[outer], from) == Some((outer, true)),
        }
    }

    /// A class of the tests, asked by a file that is none: a class path holds it only when a build says so.
    fn is_apart(&self, class: ClassId, from: u32) -> bool {
        let root = |file: u32| self.roots[file as usize];
        let of_class = self.file_of.get(class.0 as usize);
        of_class.is_some_and(|it| is_of_tests(root(*it)) && !is_of_tests(root(from)))
    }

    /// Maven and Gradle compile `src/main` before the tests of the same module, and never with them.
    /// source: maven.apache.org, "Introduction to the Standard Directory Layout"; docs.gradle.org, "The Java Plugin"
    fn is_unseen(&self, class: ClassId, from: u32) -> bool {
        let (a, b) = (self.file_of[class.0 as usize], from);
        let set = |file: u32| self.roots[file as usize].split_once("src/");
        match (set(a), set(b)) {
            (Some(a), Some(b)) => {
                self.is_apart(class, from) && a.0 == b.0 && b.1.split('/').next() == Some("main")
            }
            _ => false,
        }
    }

    pub(super) fn is_same(&self, a: ClassId, b: ClassId) -> bool {
        let first = |it: ClassId| self.same_as.get(it.0 as usize).copied().unwrap_or(it);
        a == b || first(a) == first(b)
    }

    pub(super) fn is_interface(&self, class: ClassId) -> bool {
        matches!(
            self.decl(class).kind,
            TypeKind::Interface | TypeKind::Annotation
        )
    }

    /// The type of `this` in `class`: its own variables are its arguments.
    pub(super) fn this_type(&self, class: ClassId) -> Ty {
        let this = self.facts[class.0 as usize].this.get_or_init(|| {
            let count = self.decl(class).params.len() as u16;
            let vars = (0..count).map(|index| {
                Ty::Var(VarId {
                    class,
                    method: None,
                    index,
                })
            });
            // Most expressions of a class have this type or look at it, so it has no more parts than another. That of a class
            // with more parameters is the raw one, and nothing that such a class says is sure (`MOST_OF_A_CLASS`).
            match Ty::Class(class, vars.collect()).bounded() {
                Ty::Unknown => Ty::plain(class),
                this => this,
            }
        });
        this.clone()
    }

    /// Whether these are the arguments of `this` in `class`: a member seen through them is as its class declares it.
    pub(super) fn is_this(&self, class: ClassId, args: &Arc<[Ty]>) -> bool {
        let this = self.facts[class.0 as usize].this.get();
        matches!(this, Some(Ty::Class(_, own)) if Arc::ptr_eq(own, args))
    }

    /// The type parameter of that name that the class declares, or its method when one is given (JLS §8.1.2, §8.4.4).
    pub(super) fn type_var(&self, class: ClassId, method: Option<u32>, name: &str) -> Option<Ty> {
        let all = self.facts[class.0 as usize].vars.get_or_init(|| {
            let decl = self.decl(class);
            let methods = decl.methods.iter().enumerate();
            let methods = methods.map(|(i, it)| (Some(i as u32), &it.type_params));
            let mut all = HashMap::new();
            for (of, params) in methods.chain([(None, &decl.params)]) {
                for (index, it) in params.iter().enumerate() {
                    all.entry((of, &*it.name)).or_insert(index as u16);
                }
            }
            all
        });
        let index = *all.get(&(method, name))?;
        Some(Ty::Var(VarId {
            class,
            method,
            index,
        }))
    }

    pub(super) fn named(&self, name: &str) -> Ty {
        self.find(name, 0).map_or(Ty::Unknown, Ty::plain)
    }

    /// The full name of a class of the Java API; "" for one of the project.
    pub(super) fn api_name(&self, class: ClassId) -> &str {
        let index = (class.0 as usize).checked_sub(self.file_of.len());
        index.map_or("", |it| self.library.name(it as u32))
    }
}

/// `m/src/test/java` and `m/src/integrationTest/java`: the source sets of tests, by the convention of Maven and Gradle.
fn is_of_tests(root: &str) -> bool {
    let set = root.split_once("src/").map_or("", |it| it.1);
    set.split('/').next().is_some_and(names_tests)
}

/// Whether `test` is a word of the name: of `integrationTest`, `testFixtures` and `test-unit`, and not of `latest`.
fn names_tests(set: &str) -> bool {
    let starts = |(i, it): (usize, char)| (it.is_uppercase() || !it.is_alphabetic()).then_some(i);
    let mut from = 0;
    let ends = set.char_indices().filter_map(starts).chain([set.len()]);
    ends.into_iter().any(|end| {
        let word = set[from..end].trim_matches(|it: char| !it.is_alphabetic());
        from = end;
        ["test", "tests"]
            .iter()
            .any(|it| word.eq_ignore_ascii_case(it))
    })
}

#[test]
fn a_source_set_of_tests_has_the_word_in_its_name() {
    for it in [
        "test",
        "tests",
        "integrationTest",
        "testFixtures",
        "test-unit",
        "androidTest2",
    ] {
        assert!(names_tests(it), "{it}");
    }
    for it in ["main", "latest", "contest", "attestation", "", "testing"] {
        assert!(!names_tests(it), "{it}");
    }
}

/// `m/src/main/java` for `m/src/main/java/a/b/C.java` in the package `a.b`.
fn root_of(file: &File) -> &str {
    let directory = file.path.rsplit_once('/').map_or("", |it| it.0);
    let package = file.unit.package.replace('.', "/");
    let root = directory.strip_suffix(package.as_str());
    root.map_or(directory, |it| it.trim_end_matches('/'))
}

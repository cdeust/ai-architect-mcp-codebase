//! The methods that may have a caller which no call site of the graph shows. An answer about one of them stays a lower
//! bound, with the reason in words. The causes are those of the language, of Lombok and of the annotations that the
//! sources write; none is a guess on a name.
use super::names::{At, Locals};
use super::types::{ClassId, MethodId, Ty, VarId};
use super::walk::{Found, Target};
use super::world::World;
use super::Around;
use crate::graph_store::java_units::Doubt;
use crate::java_unit::{Expr, Method, Mods, Name, Stmt, TypeKind, Unit, ANY, CONSTRUCTOR, LOST};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Every doubt, by the id of the node; the first cause found is kept.
pub(super) fn all(world: &World, found: &[Found], around: &Around) -> BTreeMap<String, Doubt> {
    let mut doubts = Doubts {
        world,
        all: BTreeMap::new(),
        asked: HashSet::new(),
        whole: HashSet::new(),
    };
    for id in found.iter().flat_map(|it| &it.inserted) {
        doubts.add(*id, Doubt::Inserted);
    }
    let guessed = guessed_names(world, found);
    for class in 0..world.file_of.len() as u32 {
        doubts.of_class(ClassId(class), &guessed);
    }
    doubts.of_mentions(&around.mentions, |_| true);
    doubts.of_mentions(&around.scripts, is_of_the_build);
    doubts.of_annotations();
    doubts.of_generators();
    doubts.all
}

/// The names of the methods that some site is only likely to mean: it may mean another one of the same name.
fn guessed_names<'a>(world: &World<'a>, found: &[Found]) -> HashMap<(&'a str, bool), u32> {
    let mut names = HashMap::new();
    for it in found.iter().flat_map(|it| &it.bound) {
        let key = match it.target {
            Target::Method(id) if world.is_project(id.class) => name_of(world, id),
            Target::Class(id) => (&*world.decl(id).name, true),
            _ => continue,
        };
        if !it.is_certain(world) {
            *names.entry(key).or_default() += 1;
        }
    }
    names
}

/// The name that a call writes: that of the class for a constructor.
fn name_of<'a>(world: &World<'a>, id: MethodId) -> (&'a str, bool) {
    let name = &*world.method(id).name;
    if name == CONSTRUCTOR {
        (&*world.decl(id.class).name, true)
    } else {
        (name, false)
    }
}

pub(super) struct Doubts<'w, 'a> {
    pub(super) world: &'w World<'a>,
    all: BTreeMap<String, Doubt>,
    /// What was asked of a class: the methods of a name, or what a caller says of it.
    pub(super) asked: HashSet<(ClassId, &'static str)>,
    /// The classes, with all that they inherit, and the type variables that were asked for the methods of a name.
    whole: HashSet<(Whole, &'static str)>,
}

#[derive(PartialEq, Eq, Hash)]
enum Whole {
    Class(ClassId),
    Var(VarId),
}

impl Doubts<'_, '_> {
    pub(super) fn add(&mut self, id: MethodId, doubt: Doubt) {
        if !self.world.is_project(id.class) {
            return;
        }
        if let Some(node) = &self.world.method(id).node {
            self.all.entry(node.to_string()).or_insert(doubt);
        }
    }

    fn of_class(&mut self, class: ClassId, guessed: &HashMap<(&str, bool), u32>) {
        let decl = self.world.decl(class);
        for (index, method) in decl.methods.iter().enumerate() {
            let id = MethodId {
                class,
                index: index as u32,
            };
            if method.mods.has(Mods::MARKED) {
                self.add(id, Doubt::Annotated);
            }
            if let Some(count) = guessed.get(&name_of(self.world, id)) {
                self.add(id, Doubt::Guessed(*count));
            }
        }
        self.implicit_super(class);
        let is_equality = |it: &Method| &*it.name == "equals" && it.mods.has(Mods::GENERATED);
        if decl.methods.iter().any(is_equality) {
            self.object_methods(class);
        }
        self.of_values(class);
    }

    /// A file that was not read may call every method that it names.
    fn of_mentions(&mut self, mentions: &HashSet<Name>, sees: fn(&str) -> bool) {
        if mentions.is_empty() {
            return;
        }
        let (is_any, has_lost) = (mentions.contains(ANY), mentions.contains(LOST));
        for class in 0..self.world.file_of.len() as u32 {
            let file = self.world.file_of[class as usize];
            let class = ClassId(class);
            if !sees(&self.world.files[file as usize].path) {
                continue;
            }
            for index in 0..self.world.decl(class).methods.len() as u32 {
                let id = MethodId { class, index };
                let name = name_of(self.world, id).0;
                if is_any || mentions.contains(name) || has_lost && !name.is_ascii() {
                    self.add(id, Doubt::Mentioned);
                }
            }
        }
    }

    /// JLS §8.8.7 and §8.8.9: a constructor that starts with no call of another one, and the default constructor, call
    /// `super()`.
    fn implicit_super(&mut self, class: ClassId) {
        let decl = self.world.decl(class);
        let mut constructors = decl.methods.iter().filter(|it| &*it.name == CONSTRUCTOR);
        let is_silent = |it: &Method| !calls_a_constructor(self.world.unit(class), it);
        let has_none = constructors.clone().next().is_none();
        if decl.kind != TypeKind::Class || !(has_none || constructors.any(is_silent)) {
            return;
        }
        let above = self.world.superclass(class);
        self.called(&above, (CONSTRUCTOR, 0), Doubt::Inserted);
    }

    /// Doubts the methods of that name that a value of the type has, for that many arguments. A project may hold thousands
    /// of them, and of types that inherit them: each class is asked for a name once.
    fn called(&mut self, on: &Ty, (name, count): (&'static str, usize), doubt: Doubt) {
        let world = self.world;
        match on {
            Ty::Class(class, _) => {
                if !self.whole.insert((Whole::Class(*class), name)) {
                    return;
                }
                let all = &world.ancestry(*class).all;
                // No class inherits a constructor.
                let all = &all[..if name == CONSTRUCTOR { 1 } else { all.len() }];
                for (above, _) in all {
                    if !self.asked.insert((*above, name)) {
                        continue;
                    }
                    for index in &world.own(*above, name).methods {
                        let id = MethodId {
                            class: *above,
                            index: *index,
                        };
                        let (it, most) = (world.method(id), count + 1);
                        if it.params.len() == count
                            || it.mods.has(Mods::VARARGS) && it.params.len() == most
                        {
                            self.add(id, doubt);
                        }
                    }
                }
            }
            Ty::Var(var) => {
                if !self.whole.insert((Whole::Var(*var), name)) {
                    return;
                }
                let bounds = world.var_bounds(*var).iter();
                bounds.for_each(|it| self.called(it, (name, count), doubt));
            }
            Ty::All(list) => {
                list.iter()
                    .for_each(|it| self.called(it, (name, count), doubt));
            }
            Ty::Extends(it) => self.called(it, (name, count), doubt),
            _ => {}
        }
    }

    /// What Lombok writes for `equals`, `hashCode` and `toString` can call the same method of the superclass.
    fn object_methods(&mut self, class: ClassId) {
        let above = self.world.superclass(class);
        for asked in [
            ("equals", 1),
            ("canEqual", 1),
            ("hashCode", 0),
            ("toString", 0),
        ] {
            self.called(&above, asked, Doubt::Annotated);
        }
    }

    /// The `equals`, `hashCode` and `toString` that a record has without writing them, or that Lombok writes, call the same
    /// method of each value that they compare or print (JLS §8.10.3).
    fn of_values(&mut self, class: ClassId) {
        let decl = self.world.decl(class);
        for (name, count) in [("equals", 1), ("hashCode", 0), ("toString", 0)] {
            // `equals(R)` is beside the `equals(Object)` of the record, and does not replace it (JLS §8.4.2).
            let replaces = |params: &[Ty]| {
                params.len() == count && params.iter().all(|it| *it == self.world.object)
            };
            let mut own = decl.methods.iter().zip(self.world.signatures(class));
            let own = own.find(|(it, has)| &*it.name == name && replaces(&has.params));
            let doubt = match own.map(|it| it.0) {
                None if decl.kind == TypeKind::Record => Doubt::Inserted,
                Some(it) if it.mods.has(Mods::GENERATED) => Doubt::Annotated,
                _ => continue,
            };
            let fields = decl.fields.iter().zip(self.world.field_types(class));
            for (_, ty) in fields.filter(|it| !it.0.mods.has(Mods::STATIC)) {
                self.called(ty, (name, count), doubt);
            }
        }
    }

    /// Every method of a class that an annotation names, except a private one, may be called by what reads the annotation.
    fn of_annotations(&mut self) {
        for (file, it) in self.world.files.iter().enumerate() {
            for (of, ty) in &it.unit.named_by_annotations {
                let at = At {
                    file: Some(file as u32),
                    class: of.map(|it| ClassId(self.world.starts[file] + it)),
                    method: None,
                    header_of: None,
                    locals: Locals::At(None),
                };
                let Ty::Class(class, _) = self.world.resolve(ty, &at) else {
                    continue;
                };
                self.inherited(class);
            }
        }
    }
}

/// Whether a script of Gradle sees the class: the code of `buildSrc` is on its class path, and that which it builds is not.
/// source: docs.gradle.org/current/userguide/sharing_build_logic_between_subprojects.html
fn is_of_the_build(path: &str) -> bool {
    path.split('/').any(|it| it == "buildSrc")
}

/// Whether the first statement is `this(..)` or `super(..)`.
fn calls_a_constructor(unit: &Unit, method: &Method) -> bool {
    let Some(Stmt::Block(list)) = method.body.map(|it| unit.stmt(it)) else {
        return false;
    };
    let first = list.first().map(|it| unit.stmt(*it));
    let Some(Stmt::Expr(first)) = first else {
        return false;
    };
    matches!(unit.expr(*first), Expr::Call(it) if &*it.name == CONSTRUCTOR)
}

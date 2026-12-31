//! The methods that may have a caller which no call site of the graph shows. An answer about one of them stays a lower
//! bound, with the reason in words. The causes are those of the language, of Lombok and of the annotations that the
//! sources write; none is a guess on a name.
use super::members::Asked;
use super::names::At;
use super::types::{ClassId, MethodId, Ty};
use super::walk::{Found, Target};
use super::world::World;
use crate::graph_store::java_units::Doubt;
use crate::java_unit::{
    Expr, Method, Mods, Name, Stmt, TypeDecl, TypeKind, Unit, ANY, CONSTRUCTOR,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Every doubt, by the id of the node; the first cause found is kept.
pub(super) fn all(
    world: &World,
    found: &[Found],
    mentions: &HashSet<Name>,
) -> BTreeMap<String, Doubt> {
    let mut doubts = Doubts {
        world,
        all: BTreeMap::new(),
    };
    for id in found.iter().flat_map(|it| &it.inserted) {
        doubts.add(*id, Doubt::Inserted);
    }
    let guessed = guessed_names(world, found);
    for class in 0..world.file_of.len() as u32 {
        doubts.of_class(ClassId(class), &guessed);
    }
    doubts.of_mentions(mentions);
    doubts.of_annotations();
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
        if !it.sure || !world.is_the_one(class_of(it.target), it.file) {
            *names.entry(key).or_default() += 1;
        }
    }
    names
}

fn class_of(target: Target) -> ClassId {
    match target {
        Target::Method(id) => id.class,
        Target::Class(id) => id,
        Target::Outside | Target::Unknown => ClassId(0),
    }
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

struct Doubts<'w, 'a> {
    world: &'w World<'a>,
    all: BTreeMap<String, Doubt>,
}

impl Doubts<'_, '_> {
    fn add(&mut self, id: MethodId, doubt: Doubt) {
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
            if method.mods.has(Mods::MARKED) || is_read_by_a_framework(decl, method) {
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
    }

    /// A file that was not read may call every method that it names.
    fn of_mentions(&mut self, mentions: &HashSet<Name>) {
        if mentions.is_empty() {
            return;
        }
        let is_any = mentions.contains(ANY);
        for class in 0..self.world.file_of.len() as u32 {
            let class = ClassId(class);
            for index in 0..self.world.decl(class).methods.len() as u32 {
                let id = MethodId { class, index };
                if is_any || mentions.contains(name_of(self.world, id).0) {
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
        let asked = Asked {
            name: CONSTRUCTOR,
            from: class,
        };
        let above = self.world.superclass(class);
        for it in self.world.methods(&above, asked).list {
            if it.params.is_empty() || it.varargs && it.params.len() == 1 {
                self.add(it.id, Doubt::Inserted);
            }
        }
    }

    /// What Lombok writes for `equals`, `hashCode` and `toString` can call the same method of the superclass.
    fn object_methods(&mut self, class: ClassId) {
        for name in ["equals", "canEqual", "hashCode", "toString"] {
            let asked = Asked { name, from: class };
            for it in self
                .world
                .methods(&self.world.superclass(class), asked)
                .list
            {
                self.add(it.id, Doubt::Annotated);
            }
        }
    }

    /// Every method of a class that an annotation names, except a private one, may be called by what reads the annotation.
    fn of_annotations(&mut self) {
        for (file, it) in self.world.files.iter().enumerate() {
            let at = At {
                file: Some(file as u32),
                class: None,
                method: None,
                header_of: None,
            };
            for ty in &it.unit.named_by_annotations {
                let Ty::Class(class, _) = self.world.resolve(ty, &at) else {
                    continue;
                };
                for (index, method) in self.world.decl(class).methods.iter().enumerate() {
                    let index = index as u32;
                    if !method.mods.has(Mods::PRIVATE) {
                        self.add(MethodId { class, index }, Doubt::Annotated);
                    }
                }
            }
        }
    }
}

/// Of an annotated type, what the reader of the annotation calls: a constructor and the setters of an object that it
/// builds, and every method that a generated implementation of an interface or of an abstract class inherits.
fn is_read_by_a_framework(decl: &TypeDecl, method: &Method) -> bool {
    let is_extended = decl.kind == TypeKind::Interface || decl.mods.has(Mods::ABSTRACT);
    let is_setter = method.name.starts_with("set") && method.params.len() == 1;
    decl.mods.has(Mods::MARKED)
        && !method.mods.has(Mods::PRIVATE)
        && (is_extended || is_setter || &*method.name == CONSTRUCTOR)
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

//! The methods that the code of an annotation processor calls.
//!
//! A processor reads the types that carry an annotation, and the types that their signatures name
//! (`javax.annotation.processing`, `javax.lang.model.element`). The class that it writes for an interface or an abstract
//! class has nothing else to work with: it takes the parameters apart and makes the result, by the constructors, the
//! factories and the properties of their classes (JavaBeans 1.01 §8.3), and so on for the class of each property. The
//! same holds of a framework that does so when the program runs. No source shows these calls.
use super::doubts::Doubts;
use super::members::Asked;
use super::types::{ClassId, MethodId, Ty};
use crate::graph_store::java_units::Doubt;
use crate::java_unit::{Method, Mods, Prim, TypeDecl, TypeKind, TypeRef, CONSTRUCTOR};
use std::collections::HashSet;

/// What the code that a processor writes does with the values of a class.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    /// The class carries the annotation: its properties are read and set, and its constructor is called.
    Declared,
    /// A signature names it: a value may also come from a factory, or from a builder.
    Named,
}

/// What the code written for a class calls on the value of each property.
const OF_ALL: [&str; 4] = ["equals", "hashCode", "toString", "compareTo"];

impl Doubts<'_, '_> {
    /// Every method that the code written for an annotated type may call.
    pub(super) fn of_generators(&mut self) {
        let mut open: Vec<ClassId> = Vec::new();
        let mut seen: HashSet<ClassId> = HashSet::new();
        for class in (0..self.world.file_of.len() as u32).map(ClassId) {
            let decl = self.world.decl(class);
            if !decl.mods.has(Mods::MARKED) {
                continue;
            }
            self.properties(class, Use::Declared);
            if is_unfinished(decl) {
                self.inherited(class);
                self.named_in_signatures(class, &mut open);
            }
        }
        while let Some(class) = open.pop() {
            if self.world.is_project(class) && seen.insert(class) {
                open.extend(self.properties(class, Use::Named));
            }
        }
    }

    /// Every method that `class` declares or inherits, except the private ones: the class written for it calls those it
    /// needs.
    pub(super) fn inherited(&mut self, class: ClassId) {
        let world = self.world;
        for (above, _) in &world.ancestry(class).all {
            if !self.asked.insert((*above, "")) {
                continue;
            }
            for (index, method) in world.decl(*above).methods.iter().enumerate() {
                if !method.mods.has(Mods::PRIVATE) {
                    let id = MethodId {
                        class: *above,
                        index: index as u32,
                    };
                    self.add(id, Doubt::Annotated);
                }
            }
        }
    }

    /// The classes in the signatures that an implementation of `class` has to fill.
    fn named_in_signatures(&mut self, class: ClassId, found: &mut Vec<ClassId>) {
        for (above, args) in &self.world.ancestry(class).all {
            args.iter().for_each(|it| classes_of(it, found));
            if !self.world.is_project(*above) || !self.asked.insert((*above, "signatures of")) {
                continue;
            }
            let methods = self.world.decl(*above).methods.iter();
            for (method, signature) in methods.zip(self.world.signatures(*above)) {
                if method.mods.has(Mods::ABSTRACT) {
                    let all = signature.params.iter().chain([&signature.result]);
                    all.for_each(|it| classes_of(it, found));
                }
            }
        }
    }

    /// Doubts the properties and the makers of a class, and gives the classes that they lead to.
    fn properties(&mut self, class: ClassId, by: Use) -> Vec<ClassId> {
        let world = self.world;
        let mut found = Vec::new();
        for (above, _) in &world.ancestry(class).all {
            let is_own = *above == class;
            let asked = match (by, is_own) {
                (Use::Declared, true) => "properties of",
                (Use::Declared, false) => "properties under",
                (Use::Named, true) => "values of",
                (Use::Named, false) => "values under",
            };
            if !world.is_project(*above) || !self.asked.insert((*above, asked)) {
                continue;
            }
            let decl = world.decl(*above);
            // A field that is not private is a property too, and Lombok may write the accessors of any other.
            for it in decl.fields.iter().filter(|it| !it.mods.has(Mods::STATIC)) {
                let asked = Asked::of_itself(&it.name, *above);
                if let Some(field) = world.field(*above, &std::sync::Arc::from([]), asked) {
                    classes_of(&field.ty, &mut found);
                }
            }
            let methods = decl.methods.iter().zip(world.signatures(*above));
            for (index, (method, signature)) in methods.enumerate() {
                if !serves(decl, method, by) || is_maker(method) && !is_own {
                    continue;
                }
                let id = MethodId {
                    class: *above,
                    index: index as u32,
                };
                self.add(id, Doubt::Annotated);
                let all = signature.params.iter().chain([&signature.result]);
                all.for_each(|it| classes_of(it, &mut found));
            }
        }
        found
    }
}

/// Whether some class has to implement it.
fn is_unfinished(decl: &TypeDecl) -> bool {
    decl.kind == TypeKind::Interface || decl.mods.has(Mods::ABSTRACT)
}

/// A constructor, or a static method that gives an object without a value: `builder()`.
fn is_maker(method: &Method) -> bool {
    *method.name == *CONSTRUCTOR || method.mods.has(Mods::STATIC)
}

/// Whether the values of a class are read, set or made by this method.
fn serves(decl: &TypeDecl, method: &Method, by: Use) -> bool {
    if method.mods.has(Mods::PRIVATE) || decl.kind == TypeKind::Enum {
        return false;
    }
    if *method.name == *CONSTRUCTOR {
        return true;
    }
    let after = |prefix| {
        method
            .name
            .strip_prefix(prefix)
            .is_some_and(|it: &str| !it.starts_with(char::is_lowercase))
    };
    let gives_nothing = method.result == TypeRef::Prim(Prim::Void);
    let is_field = decl.fields.iter().any(|it| it.name == method.name);
    match (method.mods.has(Mods::STATIC), method.params.len()) {
        (true, 0) => by == Use::Named && !gives_nothing,
        (true, _) => false,
        (false, 0) if by == Use::Named && is_a_builder(decl) => !gives_nothing,
        (false, 0) => {
            !gives_nothing && (after("get") || after("is") || after("has") || is_field)
                || by == Use::Named && OF_ALL.contains(&&*method.name)
        }
        (false, 1) => {
            after("set")
                || by == Use::Named && OF_ALL.contains(&&*method.name)
                || is_field
                || by == Use::Named && (after("add") || gives_itself(decl, method))
        }
        _ => false,
    }
}

/// A method that sets a value and gives the object back.
fn gives_itself(decl: &TypeDecl, method: &Method) -> bool {
    matches!(&method.result, TypeRef::Named(it) if it.last().is_some_and(|it| it.0 == decl.name))
}

/// A class with such methods.
fn is_a_builder(decl: &TypeDecl) -> bool {
    let sets =
        |it: &Method| it.params.len() == 1 && !it.mods.has(Mods::STATIC) && gives_itself(decl, it);
    decl.methods.iter().any(sets)
}

/// The classes that a type names, its arguments and its elements included.
fn classes_of(ty: &Ty, found: &mut Vec<ClassId>) {
    match ty {
        Ty::Class(id, args) => {
            found.push(*id);
            args.iter().for_each(|it| classes_of(it, found));
        }
        Ty::Outside(_, args) | Ty::Near(args) | Ty::All(args) => {
            args.iter().for_each(|it| classes_of(it, found));
        }
        Ty::Array(it) | Ty::Extends(it) | Ty::Super(it) => classes_of(it, found),
        _ => {}
    }
}

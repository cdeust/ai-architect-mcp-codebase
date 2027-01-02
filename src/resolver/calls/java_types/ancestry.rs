//! The supertypes of a class (JLS §8.1.4, §8.1.5, §9.1.3).
use super::ages::Release;
use super::names::{At, Locals};
use super::types::{ClassId, Ty};
use super::world::{Ancestry, World};
use crate::java_unit::TypeKind;
use std::sync::Arc;

/// A policy value: the nesting of names and supertypes past which a class is read as one of unknown supertypes, so that a
/// cycle, which no compiler accepts, ends.
const DEEPEST: usize = 64;

/// The supertypes that a class keeps of each kind, those with a source and those without: each class copies the list of
/// the one above, so that a long chain would take the square of its length. The farthest are left out, and one that is
/// not known stands for them.
/// source: a policy value. The most is 34 in twelve public applications (1 January 2027); with a chain of 8,000 classes
/// the process took 2,146 MB without a bound, and 378 MB before this resolver.
const WIDEST: usize = 256;

/// A supertype, with its arguments in the variables of the class below.
type Above = (ClassId, Arc<[Ty]>);

/// Computes the ancestry of a class of the project, and first those of its supertypes. Sequential: the resolution of the
/// name of a supertype may read the ancestry of an enclosing class.
pub(super) fn fill(world: &World, class: ClassId) {
    let mut open = Vec::new();
    of(world, class, &mut open);
}

impl World<'_> {
    pub(super) fn ancestry(&self, class: ClassId) -> &Ancestry {
        const NONE: Ancestry = Ancestry {
            all: Vec::new(),
            outside: Vec::new(),
            late: Vec::new(),
            is_cut: false,
        };
        static EMPTY: Ancestry = NONE;
        if let Some(found) = self.facts[class.0 as usize].ancestry.get() {
            return found;
        }
        if self.is_project(class) {
            // Asked while it is computed: a cycle, or the name of a supertype of an enclosing class.
            return &EMPTY;
        }
        of(self, class, &mut Vec::new());
        self.facts[class.0 as usize]
            .ancestry
            .get()
            .unwrap_or(&EMPTY)
    }

    /// The arguments with which `class` is a `target`, in the variables of `class`.
    pub(super) fn ancestor(&self, class: ClassId, target: ClassId) -> Option<&Arc<[Ty]>> {
        let all = self.ancestry(class).all.iter();
        let mut found = all.filter(|it| self.is_same(it.0, target));
        found.next().map(|it| &it.1)
    }

    /// The arguments with which a type is a `target`; empty when they are erased.
    pub(super) fn as_super(&self, ty: &Ty, target: ClassId) -> Option<Vec<Ty>> {
        match ty {
            Ty::Class(id, args) => {
                let with = self.ancestor(*id, target)?;
                if args.is_empty() && !self.decl(*id).params.is_empty() {
                    return Some(Vec::new());
                }
                Some(with.iter().map(|it| it.with_args(*id, args)).collect())
            }
            Ty::Var(var) => {
                let bounds = self.var_bounds(*var);
                let bounds = bounds.iter().take_while(|_| super::fuel::spend(1));
                bounds.into_iter().find_map(|it| self.as_super(it, target))
            }
            Ty::All(list) => list.iter().find_map(|it| self.as_super(it, target)),
            Ty::Extends(it) => self.as_super(it, target),
            _ => None,
        }
    }

    /// The superclass of a class, as it is written.
    pub(super) fn superclass(&self, class: ClassId) -> Ty {
        let found = self.facts[class.0 as usize].superclass.get_or_init(|| {
            let mut supers = self.direct(class).into_iter();
            let is_class = |it: &Ty| !matches!(it, Ty::Class(id, _) if self.is_interface(*id));
            supers.find(is_class).unwrap_or_else(|| self.object.clone())
        });
        found.clone()
    }

    /// The direct supertypes, superclass first.
    pub(super) fn direct(&self, class: ClassId) -> Vec<Ty> {
        let decl = self.decl(class);
        let at = At {
            file: self.file(class),
            class: self.parent(class),
            method: decl.within,
            header_of: Some(class),
            locals: Locals::At(Some(decl.at)),
        };
        let written = decl.extends.iter().chain(&decl.implements);
        let mut found: Vec<Ty> = written.map(|it| self.resolve(it, &at)).collect();
        match decl.kind {
            TypeKind::Enum => {
                let own = Arc::new([Ty::plain(class)]);
                if let Some(base) = self.find("java.lang.Enum", 0) {
                    found.insert(0, Ty::Class(base, own));
                }
            }
            TypeKind::Record => found.insert(0, self.named("java.lang.Record")),
            TypeKind::Annotation => found.push(self.named("java.lang.annotation.Annotation")),
            _ => {}
        }
        found
    }
}

fn of(world: &World, class: ClassId, open: &mut Vec<ClassId>) {
    let slot = &world.facts[class.0 as usize].ancestry;
    if slot.get().is_some() || open.contains(&class) || open.len() > DEEPEST {
        return;
    }
    open.push(class);
    // The supertypes of the enclosing classes come first: a member type that they inherit may be named here.
    if let Some(parent) = world.parent(class) {
        of(world, parent, open);
    }
    let direct = world.direct(class);
    for it in &direct {
        if let Ty::Class(id, _) = it {
            of(world, *id, open);
        }
    }
    open.pop();
    let _ = slot.set(merge(world, class, &direct));
}

fn merge(world: &World, class: ClassId, direct: &[Ty]) -> Ancestry {
    let Ty::Class(_, own) = world.this_type(class) else {
        return Ancestry::default();
    };
    let mut found = Ancestry {
        all: vec![(class, own)],
        outside: Vec::new(),
        late: world.late_links(class),
        is_cut: false,
    };
    let decl = world.decl(class);
    // An interface extends no class.
    let of_class = matches!(decl.kind, TypeKind::Class | TypeKind::Anonymous);
    let superclasses = if of_class { decl.extends.len() } else { 0 };
    let mut interfaces = Vec::new();
    for (index, it) in direct.iter().enumerate() {
        let Ty::Class(id, args) = it else {
            found.outside.push(it.clone());
            found.is_cut |= index < superclasses;
            continue;
        };
        let above = world.facts[id.0 as usize].ancestry.get();
        let Some(above) = above else {
            found.outside.push(Ty::Unknown);
            found.is_cut |= index < superclasses;
            continue;
        };
        found.is_cut |= above.is_cut;
        found.late.extend(above.late.iter().copied());
        let raw = args.is_empty() && !world.decl(*id).params.is_empty();
        for (ancestor, its) in &above.all {
            let its: Arc<[Ty]> = if raw {
                Arc::new([])
            } else {
                its.iter().map(|it| it.with_args(*id, args)).collect()
            };
            let list = if world.is_interface(*ancestor) {
                &mut interfaces
            } else {
                &mut found.all
            };
            list.push((*ancestor, its));
        }
        found.outside.extend(above.outside.iter().cloned());
    }
    found.late = first_of_each(std::mem::take(&mut found.late));
    keep_late(world, class, direct, &mut found.late);
    found.all.append(&mut last_of_each(interfaces));
    close(world, class, &mut found);
    found
}

/// Each supertype once, with the first release in which one of the ways to it is there: a diamond of interfaces has many
/// ways to the same one.
fn first_of_each(links: Vec<(ClassId, Release)>) -> Vec<(ClassId, Release)> {
    let mut first = std::collections::BTreeMap::new();
    for (above, release) in links {
        let least = first.entry(above).or_insert(release);
        *least = release.min(*least);
    }
    first.into_iter().collect()
}

/// Keeps the links of a class of the project that none of its direct supertypes gives in every release.
fn keep_late(world: &World, class: ClassId, direct: &[Ty], links: &mut Vec<(ClassId, Release)>) {
    if links.is_empty() || !world.is_project(class) {
        return;
    }
    let of = |it: &Ty| match it {
        Ty::Class(id, _) => Some(world.ancestry(*id)),
        _ => None,
    };
    let above: Vec<&Ancestry> = direct.iter().filter_map(of).collect();
    let is_late = |above: &Ancestry, id: ClassId| above.late.iter().any(|it| it.0 == id);
    let has = |above: &Ancestry, id: ClassId| above.all.iter().any(|it| it.0 == id);
    links.retain(|link| {
        !above
            .iter()
            .any(|it| has(it, link.0) && !is_late(it, link.0))
    });
}

/// Each interface once, where it stands last: below it stands every interface that extends it, whatever the order of
/// `implements`, and a default method of these overrides its own (JLS §8.4.8, §9.4.1.1).
fn last_of_each(mut all: Vec<Above>) -> Vec<Above> {
    let mut seen = std::collections::HashSet::new();
    all.reverse();
    all.retain(|it| seen.insert(it.0));
    all.reverse();
    all
}

/// Puts `Object` at the end, leaves each class once, and no more of them than a class may keep.
fn close(world: &World, class: ClassId, found: &mut Ancestry) {
    let object = match &world.object {
        Ty::Class(object, none) if *object != class => Some((*object, none.clone())),
        _ => None,
    };
    let mut seen = std::collections::HashSet::new();
    // Object comes last: an interface declares its public members again (JLS §9.2).
    seen.extend(object.iter().map(|it| it.0));
    found.all.retain(|it| seen.insert(it.0));
    if found.all.len() > WIDEST || found.outside.len() > WIDEST {
        found.all.truncate(WIDEST);
        found.outside.truncate(WIDEST - 1);
        found.outside.push(Ty::Unknown);
        found.is_cut = true;
    }
    found.all.extend(object);
}

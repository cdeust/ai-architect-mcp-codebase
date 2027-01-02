//! Functional interfaces (JLS §9.8, §9.9).
use super::relate::{Fit, Relation};
use super::types::{ClassId, Ty};
use super::world::{Signature, World};
use crate::java_unit::{Method, Mods};
use std::collections::HashMap;

/// The one abstract method of a functional interface, in the variables of the interface.
#[derive(Debug, Clone)]
pub(super) struct Function {
    pub(super) params: Vec<Ty>,
    pub(super) result: Ty,
    /// False when these types come from a choice, or from a value, that is only likely.
    pub(super) sure: bool,
}

/// The function of a functional interface, and that of its raw type: the erasure of what the method declares where it is
/// declared, a bound of a parameter included (JLS §4.6, §4.8, §9.9).
#[derive(Debug)]
pub(super) struct Functions {
    own: Function,
    raw: Function,
}

/// What the result of another declaration of the same method makes of the one that a function has.
enum Narrowed {
    Kept,
    Taken,
    /// Neither is known to stand for the other.
    Open,
}

impl Function {
    /// Takes the other result when it is the more specific of the two: the function has the one that may stand for all the
    /// others (JLS §8.4.5, §9.9).
    fn narrow(&mut self, world: &World, result: Ty) -> Narrowed {
        let below = |a: &Ty, b: &Ty| Relation::new(world).sub(a, b);
        let (down, up) = (below(&result, &self.result), below(&self.result, &result));
        if up == Fit::Yes || result == self.result {
            return Narrowed::Kept;
        }
        if down == Fit::Yes {
            self.result = result;
            return Narrowed::Taken;
        }
        self.sure = false;
        Narrowed::Open
    }

    /// The function of two interfaces together, `(I & J) () -> ..`.
    fn with(mut self, world: &World, other: Self) -> Self {
        self.sure &= other.sure && world.same_erasure(&self.params, &other.params);
        self.narrow(world, other.result);
        self
    }
}

impl Functions {
    fn narrow(&mut self, world: &World, result: Ty, declared: &Ty) {
        match self.own.narrow(world, result) {
            Narrowed::Kept => {}
            Narrowed::Taken => self.raw.result = world.erased(declared),
            Narrowed::Open => self.raw.sure = false,
        }
    }
}

impl World<'_> {
    /// The function type of `ty`; none for a type that is no functional interface, or that no source shows.
    pub(super) fn function(&self, ty: &Ty) -> Option<Function> {
        match ty {
            Ty::Class(id, args) => {
                let found = self.function_of(*id)?;
                if self.is_raw(*id, args) {
                    return Some(found.raw.clone());
                }
                let found = &found.own;
                let args = self.without_wildcards(*id, args);
                let through = |it: &Ty| self.opened(it.with_args(*id, &args));
                Some(Function {
                    params: found.params.iter().map(through).collect(),
                    result: through(&found.result),
                    sure: found.sure,
                })
            }
            Ty::All(list) => {
                let all = list.iter().filter_map(|it| self.function(it));
                all.reduce(|one, other| one.with(self, other))
            }
            Ty::Extends(it) | Ty::Super(it) => self.function(it),
            _ => None,
        }
    }

    /// JLS §9.9: the parameterization that a wildcard stands for.
    fn without_wildcards(&self, id: ClassId, args: &[Ty]) -> Vec<Ty> {
        let bounds = self.class_bounds(id);
        let args = args.iter().enumerate();
        args.map(|(i, it)| match it {
            Ty::Extends(it) | Ty::Super(it) => (**it).clone(),
            Ty::Any => {
                let bound = bounds.get(i).and_then(|it| it.first());
                bound.unwrap_or(&self.object).clone()
            }
            it => it.clone(),
        })
        .collect()
    }

    fn function_of(&self, id: ClassId) -> Option<&Functions> {
        let slot = &self.facts[id.0 as usize].function;
        if slot.get().is_none() {
            let _ = slot.set(super::fuel::once(|| self.find_function(id)));
        }
        slot.get().and_then(Option::as_ref)
    }

    fn find_function(&self, id: ClassId) -> Option<Functions> {
        let ancestry = self.ancestry(id);
        if !self.is_interface(id) || !ancestry.outside.is_empty() {
            return None;
        }
        let mut finder = Finder {
            world: self,
            found: None,
            concrete: HashMap::new(),
            steps: 0,
        };
        for (class, args) in &ancestry.all {
            if Ty::plain(*class) == self.object {
                continue;
            }
            let signatures = self.signatures(*class);
            for (method, signature) in self.decl(*class).methods.iter().zip(signatures) {
                if !finder.takes((*class, args), method, signature) {
                    return None;
                }
            }
        }
        finder.found.map(|it| it.1)
    }

    fn same_erasure(&self, a: &[Ty], b: &[Ty]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| self.erases_to(a, b))
    }

    /// An interface declares again a public method of `Object` without making it a part of its function (JLS §9.8).
    fn is_of_object(&self, name: &str, params: &[Ty]) -> bool {
        let Ty::Class(object, _) = &self.object else {
            return false;
        };
        let methods = self.decl(*object).methods.iter();
        let mut same = methods.zip(self.signatures(*object));
        same.any(|(method, signature)| {
            method.name.as_ref() == name
                && method.mods.has(Mods::PUBLIC)
                && self.same_erasure(&signature.params, params)
        })
    }
}

/// How many methods, and comparisons of two of one name, the function of an interface may ask. Past them it has none that is
/// known.
/// source: a policy value: `java.util.Comparator`, among the widest of the API, has 18 methods.
const MOST_STEPS: usize = 1 << 14;

/// The search of the abstract method of an interface, among its methods and those that it inherits.
struct Finder<'w, 'a> {
    world: &'w World<'a>,
    found: Option<(&'w str, Functions)>,
    concrete: HashMap<&'w str, Vec<Vec<Ty>>>,
    steps: usize,
}

impl<'w> Finder<'w, '_> {
    /// Reads one more method. False when the interface has no function.
    fn takes(&mut self, of: (ClassId, &[Ty]), method: &'w Method, has: &Signature) -> bool {
        let (name, world) = (method.name.as_ref(), self.world);
        if method.mods.has(Mods::STATIC.with(Mods::PRIVATE)) {
            return true;
        }
        let before = self.concrete.get(name).map_or(&[][..], Vec::as_slice);
        self.steps += 1 + before.len();
        if self.steps > MOST_STEPS {
            return false;
        }
        let here = |it: &Ty| it.with_args(of.0, of.1);
        let params: Vec<Ty> = has.params.iter().map(here).collect();
        let same = |other: &Vec<Ty>| world.same_erasure(other, &params);
        if world.is_of_object(name, &params) || before.iter().any(same) {
            return true;
        }
        let again = self.found.as_mut().filter(|it| it.0 == name);
        if let Some((_, it)) = again.filter(|it| same(&it.1.own.params)) {
            if method.mods.has(Mods::ABSTRACT) {
                it.narrow(world, here(&has.result), &has.result);
            }
            return true;
        }
        if !method.mods.has(Mods::ABSTRACT) {
            self.concrete.entry(name).or_default().push(params);
            return true;
        }
        // Two of them make no function.
        if self.found.is_some() {
            return false;
        }
        let raw = Function {
            params: has.params.iter().map(|it| world.erased(it)).collect(),
            result: world.erased(&has.result),
            sure: true,
        };
        // An interface that extends the raw type has the function of it.
        let own = if world.is_raw(of.0, of.1) {
            raw.clone()
        } else {
            Function {
                params,
                result: here(&has.result),
                sure: true,
            }
        };
        self.found = Some((name, Functions { own, raw }));
        true
    }
}

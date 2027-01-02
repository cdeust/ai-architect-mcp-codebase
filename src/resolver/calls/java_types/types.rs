//! The types of the resolver (JLS §4), and the substitution of their variables.
use super::paths::Path;
use crate::java_unit::Prim;
use std::sync::Arc;

/// A class or an interface that a source shows: of the project, or of the Java API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct ClassId(pub(super) u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct MethodId {
    pub(super) class: ClassId,
    pub(super) index: u32,
}

/// A declared type variable (JLS §4.4): that of a class, or of one of its methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct VarId {
    pub(super) class: ClassId,
    pub(super) method: Option<u32>,
    pub(super) index: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ty {
    Prim(Prim),
    Null,
    /// The arguments are empty for a class without parameters and for a raw type (JLS §4.8).
    Class(ClassId, Arc<[Ty]>),
    /// A class that no source shows, by its full name.
    Outside(Path, Arc<[Ty]>),
    Array(Arc<Ty>),
    Var(VarId),
    /// An inference variable of the call being resolved (JLS §18.1.1).
    Infer(u32),
    /// `? extends T`, and `?` as `? extends Object`.
    Extends(Arc<Ty>),
    Super(Arc<Ty>),
    Any,
    /// An intersection (JLS §4.9).
    All(Arc<[Ty]>),
    /// The type of a generic call that nothing written fixes: any reference type fits.
    Free,
    /// What this resolver does not know. It proves nothing, and refutes nothing.
    Unknown,
    /// As unknown, but reached through these classes of the project: the type arguments of a library type, whose methods
    /// often give a value of one of them. It proves nothing either.
    Near(Arc<[Ty]>),
}

/// The most parts that a type may have, itself and those of its arguments counted each time that they stand in it: a few
/// statements double them (`var b = Map.of(a, a)`), and every walk over a type meets each of them.
/// source: a policy value, far over what real code writes: the largest has 13 parts over the sources of twelve public
/// applications (1 January 2027).
const LARGEST: usize = 256;

impl Ty {
    pub(super) const VOID: Ty = Ty::Prim(Prim::Void);
    pub(super) const BOOLEAN: Ty = Ty::Prim(Prim::Boolean);
    pub(super) const INT: Ty = Ty::Prim(Prim::Int);

    pub(super) fn plain(class: ClassId) -> Ty {
        Ty::Class(class, Arc::new([]))
    }

    pub(super) fn array_of(element: Ty) -> Ty {
        Ty::Array(Arc::new(element))
    }

    pub(super) fn is_known(&self) -> bool {
        !matches!(self, Ty::Unknown | Ty::Near(_))
    }

    pub(super) fn is_near(&self) -> bool {
        matches!(self, Ty::Near(list) if !list.is_empty())
    }

    /// The class of that full name, which no source shows.
    pub(super) fn outside(name: Path) -> Ty {
        Ty::Outside(name, Arc::new([]))
    }

    pub(super) fn is_void(&self) -> bool {
        *self == Ty::VOID
    }

    /// The parts of a type, one level down.
    pub(super) fn parts(&self) -> &[Ty] {
        match self {
            Ty::Class(_, args) | Ty::Outside(_, args) | Ty::Near(args) => args,
            Ty::All(list) => list,
            Ty::Array(it) | Ty::Extends(it) | Ty::Super(it) => std::slice::from_ref(it),
            _ => &[],
        }
    }

    pub(super) fn any(&self, holds: &dyn Fn(&Ty) -> bool) -> bool {
        holds(self) || self.parts().iter().any(|it| it.any(holds))
    }

    pub(super) fn has_infer(&self) -> bool {
        self.any(&|it| matches!(it, Ty::Infer(_)))
    }

    /// How many types it is made of, itself among them.
    pub(super) fn size(&self) -> usize {
        1 + self.parts().iter().map(Ty::size).sum::<usize>()
    }

    /// The type itself, or nothing known for one past [`LARGEST`].
    pub(super) fn bounded(self) -> Ty {
        if self.takes_within(&mut LARGEST.clone()) {
            self
        } else {
            Ty::Unknown
        }
    }

    /// Takes the parts of the type from `left`, and stops when there are no more: the parts that a type shares count each
    /// time, as each walk over the type meets them.
    fn takes_within(&self, left: &mut usize) -> bool {
        let Some(rest) = left.checked_sub(1) else {
            return false;
        };
        *left = rest;
        self.parts().iter().all(|it| it.takes_within(left))
    }

    /// The type with each variable and each inference variable replaced by what `of` gives for it. Every type that is made
    /// of others is made here, and none grows past [`LARGEST`].
    pub(super) fn map(&self, of: &dyn Fn(&Ty) -> Option<Ty>) -> Ty {
        self.replaced(of, &mut LARGEST.clone())
            .unwrap_or(Ty::Unknown)
    }

    /// Nothing when the result takes more than `left`.
    fn replaced(&self, of: &dyn Fn(&Ty) -> Option<Ty>, left: &mut usize) -> Option<Ty> {
        if let Some(found) = of(self) {
            return found.takes_within(left).then_some(found);
        }
        *left = left.checked_sub(1)?;
        let mut one = |it: &Ty| it.replaced(of, left);
        Some(match self {
            Ty::Class(id, args) if !args.is_empty() => Ty::Class(*id, each(args, one)?),
            Ty::Outside(name, args) if !args.is_empty() => Ty::Outside(*name, each(args, one)?),
            Ty::Near(parts) => Ty::Near(each(parts, one)?),
            Ty::All(parts) => Ty::All(each(parts, one)?),
            Ty::Array(it) => match one(it)? {
                // An array of `? extends T` is read as one of `T`.
                Ty::Extends(it) => Ty::Array(it),
                it => Ty::array_of(it),
            },
            // A wildcard put into a wildcard stays one wildcard.
            Ty::Extends(it) => match one(it)? {
                Ty::Extends(it) => Ty::Extends(it),
                Ty::Super(_) | Ty::Any => Ty::Any,
                it => Ty::Extends(Arc::new(it)),
            },
            Ty::Super(it) => match one(it)? {
                Ty::Extends(it) | Ty::Super(it) => Ty::Super(it),
                Ty::Any => Ty::Any,
                it => Ty::Super(Arc::new(it)),
            },
            _ => self.clone(),
        })
    }

    /// The type of a member of `class`, seen from elsewhere. An inner class names the variables of the classes around it
    /// (JLS §8.1.3), and the type of a value keeps no argument for these: what they stand for is not known.
    pub(super) fn without_outer(&self, class: ClassId) -> Ty {
        let is_outer =
            |it: &Ty| matches!(it, Ty::Var(var) if var.method.is_none() && var.class != class);
        self.map(&|it| is_outer(it).then_some(Ty::Unknown))
    }

    /// Whether the type of a parameter names, within another type, a variable of `class` whose argument is a wildcard. What
    /// stands there is the capture of the wildcard, like no other type (JLS §5.1.10), and [`Ty::with_args`] writes its bound.
    /// The bound says the same below `? super` alone, when it is an upper one.
    pub(super) fn names_a_capture(&self, class: ClassId, args: &[Ty]) -> bool {
        let is_below = matches!(self, Ty::Super(_));
        self.parts().iter().any(|it| match it {
            Ty::Var(var) if var.class == class && var.method.is_none() => {
                match args.get(var.index as usize) {
                    Some(Ty::Extends(_) | Ty::Any) => !is_below,
                    Some(Ty::Super(_)) => true,
                    _ => false,
                }
            }
            it => it.names_a_capture(class, args),
        })
    }

    /// The members of a class seen through the arguments of `Ty::Class(class, args)`. The members of a raw type lose
    /// their variables (JLS §4.8): the caller gives the erased arguments.
    pub(super) fn with_args(&self, class: ClassId, args: &[Ty]) -> Ty {
        if args.is_empty() {
            return self.clone();
        }
        self.map(&|it| match it {
            Ty::Var(var) if var.class == class && var.method.is_none() => {
                Some(args.get(var.index as usize).cloned().unwrap_or(Ty::Unknown))
            }
            _ => None,
        })
    }
}

fn each(list: &[Ty], one: impl FnMut(&Ty) -> Option<Ty>) -> Option<Arc<[Ty]>> {
    list.iter().map(one).collect()
}

/// The value of a primitive type once boxed (JLS §5.1.7).
pub(super) fn box_name(prim: Prim) -> &'static str {
    match prim {
        Prim::Boolean => "java.lang.Boolean",
        Prim::Byte => "java.lang.Byte",
        Prim::Short => "java.lang.Short",
        Prim::Char => "java.lang.Character",
        Prim::Int => "java.lang.Integer",
        Prim::Long => "java.lang.Long",
        Prim::Float => "java.lang.Float",
        Prim::Double => "java.lang.Double",
        Prim::Void => "java.lang.Void",
    }
}

pub(super) const BOXED: [Prim; 8] = [
    Prim::Boolean,
    Prim::Byte,
    Prim::Short,
    Prim::Char,
    Prim::Int,
    Prim::Long,
    Prim::Float,
    Prim::Double,
];

/// Identity and widening of primitive types (JLS §5.1.1, §5.1.2).
pub(super) fn widens(from: Prim, to: Prim) -> bool {
    use Prim::*;
    let rank = |it| match it {
        Byte => 1,
        Short => 2,
        Int => 3,
        Long => 4,
        Float => 5,
        Double => 6,
        _ => 0,
    };
    match (from, to) {
        (a, b) if a == b => true,
        (Char, b) => rank(b) >= rank(Int),
        (a, b) => rank(a) > 0 && rank(b) > rank(a),
    }
}

/// Binary numeric promotion (JLS §5.6).
pub(super) fn promoted(a: Prim, b: Prim) -> Prim {
    use Prim::*;
    [Double, Float, Long]
        .into_iter()
        .find(|it| a == *it || b == *it)
        .unwrap_or(Int)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_primitive_widens_as_the_specification_lists() {
        assert!(widens(Prim::Byte, Prim::Short) && widens(Prim::Char, Prim::Int));
        assert!(widens(Prim::Int, Prim::Long) && widens(Prim::Long, Prim::Float));
        assert!(!widens(Prim::Byte, Prim::Char) && !widens(Prim::Short, Prim::Char));
        assert!(!widens(Prim::Long, Prim::Int) && !widens(Prim::Boolean, Prim::Int));
    }

    #[test]
    fn a_wildcard_inside_a_wildcard_is_one_wildcard() {
        let var = Ty::Infer(0);
        let bound = Ty::Extends(Arc::new(Ty::INT));
        let put = |ty: Ty| ty.map(&|it| (*it == var).then(|| bound.clone()));
        assert_eq!(put(Ty::Extends(Arc::new(Ty::Infer(0)))), bound);
        let lower = put(Ty::Super(Arc::new(Ty::Infer(0))));
        assert_eq!(lower, Ty::Super(Arc::new(Ty::INT)));
    }
}

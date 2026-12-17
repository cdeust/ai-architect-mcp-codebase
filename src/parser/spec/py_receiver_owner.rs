//! Decide the declaring class of a method from the file's cached facts.
//! The complete eligibility rules are documented in the parent module.

use super::{within, ClassFacts, FileFacts, Member};
use std::collections::HashSet;

/// Where a name occurrence lies relative to the owning class namespace.
#[derive(Clone, Copy)]
pub(super) enum ClassPosition {
    Direct,
    Indirect,
    /// An expression evaluated in the enclosing class, such as a method
    /// default or an eager return annotation. Parameters are not bindings
    /// here; assignment-expression targets can be (Python 3.13).
    Expression,
}

impl ClassPosition {
    pub(super) fn nested(self) -> Self {
        match self {
            Self::Expression => Self::Expression,
            _ => Self::Indirect,
        }
    }

    pub(super) fn member(self, parent: &str, field: Option<&str>) -> Option<Member> {
        match (self, parent, field) {
            (Self::Direct, "function_definition", Some("name")) => Some(Member::Method),
            (Self::Expression, "named_expression", Some("name")) => Some(Member::Other),
            (Self::Expression, _, _) => None,
            _ => Some(Member::Other),
        }
    }
}

/// Names whose binding on a class or one of its bases means `T(..)` may not
/// build a plain instance of `T`, or `x.m` may not reach `T.m`.
/// source: Python data model, sections 3.3.1 (`__new__`) and 3.3.2
/// (`__getattribute__`).
pub(super) const INSTANCE_HOOKS: &[&str] = &["__new__", "__getattribute__"];

/// The attribute whose assignment changes an instance's class.
/// source: Python data model, section 3.2 ("Special attributes").
const CLASS_ATTRIBUTE: &str = "__class__";

/// The class attribute whose names become slot descriptors of that class,
/// shadowing a method of the same name on a base.
/// source: Python data model, section 3.3.2.4 ("__slots__").
const SLOTS: &str = "__slots__";

/// True when `name` is a private name, rewritten by the compiler to
/// `_<Class>__name` inside a class body: two leading underscores and not two
/// trailing ones. The rewrite depends on the class the CALL is written in,
/// which `T`'s own body does not tell.
/// source: Python reference, section 6.2.1.1 ("Private name mangling").
pub(super) fn is_mangled(name: &str) -> bool {
    name.starts_with("__") && !name.ends_with("__")
}

impl FileFacts {
    /// The class `O` whose own `m` the call `ty(..).m` reaches, when `ty(..)`
    /// builds a plain instance of `ty` and one class of `ty`'s chain binds
    /// `m` once. See the module header.
    ///
    /// postcondition: `Some(ty)` when `ty`'s body binds `m` once; `Some(O)`
    /// for the one ancestor `O` binding `m` when `ty`'s body does not;
    /// `None` for a hooked, decorated or unseen chain, a written attribute
    /// `m` or `__class__`, a private (mangled) `m`, an inherited `m` on a
    /// chain that declares `__slots__`, or when no class or several bind `m`.
    pub(super) fn cached_method_owner(&self, ty: &str, m: &str) -> Option<String> {
        let key = (ty.to_string(), m.to_string());
        if let Some(owner) = self.owners.borrow().get(&key) {
            return owner.clone();
        }
        let owner = self.method_owner(ty, m).map(str::to_string);
        self.owners.borrow_mut().insert(key, owner.clone());
        owner
    }

    /// Only bindings of the class itself, not variables inside its methods.
    fn members(&self, class: &ClassFacts, name: &str) -> impl Iterator<Item = Member> + '_ {
        within(self.occurrences(name), class.span)
            .iter()
            .filter_map(|o| o.member)
    }

    /// True for one method, false for no binding, unknown otherwise.
    fn declares_method(&self, class: &ClassFacts, m: &str) -> Option<bool> {
        let mut members = self.members(class, m);
        match (members.next(), members.next()) {
            (None, _) => Some(false),
            (Some(Member::Method), None) => Some(true),
            _ => None,
        }
    }

    fn method_owner<'f>(&'f self, ty: &'f str, m: &str) -> Option<&'f str> {
        if is_mangled(m)
            || self.attribute_writes.contains(m)
            || self.attribute_writes.contains(CLASS_ATTRIBUTE)
        {
            return None;
        }
        let own = self.sole_class(ty)?;
        let chain = self.plain_chain(ty)?;
        if self.declares_method(own, m)? {
            return Some(ty);
        }
        // `ty` does not bind `m`: exactly one ancestor binds it, exactly once,
        // and no class of the chain declares slots, whose descriptors could
        // shadow it (the slot names are strings, not occurrences of `m`).
        let slotted = chain.iter().any(|&name| {
            self.sole_class(name)
                .is_some_and(|class| self.members(class, SLOTS).next().is_some())
        });
        if slotted {
            return None;
        }
        let mut owner = None;
        for name in chain {
            if name != ty && self.declares_method(self.sole_class(name)?, m)? {
                if owner.is_some() {
                    return None;
                }
                owner = Some(name);
            }
        }
        owner
    }

    /// `ty` and every class on its base chain, when each is a class this file
    /// declares once, undecorated, without a class keyword, and binding no
    /// instance hook; `None` otherwise.
    fn plain_chain<'f>(&'f self, ty: &'f str) -> Option<Vec<&'f str>> {
        let mut chain: Vec<&str> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending = vec![ty];
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                // A diamond reaches a class twice; a cycle cannot be a class
                // chain, and Python refuses it at class creation.
                continue;
            }
            chain.push(name);
            let class = self.sole_class(name)?;
            // A class statement of the module evaluates its bases when it
            // runs: a base must be written before it, or the name is a
            // builtin or unbound at that point. Each base is itself checked
            // to be a statement of the module when the walk reaches it.
            if !class.module_level
                || class
                    .bases
                    .iter()
                    .flatten()
                    .filter_map(|base| self.sole_class(base))
                    .any(|base| base.span.0 >= class.span.0)
            {
                return None;
            }
            let hooked = INSTANCE_HOOKS
                .iter()
                .any(|hook| self.members(class, hook).next().is_some());
            if class.decorated || hooked {
                return None;
            }
            pending.extend(class.bases.as_ref()?.iter().map(String::as_str));
        }
        Some(chain)
    }
}

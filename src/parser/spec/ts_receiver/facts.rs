//! What a file states of its names, its calls and its classes, and what a query asks of it.

use std::collections::{HashMap, HashSet};

use super::class_facts::{Base, ClassFacts};
use super::member_write::MemberWrites;
use super::named_import::NamedImports;
use super::syntax::Span;

#[derive(Default)]
pub(super) struct FileFacts {
    pub(super) written_field_keys: HashSet<String>,
    pub(super) unknown_field_write: bool,
    /// Every binding or write of a name in the file, sorted by start byte.
    pub(super) names: HashMap<String, Vec<Occurrence>>,
    pub(super) unknown_binding: bool,
    /// Call node id → (innermost, outermost) enclosing function span. Calls
    /// outside every function are absent.
    pub(super) calls: HashMap<usize, (Span, Span)>,
    /// What the file says of each class it declares by that name.
    pub(super) classes: HashMap<String, Vec<ClassFacts>>,
    pub(super) member_writes: MemberWrites,
    /// Explicit operations on prototypes invalidate the additional inheritance proof.
    pub(super) prototype_observed: bool,
    pub(super) imports: NamedImports,
    pub(super) exported_classes: HashSet<String>,
}

/// One binding or write of a name.
pub(super) struct Occurrence {
    pub(super) start: usize,
    /// Set when the occurrence is the `name` of a `variable_declarator`.
    pub(super) declared: Option<Declared>,
}

/// What `declaration_reaches` and the constructor check need of a declarator.
pub(super) struct Declared {
    pub(super) end_byte: usize,
    /// Byte span of the block that holds the declaration; `None` at the root.
    pub(super) block: Option<Span>,
    /// `T` when the value is `new T(..)` with `T` a plain identifier.
    pub(super) constructor: Option<String>,
}

impl FileFacts {
    /// True when the constructor's name `ty` may not denote the file's class
    /// `ty` at the call: the outermost function enclosing the call binds or
    /// writes it (every enclosing function lies inside that one), or the
    /// program holds more than its one declaration (`Worker = Other`).
    pub(super) fn rebound(&self, ty: &str, outer: Span) -> bool {
        let occurrences = self.names.get(ty).map_or(&[][..], Vec::as_slice);
        self.unknown_binding || occurrences.len() > 1 || !within(occurrences, outer).is_empty()
    }

    pub(super) fn graph_class_name<'a>(&'a self, identity: &'a str) -> &'a str {
        match self.classes.get(identity).map(Vec::as_slice) {
            Some([class]) => &class.graph_name,
            _ => identity,
        }
    }

    /// Owner for the narrow local inheritance case. Existing own-method resolution
    /// stays untouched; only switch to a base that declares one ordinary method.
    /// Call after `instance_method_of` has rejected cycles and unproven bases.
    pub(super) fn inherited_owner<'a>(&'a self, ty: &str, method: &str) -> Option<&'a str> {
        if self.prototype_observed {
            return None;
        }
        let [child] = self.classes.get(ty)?.as_slice() else {
            return None;
        };
        if !child.plain_for_inheritance || child.methods.contains_key(method) {
            return None;
        }
        let Base::Named(first) = &child.base else {
            return None;
        };
        let mut name = first;
        let mut owner = None;
        loop {
            let [class] = self.classes.get(name)?.as_slice() else {
                return None;
            };
            // Even above the nearest declaring prototype, instance initialization
            // can shadow its method. Prove the whole ancestry before using it.
            if !class.plain_for_inheritance || class.statics.contains(method) {
                return None;
            }
            if owner.is_none() {
                if let Some(unique) = class.methods.get(method) {
                    if !unique {
                        return None;
                    }
                    owner = Some(class.graph_name.as_str());
                }
            }
            match &class.base {
                Base::Named(parent) => name = parent,
                Base::None => return owner,
                Base::Unknown => return None,
            }
        }
    }

    /// True unless the file's class `ty` makes `new ty(..).m` something other
    /// than an instance method of `ty`'s own chain: `m` is static on `ty`, a
    /// constructor on the chain returns a value, or the chain leaves the file.
    /// A `ty` the file does not declare is true: the resolver's gate binds in
    /// the caller's file only, so it finds no class to bind to.
    pub(super) fn instance_method_of(&self, ty: &str, m: &str) -> bool {
        let Some(own) = self.classes.get(ty) else {
            return true;
        };
        if own.iter().any(|c| c.statics.contains(m)) {
            return false;
        }
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending = vec![ty];
        while let Some(name) = pending.pop() {
            // A cycle, or a base the file does not declare once.
            if !seen.insert(name) || (name != ty && self.names.get(name).map_or(0, Vec::len) != 1) {
                return false;
            }
            let Some(chain) = self.classes.get(name) else {
                return false;
            };
            for class in chain {
                if class.ctor_returns_value {
                    return false;
                }
                match &class.base {
                    Base::None => {}
                    Base::Named(base) => pending.push(base),
                    Base::Unknown => return false,
                }
            }
        }
        true
    }
}

/// The occurrences that start inside `span` (`occurrences` sorted by start).
pub(super) fn within(occurrences: &[Occurrence], (start, end): Span) -> &[Occurrence] {
    let lo = occurrences.partition_point(|o| o.start < start);
    let hi = occurrences.partition_point(|o| o.start < end);
    &occurrences[lo..hi]
}

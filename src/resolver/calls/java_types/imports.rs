//! The imports of one file (JLS §7.5), by what they are asked: each name of the source asks them.
use crate::java_unit::{Import, Unit};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// How many imports a name may ask: those on demand of a file, or those of one simple name. A name that would ask more is
/// left open.
/// source: a policy value. A package or a class for each is more than one source uses, and a file of 1 MiB can hold 26,000.
const MOST: usize = 128;

#[derive(Default)]
pub(super) struct Imports<'a> {
    single: HashMap<&'a str, Vec<&'a Import>>,
    on_demand: Vec<&'a Import>,
    /// Whether one on demand is that of a package, or of a type, that no source shows.
    pub(super) any_unread: OnceLock<bool>,
}

impl<'a> Imports<'a> {
    pub(super) fn of(unit: &'a Unit) -> Self {
        let mut found = Self::default();
        let mut seen = HashSet::new();
        for it in &unit.imports {
            if !seen.insert((&it.path, it.is_static, it.on_demand)) {
                continue;
            }
            if it.on_demand {
                found.on_demand.push(it);
            } else {
                let name = it.path.rsplit('.').next().unwrap_or(&it.path);
                found.single.entry(name).or_default().push(it);
            }
        }
        found
    }

    /// Those of one type or member of that name; none when there are too many to ask.
    pub(super) fn single(&self, name: &str) -> Option<&[&'a Import]> {
        let all = self.single.get(name).map_or(&[][..], Vec::as_slice);
        (all.len() <= MOST).then_some(all)
    }

    /// Those on demand; none when there are too many to ask.
    pub(super) fn on_demand(&self) -> Option<&[&'a Import]> {
        (self.on_demand.len() <= MOST).then_some(&self.on_demand)
    }

    pub(super) fn all_on_demand(&self) -> &[&'a Import] {
        &self.on_demand
    }
}

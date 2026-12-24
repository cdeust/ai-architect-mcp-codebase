//! The values of a manifest, in the order of their first mention, each once.

use std::collections::HashSet;
use std::hash::Hash;

/// The set answers "already there?" in constant time, so a list of any length costs its length.
#[derive(Debug)]
pub(super) struct FirstSeen<T> {
    values: Vec<T>,
    seen: HashSet<T>,
}

impl<T> Default for FirstSeen<T> {
    fn default() -> Self {
        FirstSeen {
            values: Vec::new(),
            seen: HashSet::new(),
        }
    }
}

impl<T: Clone + Eq + Hash> FirstSeen<T> {
    pub(super) fn add(&mut self, value: T) {
        if self.seen.insert(value.clone()) {
            self.values.push(value);
        }
    }

    pub(super) fn into_values(self) -> Vec<T> {
        self.values
    }
}

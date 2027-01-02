//! The class path of a module of Maven or of Gradle, and what its build file leaves open of it.
use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// A module on the class path of another one.
#[derive(Debug, Clone, Copy)]
pub(super) struct Seen {
    pub(super) place: u32,
    pub(super) doubt: Doubt,
}

/// What a build file leaves open of a dependency, the worst last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Doubt {
    None,
    /// Only the tests of the module see it.
    OfTests,
    /// It may be an artifact that is none of the modules.
    Other,
}

/// The most modules that one sees before its class path counts as unknown: each module keeps its own list.
/// source: a policy value, far over what real builds have: at most 37 build files in one of twelve public applications
/// (1 January 2027). Without a bound, a chain of 8,000 modules took 676 MB.
pub(super) const WIDEST: usize = 1_024;

/// What a build file asks for, by module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Edge {
    pub(super) to: u32,
    pub(super) doubt: Doubt,
    /// It does not go on to the modules that depend on this one.
    pub(super) is_kept: bool,
}

/// What a build file says of the version of a module that a dependency does not write.
#[derive(Debug, Clone, Copy)]
pub(super) struct Given {
    /// It may be another one than that of the module.
    pub(super) doubt: Doubt,
    pub(super) scope: Doubt,
    pub(super) is_kept: bool,
}

/// What one module asks for.
#[derive(Default)]
pub(super) struct Asked {
    /// In their order. Each is one list for all the modules that the same lines serve, with each dependency once.
    pub(super) lists: Vec<Arc<[Edge]>>,
    pub(super) managed: Managed,
}

/// The versions that a module gives to what it asks for, and to what that brings.
#[derive(Default)]
pub(super) struct Managed {
    /// What each build file says, the one that counts first before the others.
    pub(super) layers: Vec<Layer>,
    /// Something was not read, which may give one to any other module.
    pub(super) is_open: bool,
    /// Something takes a module of the project away from what a dependency brings: another artifact may have its classes.
    pub(super) is_cut: bool,
}

/// What one build file gives to every module that inherits from it or imports it.
pub(super) struct Layer {
    pub(super) given: Arc<HashMap<u32, Given>>,
    /// What was not read may give another version before it.
    pub(super) is_open: bool,
}

/// The modules on the class path of one, by their place: its own dependencies first, then those that these bring.
/// source: maven.apache.org, "Introduction to the Dependency Mechanism": the nearest definition, then the first
pub(super) fn class_path(module: u32, direct: &[Option<Asked>]) -> Option<HashMap<u32, Seen>> {
    let own = Seen {
        place: 0,
        doubt: Doubt::None,
    };
    let managed = &direct[module as usize].as_ref()?.managed;
    let mut seen = HashMap::from([(module, own)]);
    let mut open = VecDeque::from([(module, Doubt::None)]);
    // A list that was read with no more doubt than now says nothing new: a dependency keeps its first place, and the least
    // doubt with which it is reached.
    let mut read: HashMap<*const Edge, Doubt> = HashMap::new();
    while let Some((at, doubt)) = open.pop_front() {
        let asked = direct[at as usize].as_ref()?;
        for list in &asked.lists {
            if read.get(&list.as_ptr()).is_some_and(|it| *it <= doubt) {
                continue;
            }
            read.insert(list.as_ptr(), doubt);
            // What a dependency brings that its build file does not say may be anything.
            for it in &**list {
                let is_kept = it.is_kept && at != module;
                let doubt = if is_kept {
                    Doubt::Other
                } else {
                    it.doubt.max(doubt)
                };
                // The module gives their versions to the dependencies of its dependencies too (the same page, "Dependency
                // Management").
                let of_module = (at != module).then(|| managed.doubt(it.to));
                let doubt = of_module.map_or(doubt, |it| doubt.max(it));
                let place = seen.len() as u32;
                match seen.entry(it.to) {
                    Entry::Occupied(mut it) => {
                        let before = it.get().doubt;
                        it.get_mut().doubt = before.min(doubt);
                    }
                    Entry::Vacant(free) => {
                        free.insert(Seen { place, doubt });
                        let is_cut = asked.managed.is_cut;
                        open.push_back((it.to, if is_cut { Doubt::Other } else { doubt }));
                    }
                }
            }
            if seen.len() > WIDEST {
                return None;
            }
        }
    }
    Some(seen)
}

impl Managed {
    /// What is given to this module, and whether something unread may give another version before.
    pub(super) fn get(&self, of: u32) -> Option<(&Given, bool)> {
        let mut layers = self.layers.iter();
        layers.find_map(|it| Some((it.given.get(&of)?, it.is_open)))
    }

    /// What is open of a module that a dependency brings. A version that this one gives counts before the one that the
    /// dependency writes, so what was not read counts too.
    fn doubt(&self, of: u32) -> Doubt {
        match self.get(of) {
            Some((_, true)) => Doubt::Other,
            Some((it, _)) => it.doubt.max(it.scope),
            None if self.is_open => Doubt::Other,
            None => Doubt::None,
        }
    }
}

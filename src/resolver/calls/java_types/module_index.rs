//! The modules of a build by what names them: the coordinates of an artifact for Maven, the path of a directory for Gradle.
//! A build asks for a module as often as it has dependencies, so that no question reads the list of the modules.
use super::class_path::Doubt;
use super::modules::Module;
use crate::java_unit::{module_key, Artifact};
use std::cmp::Ordering;
use std::collections::HashMap;

/// The modules of Maven that have one name, by their group.
#[derive(Default)]
struct Named<'b> {
    all: Same<'b>,
    /// Those whose group is not written, or not as a text.
    open: Same<'b>,
    by_group: HashMap<&'b str, Same<'b>>,
}

/// The first of some modules, and how many they are.
#[derive(Default, Clone, Copy)]
struct Same<'b> {
    first: Option<(&'b Artifact, u32)>,
    count: usize,
}

impl<'b> Same<'b> {
    fn push(&mut self, artifact: &'b Artifact, module: u32) {
        self.first.get_or_insert((artifact, module));
        self.count += 1;
    }
}

#[derive(Default)]
pub(super) struct Artifacts<'b>(HashMap<&'b str, Named<'b>>);

impl<'b> Artifacts<'b> {
    pub(super) fn new(modules: &[Module<'b>]) -> Self {
        let mut found = Artifacts::default();
        for (module, it) in modules.iter().enumerate() {
            let own = it.builds.iter().map(|it| &it.artifact);
            for it in own.filter(|it| !it.name.is_empty()) {
                let named = found.0.entry(&*it.name).or_default();
                named.all.push(it, module as u32);
                if is_open(&it.group) {
                    named.open.push(it, module as u32);
                } else {
                    let same = named.by_group.entry(&*it.group).or_default();
                    same.push(it, module as u32);
                }
            }
        }
        found
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// The module that these coordinates name, and whether they may name an artifact that is none of the modules. None of
    /// them: no module. Nothing at all when several have them.
    pub(super) fn find(&self, it: &Artifact) -> Option<Option<(u32, Doubt)>> {
        let Some(named) = self.0.get(&*it.name) else {
            return Some(None);
        };
        let (first, count) = if is_open(&it.group) {
            (named.all.first, named.all.count)
        } else {
            let same = named.by_group.get(&*it.group).copied();
            let same = same.unwrap_or_default();
            let first = same.first.or(named.open.first);
            (first, same.count + named.open.count)
        };
        let Some((module, index)) = first else {
            return Some(None);
        };
        if count > 1 {
            return None;
        }
        // A dependency without a version takes the one that a build file gives it, and who asks looks whether one does.
        let is_same =
            module.group == it.group && (it.version.is_empty() || module.version == it.version);
        let doubt = if is_same { Doubt::None } else { Doubt::Other };
        Some(Some((index, doubt)))
    }
}

fn is_open(text: &str) -> bool {
    text.is_empty() || text.contains('$')
}

/// The modules by the keys of their directories ([`module_key`]).
pub(super) struct Keys {
    /// In the order of their parts, the modules of one key in that of the build files.
    sorted: Vec<(String, u32)>,
    /// The places in `sorted` of the keys that end with these parts, by the length of the end and its text.
    by_end: HashMap<String, Vec<u32>>,
}

/// What a key names, seen from one module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) module: u32,
    /// Another module may find another one by the same key.
    pub(super) is_near: bool,
}

impl Keys {
    pub(super) fn new(modules: &[Module]) -> Self {
        let keys = modules.iter().map(|it| module_key(it.directory));
        let mut sorted: Vec<(String, u32)> = keys.zip(0..).collect();
        sorted.sort_by(|a, b| by_parts(&a.0, &b.0, usize::MAX).then(a.1.cmp(&b.1)));
        let mut by_end: HashMap<String, Vec<u32>> = HashMap::new();
        for (place, (key, _)) in sorted.iter().enumerate() {
            let starts = key.match_indices('/').map(|it| it.0 + 1);
            for start in starts.chain([0]) {
                match by_end.get_mut(&key[start..]) {
                    Some(places) => places.push(place as u32),
                    None => drop(by_end.insert(key[start..].to_owned(), vec![place as u32])),
                }
            }
        }
        Keys { sorted, by_end }
    }

    /// Whether the key of a module is this one or ends so.
    pub(super) fn has(&self, key: &str) -> bool {
        self.by_end.contains_key(key)
    }

    /// The module of that key: the directory of that path, else the nearest to the key `from` that ends so, as in a build
    /// inside another. None when there is none.
    pub(super) fn find(&self, key: &str, from: &str) -> Option<Found> {
        let places = self.by_end.get(key)?;
        let of = |at: usize| &self.sorted[places[at] as usize];
        // The last of those before a key in the order is the last that has it.
        let whole = places.partition_point(|it| {
            by_parts(&self.sorted[*it as usize].0, key, usize::MAX) != Ordering::Greater
        });
        if let Some(found) = whole.checked_sub(1).map(of).filter(|it| it.0 == key) {
            return Some(Found {
                module: found.1,
                is_near: false,
            });
        }
        // Those that share the most parts with `from` stand around its place.
        let after = places.partition_point(|it| {
            by_parts(&self.sorted[*it as usize].0, from, usize::MAX) == Ordering::Less
        });
        let around = [after.checked_sub(1), Some(after)].into_iter().flatten();
        let around = around.filter(|it| *it < places.len());
        let shared = around.map(|it| shared(&of(it).0, from)).max()?;
        let last = places.partition_point(|it| {
            by_parts(&self.sorted[*it as usize].0, from, shared) != Ordering::Greater
        });
        Some(Found {
            module: of(last.checked_sub(1)?).1,
            is_near: places.len() > 1,
        })
    }
}

/// The order of two keys by their first `count` parts.
fn by_parts(a: &str, b: &str, count: usize) -> Ordering {
    a.split('/').take(count).cmp(b.split('/').take(count))
}

/// How many parts two keys have in common from their start.
fn shared(a: &str, b: &str) -> usize {
    let pairs = a.split('/').zip(b.split('/'));
    pairs.take_while(|(a, b)| a == b).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(directories: &[&str]) -> Keys {
        let of = |it: &&'static str| Module {
            directory: it,
            builds: Vec::new(),
        };
        // The directories of a test live as long as it does.
        let all: Vec<&'static str> = directories
            .iter()
            .map(|it| &*Box::leak(it.to_string().into_boxed_str()))
            .collect();
        Keys::new(&all.iter().map(of).collect::<Vec<_>>())
    }

    /// What the search by order finds is what a look at every key does.
    #[test]
    fn the_nearest_of_each_key_is_found() {
        let parts = ["a", "b", "core"];
        let mut all = vec![String::new()];
        for depth in 0..3 {
            let start = all
                .iter()
                .filter(|it| it.split('/').filter(|it| !it.is_empty()).count() == depth);
            let more: Vec<String> = start
                .flat_map(|it| parts.iter().map(move |part| format!("{it}/{part}")))
                .map(|it| it.trim_start_matches('/').to_owned())
                .collect();
            all.extend(more);
        }
        // Some of the directories have a build file, in no order.
        let some: Vec<&str> = (0..all.len())
            .map(|it| (it * 7) % all.len())
            .filter(|it| it % 3 != 1)
            .map(|it| all[it].as_str())
            .collect();
        let keys = keys(&some);
        for asked in all.iter().filter(|it| !it.is_empty()) {
            for from in &all {
                let ends = some.iter().enumerate().filter(|(_, it)| {
                    let before = it.strip_suffix(asked.as_str());
                    before.is_some_and(|it| it.is_empty() || it.ends_with('/'))
                });
                let near = ends.map(|(i, it)| ((*it == asked.as_str(), shared(it, from)), i));
                let near: Vec<_> = near.collect();
                let best = near.iter().map(|it| it.0).max();
                let found = keys.find(asked, from).map(|it| it.module as usize);
                let is_best =
                    |it: usize| near.iter().any(|(rank, i)| *i == it && Some(*rank) == best);
                assert_eq!(found.is_some(), best.is_some(), "{asked} from {from}");
                assert!(found.is_none_or(is_best), "{asked} from {from}");
            }
        }
    }
}

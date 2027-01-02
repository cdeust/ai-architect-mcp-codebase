//! What the modules of a build of Gradle ask for ([`crate::java_unit::Reach`]).
use super::class_path::{Asked, Doubt, Edge, Managed, WIDEST};
use super::module_index::{Artifacts, Keys};
use super::modules::{above, Lists, Module};
use crate::java_unit::{module_key, of_gradle, BuildFile, Oldest, Reach};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What some build files ask for the same modules, each dependency once.
#[derive(Default)]
struct Asks<'b> {
    uses: Vec<(&'b str, Doubt, bool)>,
    /// They may ask for more.
    is_open: bool,
    is_cut: bool,
    java: Oldest,
    /// The modules that they name, when every module finds the same ones.
    found: OnceCell<Option<Arc<[Edge]>>>,
}

pub(super) struct Gradle<'m, 'b> {
    modules: &'m [Module<'b>],
    by_directory: &'m HashMap<&'b str, u32>,
    keys: &'m Keys,
    /// By module: what its build files say for itself, and for those below.
    own: Vec<Asks<'b>>,
    below: Vec<Asks<'b>>,
    /// What the scripts say that any build file may apply.
    shared: Asks<'b>,
}

impl<'m, 'b> Gradle<'m, 'b> {
    pub(super) fn new(
        modules: &'m [Module<'b>],
        shared: &[&'b BuildFile],
        (by_directory, keys, artifacts): (&'m HashMap<&'b str, u32>, &'m Keys, &Artifacts),
    ) -> Self {
        let excludes = |it: &BuildFile| excludes(it, keys, artifacts);
        let asks = |builds: &[&'b BuildFile], doubt: fn(Reach) -> Option<Doubt>| {
            Asks::of(builds, doubt, excludes)
        };
        let of_all = |doubt| modules.iter().map(|it| asks(&it.builds, doubt)).collect();
        Gradle {
            modules,
            by_directory,
            keys,
            own: of_all(for_itself),
            below: of_all(for_those_below),
            shared: asks(shared, for_any),
        }
    }

    /// The build files that say something of this module, by who writes them, its own first.
    fn around(&self, module: usize) -> impl Iterator<Item = &Asks<'b>> {
        let outer = above(self.modules[module].directory);
        let outer = outer.filter_map(|it| self.by_directory.get(it));
        let outer = outer.map(|it| &self.below[*it as usize]);
        outer.chain([&self.shared])
    }

    /// The modules that one asks for, itself or by the scripts around it, in order; none when it may ask for more.
    pub(super) fn uses(&self, module: usize, lists: &mut Lists) -> Option<Asked> {
        let from = module_key(self.modules[module].directory);
        let mut asked = Asked {
            lists: Vec::new(),
            managed: Managed::default(),
        };
        for asks in [&self.own[module]].into_iter().chain(self.around(module)) {
            if asks.is_open {
                return None;
            }
            asked.managed.is_cut |= asks.is_cut;
            let edges = asks.edges(self.keys, &from, lists)?;
            if !edges.is_empty() {
                asked.lists.push(edges);
            }
        }
        Some(asked)
    }

    /// The oldest release of Java that may compile the sources of a module, when its build says one.
    pub(super) fn release(&self, module: usize) -> Option<u8> {
        let around = self.around(module).map(|it| it.java);
        let around = around.fold(Oldest::default(), Oldest::and);
        of_gradle(self.own[module].java, around)
    }
}

/// What a dependency of a script says of its own module, which one below sees when the script names it.
fn for_itself(reach: Reach) -> Option<Doubt> {
    match reach {
        Reach::Below => None,
        Reach::Open => Some(Doubt::Other),
        Reach::Unclear | Reach::Own | Reach::All => Some(Doubt::None),
    }
}

/// What it says of the modules below.
fn for_those_below(reach: Reach) -> Option<Doubt> {
    match reach {
        Reach::Own => None,
        Reach::Unclear | Reach::Open => Some(Doubt::Other),
        Reach::All | Reach::Below => Some(Doubt::None),
    }
}

/// What it says of any module that applies the script.
fn for_any(reach: Reach) -> Option<Doubt> {
    Some(match reach {
        Reach::Open => Doubt::Other,
        _ => Doubt::None,
    })
}

/// Whether a build file takes a module of the project away from what its dependencies bring.
pub(super) fn excludes(build: &BuildFile, keys: &Keys, artifacts: &Artifacts) -> bool {
    build.excluded.iter().any(|it| {
        let is_any = it.contains(['*', '$']);
        is_any || artifacts.has(it) || keys.has(&module_key(it))
    })
}

impl<'b> Asks<'b> {
    fn of(
        builds: &[&'b BuildFile],
        doubt: fn(Reach) -> Option<Doubt>,
        excludes: impl Fn(&BuildFile) -> bool,
    ) -> Self {
        let mut found = Asks::default();
        let mut seen = HashSet::new();
        for build in builds {
            found.is_open |= build.is_open;
            found.is_cut |= excludes(build);
            found.java = found.java.and(Oldest::of(&build.java));
            for it in build.uses.iter().filter(|it| !it.of.name.is_empty()) {
                let Some(of_reach) = doubt(it.reach) else {
                    continue;
                };
                let written = match (it.is_special, it.is_of_tests) {
                    (true, _) => Doubt::Other,
                    (_, true) => Doubt::OfTests,
                    _ => Doubt::None,
                };
                let one = (&*it.of.name, written.max(of_reach), it.is_kept);
                if seen.insert(one) {
                    found.uses.push(one);
                }
            }
        }
        found
    }

    /// The modules that these names mean for the module of the key `from`. None when one of them means no module, and for
    /// more of them than a class path may have.
    fn edges(&self, keys: &Keys, from: &str, lists: &mut Lists) -> Option<Arc<[Edge]>> {
        if let Some(found) = self.found.get() {
            return found.clone();
        }
        let mut is_same_for_all = true;
        let mut edges = Vec::new();
        let (mut seen, mut targets) = (HashSet::new(), HashSet::new());
        let mut is_whole = true;
        for (name, doubt, is_kept) in &self.uses {
            let Some(found) = keys.find(name, from) else {
                (is_whole, is_same_for_all) = (false, true);
                break;
            };
            is_same_for_all &= !found.is_near;
            let edge = Edge {
                to: found.module,
                doubt: *doubt,
                is_kept: *is_kept,
            };
            if seen.insert(edge) {
                edges.push(edge);
                targets.insert(edge.to);
            }
            if targets.len() > WIDEST {
                is_whole = false;
                break;
            }
        }
        let found = is_whole.then(|| lists.shared(edges));
        if is_same_for_all {
            self.found.get_or_init(|| found.clone());
        }
        found
    }
}

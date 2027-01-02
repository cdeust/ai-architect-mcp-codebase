//! resolver::calls::java_types — the method that a Java compiler binds each call site to (ADR-0067).
//!
//! The rules are those of the Java Language Specification, and each module names the chapters that it applies. The input
//! is the facts of every Java file, which the index wrote in the graph ([`crate::java_unit`]), and a table of the public
//! Java API. Neither the disk nor a compiled class is read.
//!
//! A site gets one of three answers. *Certain*: every declaration that could compete was read, and the rules leave one.
//! *Likely*: the rules prefer one, and something unread (a library, an error in the file) could change the choice. *Open*:
//! no declaration of the project is known to be meant. Only the first may ever stand behind an exact answer.
use super::reason::{Decline, Gated};
use super::*;
use crate::ambiguity_policy::{confidence_for, Evidence};

mod access;
mod admission;
mod ages;
mod ancestry;
mod calls;
mod class_path;
mod conditional;
mod creation;
mod doubts;
mod exprs;
mod fits;
mod fuel;
mod functions;
mod generators;
mod gradle_modules;
mod imports;
mod infer;
mod library;
mod likely;
mod maven_modules;
mod members;
mod module_index;
mod modules;
mod names;
mod overriding;
mod parallel;
mod paths;
mod raw;
mod refs;
mod relate;
mod select;
mod settled;
mod signatures;
mod stmts;
mod types;
mod unread;
mod walk;
mod world;

#[cfg(test)]
mod tests;

use crate::graph_store::java_units::Doubt;
use crate::java_unit::{BuildFile, Mods, Name};
use library::Library;
use modules::Modules;
use parallel::in_parallel;
use std::collections::{BTreeMap, HashSet};
use std::mem::take;
use walk::{walk_file, Bound, Target};
use world::{File, World};

/// What one site binds to, by the id of the node in the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    Node {
        id: String,
        certain: bool,
        /// The node of the class that it makes, for a constructor that the source declares.
        made: Option<String>,
    },
    /// A method that no source of the project declares, a generated one included.
    Outside {
        proved: bool,
    },
    /// A member that the language or an annotation processor writes.
    Generated,
    Unknown,
}

/// The answers for every site of the Java files of a graph.
#[derive(Default)]
pub(super) struct JavaTypes {
    /// By file, then by the number of the site in it.
    answers: HashMap<String, HashMap<u32, Answer>>,
    /// The files whose walk ended before their last site (see [`fuel`]), and the sources that have no facts.
    cut: HashSet<String>,
    /// The methods that may have a caller which no site shows, by the id of the node.
    doubts: BTreeMap<String, Doubt>,
    /// Every row of the graph was read.
    is_whole: bool,
}

/// What the files that are no Java source say of those that are.
struct Around {
    /// The names that the parts which were not read may call.
    mentions: HashSet<Name>,
    /// The names that the scripts of Gradle may call.
    scripts: HashSet<Name>,
    /// The build files, by path.
    builds: Vec<(String, BuildFile)>,
    /// The Java sources whose facts no row could hold.
    unread: Vec<String>,
}

/// Reads the files that are no Java source, which then leave the list.
fn around(files: &mut Vec<File>) -> Around {
    mark_renamed(files);
    let builds = Modules::take(files);
    let unread = files
        .iter()
        .filter(|it| crate::java_unit::is_source(&it.path) && it.unit.is_unread());
    let unread = unread.map(|it| it.path.clone()).collect();
    let (mut mentions, mut scripts) = (HashSet::new(), HashSet::new());
    for file in files.iter_mut() {
        let is_script = crate::java_unit::is_gradle(&file.path);
        let of_file = if is_script {
            &mut scripts
        } else {
            &mut mentions
        };
        of_file.extend(take(&mut file.unit.mentions));
    }
    files.retain(|it| crate::java_unit::is_source(&it.path));
    Around {
        mentions,
        scripts,
        builds,
        unread,
    }
}

/// Marks each type below a `lombok.config` whose accessors may have other names. The file then leaves the list: it names
/// settings, and calls nothing.
fn mark_renamed(files: &mut Vec<File>) {
    let mut directories: Vec<String> = Vec::new();
    files.retain(|it| {
        let directory = crate::java_unit::configured_by(&it.path);
        let renames = crate::java_unit::renames_accessors(&it.unit.mentions);
        directories.extend(directory.filter(|_| renames).map(str::to_owned));
        directory.is_none()
    });
    let is_below = |it: &&mut File| directories.iter().any(|on| it.path.starts_with(on));
    for file in files.iter_mut().filter(is_below) {
        // A generated type is a builder, whose methods have the names of the same fields.
        let written = Mods::LOMBOK.with(Mods::GENERATED);
        for decl in &mut file.unit.types {
            decl.mods = decl.mods.when(decl.mods.has(written), Mods::RENAMED);
        }
    }
}

impl JavaTypes {
    /// Reads the facts, resolves every site, and writes which methods may have a caller that no site shows.
    pub(super) fn load(store: &GraphStore) -> Result<Self, String> {
        let rows = store.java_units()?;
        if rows.is_empty() {
            store.replace_java_doubts(&BTreeMap::new())?;
            return Ok(Self::default());
        }
        let sizes: Vec<usize> = rows.iter().map(|it| it.1.len()).collect();
        let count = crate::java_unit::within_all(&sizes, |some| {
            let length = |index: usize| crate::java_unit::length(&rows[some.start + index].1);
            in_parallel(some.len(), length)
        })?;
        let files = in_parallel(count, |index| {
            let (path, bytes) = &rows[index];
            crate::java_unit::unpack(bytes).map(|unit| File {
                path: path.clone(),
                unit,
            })
        })?;
        let mut files: Vec<File> = files.into_iter().flatten().collect();
        let is_whole = files.len() == rows.len();
        let around = around(&mut files);
        let library = Library::load()?;
        let found = Self::of(&files, &library, &around)?;
        store.replace_java_doubts(&found.doubts)?;
        Ok(Self { is_whole, ..found })
    }

    /// Whether the graph has files of Java, and each of them was read.
    pub(super) fn is_whole(&self) -> bool {
        self.is_whole
    }

    fn of(files: &[File], library: &Library, around: &Around) -> Result<Self, String> {
        let world = World::new(files, library, Modules::new(&around.builds, files));
        let found = in_parallel(files.len(), |index| walk_file(&world, index as u32))?;
        let mut answers = HashMap::new();
        let cut = files.iter().zip(&found).filter(|it| it.1.is_cut);
        let cut = cut
            .map(|it| &it.0.path)
            .chain(&around.unread)
            .cloned()
            .collect();
        for (file, it) in files.iter().zip(&found) {
            let of_file = it.bound.iter().map(|it| (it.site, answer(&world, *it)));
            answers.insert(file.path.clone(), of_file.collect());
        }
        Ok(Self {
            answers,
            cut,
            doubts: doubts::all(&world, &found, around),
            is_whole: false,
        })
    }

    pub(super) fn resolve(
        &self,
        ctx: &ResolveContext<'_>,
        site: &CallSite<'_>,
        caller_file: &str,
    ) -> Option<Gated> {
        let number = site.cs_id.rsplit_once('#')?.1.parse().ok()?;
        let answer = match self.answers.get(caller_file)?.get(&number) {
            // No rule by the name alone may answer in its place.
            None if self.cut.contains(caller_file) => &Answer::Unknown,
            it => it?,
        };
        let decline = match answer {
            Answer::Node { id, certain, .. } => {
                if let Some(target) = ctx.idx.by_qn.get(id) {
                    let evidence = static_types(*certain);
                    let resolved = PolicyResolution::Resolved {
                        target: target.clone(),
                        confidence: confidence_for(evidence),
                        evidence,
                    };
                    return Some((resolved, None));
                }
                Decline::Scope(reason::SCOPE_JAVA_NO_NODE)
            }
            Answer::Outside { proved: true } => Decline::OutsideSource,
            Answer::Outside { proved: false } => Decline::Scope(reason::SCOPE_JAVA_UNREAD_TYPE),
            Answer::Generated => Decline::Scope(reason::SCOPE_JAVA_GENERATED),
            Answer::Unknown => Decline::Scope(reason::SCOPE_JAVA_OPEN_TYPE),
        };
        Some((PolicyResolution::NotFound, Some(decline)))
    }

    /// The class that a site bound to one of its constructors makes, which is a dependency on the class as well
    /// (JLS §15.9), and how sure the choice is.
    pub(super) fn class_made(&self, site: &str, caller_file: &str) -> Option<(&str, Evidence)> {
        let number = site.rsplit_once('#')?.1.parse().ok()?;
        let Answer::Node { certain, made, .. } = self.answers.get(caller_file)?.get(&number)?
        else {
            return None;
        };
        Some((made.as_deref()?, static_types(*certain)))
    }
}

fn static_types(certain: bool) -> Evidence {
    if certain {
        Evidence::StaticTypes
    } else {
        Evidence::PartialTypes
    }
}

fn answer(world: &World, it: Bound) -> Answer {
    let mut made = None;
    let node = match it.target {
        Target::Method(id) => {
            let method = world.method(id);
            // A constructor without source stands for its class, as the default one does.
            let is_new = method.name.as_ref() == crate::java_unit::CONSTRUCTOR;
            match &method.node {
                None if is_new => &world.decl(id.class).node,
                None if method.mods.has(Mods::GENERATED) => return Answer::Generated,
                it => {
                    let class = world.decl(id.class).node.as_ref().filter(|_| is_new);
                    made = class.map(|it| it.to_string());
                    it
                }
            }
        }
        Target::Class(id) => &world.decl(id).node,
        Target::Outside => {
            let proved = it.is_certain(world);
            return Answer::Outside { proved };
        }
        Target::Unknown => return Answer::Unknown,
    };
    match node {
        Some(id) => Answer::Node {
            id: id.to_string(),
            certain: it.is_certain(world),
            made,
        },
        // A member of an anonymous class, which the graph does not name.
        None => Answer::Outside { proved: false },
    }
}

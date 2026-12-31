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

mod ancestry;
mod calls;
mod creation;
mod doubts;
mod exprs;
mod functions;
mod infer;
mod library;
mod likely;
mod members;
mod names;
mod refs;
mod relate;
mod select;
mod stmts;
mod types;
mod unread;
mod walk;
mod world;

#[cfg(test)]
mod tests;

use crate::graph_store::java_units::Doubt;
use crate::java_unit::{Mods, Name};
use library::Library;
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
    /// The methods that may have a caller which no site shows, by the id of the node.
    doubts: BTreeMap<String, Doubt>,
}

/// The stack of a worker: the walk recurses with the nesting of the source, which the parser bounds.
/// source: `parser::MAX_TREE_DEPTH` levels of at most five frames each, of 4 KiB in an unoptimized build, doubled.
const STACK: usize = 32 << 20;

/// The names that the parts which were not read may call. The files with nothing but such names leave the list.
fn mentions_of(files: &mut Vec<File>) -> HashSet<Name> {
    let names = files.iter_mut().flat_map(|it| take(&mut it.unit.mentions));
    let names = names.collect();
    files.retain(|it| it.path.ends_with(".java"));
    names
}

impl JavaTypes {
    /// Reads the facts, resolves every site, and writes which methods may have a caller that no site shows.
    pub(super) fn load(store: &GraphStore) -> Result<Self, String> {
        let rows = store.java_units()?;
        if rows.is_empty() {
            return Ok(Self::default());
        }
        let files = in_parallel(rows.len(), |index| {
            let (path, bytes) = &rows[index];
            crate::java_unit::unpack(bytes).map(|unit| File {
                path: path.clone(),
                unit,
            })
        })?;
        let mut files: Vec<File> = files.into_iter().flatten().collect();
        let mentions = mentions_of(&mut files);
        let library = Library::load()?;
        let found = Self::of(&files, &library, &mentions)?;
        store.replace_java_doubts(&found.doubts)?;
        Ok(found)
    }

    fn of(files: &[File], library: &Library, mentions: &HashSet<Name>) -> Result<Self, String> {
        let world = World::new(files, library);
        let found = in_parallel(files.len(), |index| walk_file(&world, index as u32))?;
        let mut answers = HashMap::new();
        for (file, it) in files.iter().zip(&found) {
            let of_file = it.bound.iter().map(|it| (it.site, answer(&world, *it)));
            answers.insert(file.path.clone(), of_file.collect());
        }
        Ok(Self {
            answers,
            doubts: doubts::all(&world, &found, mentions),
        })
    }

    pub(super) fn resolve(
        &self,
        ctx: &ResolveContext<'_>,
        site: &CallSite<'_>,
        caller_file: &str,
    ) -> Option<Gated> {
        let number = site.cs_id.rsplit_once('#')?.1.parse().ok()?;
        let answer = self.answers.get(caller_file)?.get(&number)?;
        let decline = match answer {
            Answer::Node { id, certain } => {
                if let Some(target) = ctx.idx.by_qn.get(id) {
                    let evidence = if *certain {
                        Evidence::StaticTypes
                    } else {
                        Evidence::PartialTypes
                    };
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
}

fn answer(world: &World, it: Bound) -> Answer {
    let (node, class) = match it.target {
        Target::Method(id) => {
            let method = world.method(id);
            // A constructor without source stands for its class, as the default one does.
            let is_new = method.name.as_ref() == crate::java_unit::CONSTRUCTOR;
            match &method.node {
                None if is_new => (&world.decl(id.class).node, id.class),
                None if method.mods.has(Mods::GENERATED) => return Answer::Generated,
                it => (it, id.class),
            }
        }
        Target::Class(id) => (&world.decl(id).node, id),
        Target::Outside => return Answer::Outside { proved: it.sure },
        Target::Unknown => return Answer::Unknown,
    };
    match node {
        Some(id) => Answer::Node {
            id: id.to_string(),
            certain: it.sure && world.is_the_one(class, it.file),
        },
        // A member of an anonymous class, which the graph does not name.
        None => Answer::Outside { proved: false },
    }
}

/// `work(0), work(1), ..`, in order, on the cores of the machine.
fn in_parallel<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Result<Vec<T>, String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let worker = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                return done;
            }
            done.push((index, work(index)));
        }
    };
    let mut all = std::thread::scope(|scope| -> Result<Vec<(usize, T)>, String> {
        let mut handles = Vec::new();
        for _ in 0..cores.min(count).max(1) {
            let thread = std::thread::Builder::new().stack_size(STACK);
            let handle = thread.spawn_scoped(scope, worker);
            handles.push(handle.map_err(|e| format!("java types: {e}"))?);
        }
        let mut all = Vec::with_capacity(count);
        for it in handles {
            all.extend(it.join().map_err(|_| "java types: a worker panicked")?);
        }
        Ok(all)
    })?;
    all.sort_unstable_by_key(|it| it.0);
    Ok(all.into_iter().map(|it| it.1).collect())
}

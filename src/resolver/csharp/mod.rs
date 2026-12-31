//! The C# references of the graph (ADR-0069): usings, bases, types and calls, each decided by the rules of the
//! language on the types the repository declares.
//!
//! - `written`: the texts of the parser, read back;
//! - `world`: the types, their members, the namespaces and the usings;
//! - `projects`: which project sees which;
//! - `names`: what a type name stands for where it is written;
//! - `hierarchy`: a type with its bases;
//! - `values`: the type of the value a call is made on;
//! - `library`, `conversions`: what is known of the types of .NET;
//! - `overloads`, `fits`, `inference`, `members`: the method a call names;
//! - `sites`, `declared`: the edges.
//!
//! Nothing here falls back to a lookup by name alone: a call whose method is not decided stays open, with its reason.

mod conversions;
mod declared;
mod fits;
mod hierarchy;
mod inference;
mod library;
mod load;
mod members;
mod names;
mod overloads;
mod projects;
mod sites;
mod values;
mod world;
mod written;

use super::{EdgeBuffer, UnresolvedRef};
use crate::graph_store::GraphStore;

pub(super) const LANGUAGE: &str = "csharp";

/// The references of one kind: resolved, in all, and the ones left open.
pub(super) type Count = (u64, u64, Vec<UnresolvedRef>);

/// The outcome of this phase, by kind of reference.
#[derive(Default)]
pub(super) struct Outcome {
    pub(super) imports: Count,
    pub(super) calls: Count,
    pub(super) implements: Count,
    pub(super) extends: Count,
    pub(super) uses: Count,
}

/// Decides every reference of the C# files of the graph.
///
/// postcondition: for each kind, the references resolved and those left open make up the total.
pub(super) fn resolve(store: &GraphStore, buf: &mut EdgeBuffer) -> Result<Outcome, String> {
    let files = "MATCH (f:File) WHERE f.id ENDS WITH '.cs' RETURN f.id ORDER BY f.id";
    let files = store.held_rows(files, Vec::new())?;
    if files.is_empty() {
        return Ok(Outcome::default());
    }
    store.require_signature_columns()?;
    let files: Vec<String> = files.into_iter().flatten().collect();
    let world = world::World::load(store, &files)?;
    let mut outcome = Outcome {
        calls: sites::resolve(store, &world, buf)?,
        ..Outcome::default()
    };
    declared::imports(store, &world, buf, &mut outcome.imports)?;
    declared::bases(&world, buf, &mut outcome);
    declared::uses(store, &world, buf, &mut outcome.uses)?;
    Ok(outcome)
}

/// Counts one reference: `Ok` when an edge was written for it, or the reason why none was.
fn count(count: &mut Count, reference: (&str, &str, &str), outcome: Result<(), String>) {
    let (kind, from, target) = reference;
    count.1 += 1;
    match outcome {
        Ok(()) => count.0 += 1,
        Err(reason) => count.2.push(UnresolvedRef {
            kind: kind.to_string(),
            from_id: from.to_string(),
            target_text: target.to_string(),
            reason,
        }),
    }
}

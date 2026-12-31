//! The COBOL references of the graph (ADR-0070): copied files, labels and programs, each decided by the rules of the
//! language on what the repository holds.
//!
//! - `copies`: the file that a `COPY` names;
//! - `world`: the programs, their labels, and what each of them copies;
//! - `labels`: what `PERFORM`, `GO TO` and the like run;
//! - `sites`: the edges.
//!
//! Nothing here falls back to a lookup by name in the whole graph: a label is of a program, and only the name of a
//! program goes from one file to another.

mod copies;
mod labels;
mod sites;
mod world;

use super::{EdgeBuffer, UnresolvedRef};
use crate::graph_store::GraphStore;

pub(super) const LANGUAGE: &str = "cobol";

/// The references of one kind: resolved, in all, and the ones left open.
pub(super) type Count = (u64, u64, Vec<UnresolvedRef>);

/// The outcome of this phase, by kind of reference.
#[derive(Default)]
pub(super) struct Outcome {
    pub(super) imports: Count,
    pub(super) calls: Count,
}

/// Decides every reference of the COBOL files of the graph.
///
/// postcondition: for each kind, the references resolved and those left open make up the total.
pub(super) fn resolve(store: &GraphStore, buf: &mut EdgeBuffer) -> Result<Outcome, String> {
    let (copies, imports) = copies::resolve(store, buf)?;
    let calls = sites::resolve(store, copies, buf)?;
    Ok(Outcome { imports, calls })
}

/// Counts one reference: `Ok` when it is decided, or the reason why it is not.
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

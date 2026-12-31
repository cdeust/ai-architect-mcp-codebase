//! The edges of each COBOL site, or why it has none (ADR-0070).

use super::copies::Copy;
use super::labels::{Answer, Edge, Open, Site};
use super::world::World;
use super::{count, Count, LANGUAGE};
use crate::ambiguity_policy::{confidence_for, resolution_label, Evidence};
use crate::graph_store::callsite_reasons as reasons;
use crate::graph_store::{cypher_str, GraphStore};
use crate::language_provider::extract_file_prefix_or_self;
use crate::resolver::EdgeBuffer;

/// What the names of the programs that a system brings start with.
/// source: Language Environment for z/OS Programming Reference (`CEE*`); CICS TS for z/OS 6.1 (`DFH*`); IMS 15
/// Application Programming APIs (`CBLTDLI`, `AIBTDLI`); Db2 for z/OS Application Programming (`DSN*`); IBM MQ 9.3
/// (`MQ*`); Micro Focus and GnuCOBOL library routines (`CBL_*`, `C$*`).
const OF_THE_SYSTEM: [&str; 8] = [
    "CEE", "DFH", "CBLTDLI", "AIBTDLI", "DSN", "MQ", "CBL_", "C$",
];

pub(super) fn resolve(
    store: &GraphStore,
    copies: Vec<Copy>,
    buf: &mut EdgeBuffer,
) -> Result<Count, String> {
    let query = format!(
        "MATCH (s:CallSite) WHERE s.language = {} \
         RETURN s.id, s.callee_name, s.receiver_hint, s.receiver_hint_via, s.callee_shape, s.line ORDER BY s.id",
        cypher_str(LANGUAGE)
    );
    let rows = store.held_rows(&query, Vec::new())?;
    let sites: Vec<Site> = rows.iter().map(|row| site_of(row)).collect();
    let files = sites
        .iter()
        .map(|site| extract_file_prefix_or_self(site.id));
    let world = World::load(store, copies, &files.collect())?;

    let mut counted = Count::default();
    let (mut resolved, mut open, mut ran_through) = (Vec::new(), Vec::new(), Vec::new());
    for site in &sites {
        let Answer {
            edges,
            open: reason,
        } = world.answer(site);
        for edge in edges {
            match edge.evidence {
                Evidence::RunThrough => ran_through.push((site.id, edge)),
                _ => add(&world, buf, site.id, &edge),
            }
        }
        let reason = reason.map(|open| told_of_the_system(open, site.callee));
        let outcome = reason
            .as_ref()
            .map_or(Ok(()), |(reason, _)| Err(reason.to_string()));
        count(&mut counted, ("Calls", site.id, site.callee), outcome);
        match reason {
            None => resolved.push(site.id),
            Some((reason, detail)) => open.push((site.id.to_string(), reason, detail)),
        }
    }
    // A label that one statement names and another runs through keeps the better of the two.
    for (site, edge) in ran_through {
        add(&world, buf, site, &edge);
    }
    store.mark_nodes_resolved("CallSite", &resolved)?;
    store.clear_callsite_reasons(&resolved)?;
    store.write_callsite_reasons(&open)?;
    Ok(counted)
}

fn site_of(row: &[String]) -> Site<'_> {
    let column = |at: usize| row.get(at).map_or("", String::as_str);
    Site {
        id: column(0),
        callee: column(1),
        section: column(2),
        start: column(3),
        verb: column(4),
        line: column(5).parse().unwrap_or(0),
    }
}

/// A program that a system brings is not missing: it is outside the repository.
fn told_of_the_system(open: Open, name: &str) -> Open {
    let is_of_the_system = OF_THE_SYSTEM.iter().any(|start| name.starts_with(start));
    match open.0 == reasons::REASON_UNKNOWN_CALLEE && is_of_the_system {
        true => (
            reasons::REASON_EXTERNAL_CALLEE,
            "system_program".to_string(),
        ),
        false => open,
    }
}

/// The edge of the caller and that of the site.
fn add(world: &World, buf: &mut EdgeBuffer, site: &str, edge: &Edge) {
    let target = &world.places[edge.target].id;
    let (confidence, method) = (
        confidence_for(edge.evidence),
        resolution_label(edge.evidence),
    );
    let caller = &world.places[edge.caller].id;
    buf.add(
        "Calls_Function_Function",
        caller,
        target,
        confidence,
        method,
    );
    buf.add("Calls_CallSite_Function", site, target, confidence, method);
}

//! The symbols one relation family links to a set of symbols, read with one query per relation table.
use crate::graph_store::{strings, GraphStore, NODE_CALL_SITE, NODE_STDLIB_SYMBOL, REL_TABLES};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RelatedSymbol {
    pub qualified_name: String,
    pub name: String,
    pub label: String,
}

/// Which end of the relation the given symbols are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Out,
    In,
}

/// Every symbol that a relation of the family `prefix` (`Calls_`, `Uses_`) links to each of `targets`, given by
/// qualified name or id. The lists are complete and in one total order (qualified name, name, label), so an
/// offset into one names the same symbol on every call.
///
/// Two ends are left out. A `StdlibSymbol` is infrastructure for precision metrics: a caller who asks what X
/// calls expects the code of the repository (source: stages/stage-3b-v2.md, section 5). A `CallSite` is no
/// symbol: its rows are the per-site twins of the edges listed here (#335).
pub fn related(
    store: &GraphStore,
    targets: &[String],
    prefix: &str,
    direction: Direction,
) -> HashMap<String, Vec<RelatedSymbol>> {
    let mut out: HashMap<String, Vec<RelatedSymbol>> = HashMap::new();
    if targets.is_empty() {
        return out;
    }
    let wanted: HashSet<&str> = targets.iter().map(String::as_str).collect();
    for &(table, from, to) in REL_TABLES {
        if !table.starts_with(prefix) || to == NODE_STDLIB_SYMBOL || from == NODE_CALL_SITE {
            continue;
        }
        let (near, far, far_label) = match direction {
            Direction::Out => ("a", "b", to),
            Direction::In => ("b", "a", from),
        };
        let query = format!(
            "MATCH (a:{from})-[:{table}]->(b:{to}) \
             WHERE {near}.qualified_name IN $targets OR {near}.id IN $targets \
             RETURN {near}.qualified_name, {near}.id, {far}.name, {far}.qualified_name"
        );
        // A table that an older graph never created links nothing.
        let Ok(answer) = store.query_prepared_params(&query, vec![("targets", strings(targets))])
        else {
            continue;
        };
        for row in answer.rows {
            let [qualified, id, name, far_name] = row.as_slice() else {
                continue;
            };
            let symbol = RelatedSymbol {
                qualified_name: far_name.clone(),
                name: name.clone(),
                label: far_label.to_string(),
            };
            for key in [qualified, id] {
                if wanted.contains(key.as_str()) && (key == qualified || id != qualified) {
                    out.entry(key.clone()).or_default().push(symbol.clone());
                }
            }
        }
    }
    for list in out.values_mut() {
        list.sort();
    }
    out
}

//! The symbols one relation family links to a set of symbols, read with one query per relation table.
use crate::graph_store::{
    name_column, strings, GraphStore, NODE_CALL_SITE, NODE_STDLIB_SYMBOL, REL_TABLES,
};
use std::collections::{BTreeSet, HashMap, HashSet};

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
/// A file and a field have no qualified name: their id names them, and a file that imports a symbol is one of its
/// importers.
///
/// Two ends are left out. A `StdlibSymbol` is infrastructure for precision metrics: a caller who asks what X
/// calls expects the code of the repository (source: stages/stage-3b-v2.md, section 5). A `CallSite` is no
/// symbol: its rows are the per-site twins of the edges listed here (#335).
pub fn related(
    store: &GraphStore,
    targets: &[String],
    prefix: &str,
    direction: Direction,
) -> Result<HashMap<String, Vec<RelatedSymbol>>, String> {
    let mut out: HashMap<String, Vec<RelatedSymbol>> = HashMap::new();
    if targets.is_empty() {
        return Ok(out);
    }
    let wanted: HashSet<&str> = targets.iter().map(String::as_str).collect();
    for &(table, from, to) in REL_TABLES {
        if !table.starts_with(prefix) || to == NODE_STDLIB_SYMBOL || from == NODE_CALL_SITE {
            continue;
        }
        let (near, near_label, far, far_label) = match direction {
            Direction::Out => ("a", from, "b", to),
            Direction::In => ("b", to, "a", from),
        };
        let (near_name, far_name) = (name_column(near_label), name_column(far_label));
        let query = format!(
            "MATCH (a:{from})-[:{table}]->(b:{to}) \
             WHERE {near}.{near_name} IN $targets OR {near}.id IN $targets \
             RETURN {near}.{near_name}, {near}.id, {far}.name, {far}.{far_name}"
        );
        for row in store.held_rows(&query, vec![("targets", strings(targets))])? {
            let [qualified, id, name, far_name] = row.as_slice() else {
                continue;
            };
            let symbol = RelatedSymbol {
                qualified_name: far_name.clone(),
                name: name.clone(),
                label: far_label.to_string(),
            };
            for key in BTreeSet::from([qualified, id]) {
                if wanted.contains(key.as_str()) {
                    out.entry(key.clone()).or_default().push(symbol.clone());
                }
            }
        }
    }
    for list in out.values_mut() {
        list.sort();
    }
    Ok(out)
}

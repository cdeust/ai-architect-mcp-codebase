// clustering::impact_facts — what `get_impact` reads from the graph, read once
// for any number of targets.
//
// One target at a time, a change of n symbols costs n times some eighty
// queries, each a scan of its table. Here every table is read once whatever n
// is, and what a target needs is looked up in memory; one target is the batch
// of one, so both answers follow the same rules.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use super::impact::ImpactNode;
use super::impact_other_owner::{OtherOwnerFilter, RepoTypes};
use super::impact_reasons::missing_reference_indexing_reason;
use super::impact_sites::OpenSites;
use super::impact_value_reads::{
    callable_names, has_a_cobol_call_by_value, is_callable, ValueReads,
};
use super::{impact_context, SYMBOL_LABELS};
use crate::call_evidence::strip_definition_number;
use crate::epistemic;
use crate::graph_store::java_units::Doubt;
use crate::graph_store::{
    has_cfg_gate, label_has_qualified_name, strings, strip_cfg_gates, GraphStore, Memberships,
    TwinRow, NODE_CALL_SITE, NODE_FILE, NODE_METHOD, REL_TABLES,
};

/// The relation prefixes of the five reverse-dependency sections.
const SECTIONS: [&str; 5] = ["Calls_", "Imports_", "Uses_", "Implements_", "References_"];

/// The five reverse-dependency sections of one target.
#[derive(Default)]
pub(super) struct Dependents {
    pub(super) callers: Vec<ImpactNode>,
    pub(super) importers: Vec<ImpactNode>,
    pub(super) users: Vec<ImpactNode>,
    pub(super) implementors: Vec<ImpactNode>,
    pub(super) references: Vec<ImpactNode>,
}

impl Dependents {
    fn section(&mut self, prefix: &str) -> &mut Vec<ImpactNode> {
        match prefix {
            "Calls_" => &mut self.callers,
            "Imports_" => &mut self.importers,
            "Uses_" => &mut self.users,
            "Implements_" => &mut self.implementors,
            _ => &mut self.references,
        }
    }
}

/// The graph as `get_impact` sees it for a set of targets (ids or qualified names).
pub(super) struct ImpactFacts<'a> {
    store: &'a GraphStore,
    /// The nodes each target names, as `(label, id)`, symbols before other kinds.
    nodes: NodesByTarget,
    memberships: HashMap<&'static str, Memberships>,
    dependents: HashMap<String, Dependents>,
    pub(super) code_context_basis: &'static str,
    pub(super) open_sites: OpenSites,
    pub(super) value_reads: ValueReads,
    twins: HashMap<String, Vec<TwinRow>>,
    /// `(receiver_type, trait_name)` of the targets that are Rust methods, by node id.
    rust_methods: HashMap<String, (String, String)>,
    /// Why a Java method may have a caller that no site shows, by node id (ADR-0067).
    java_doubts: HashMap<String, Doubt>,
    types: OnceCell<Result<RepoTypes, String>>,
    reference_gap: OnceCell<Result<Option<String>, String>>,
    cobol_calls_by_value: OnceCell<Result<bool, String>>,
}

impl<'a> ImpactFacts<'a> {
    pub(super) fn load(store: &'a GraphStore, targets: &[String]) -> Result<Self, String> {
        // An empty name identifies nothing.
        let targets: BTreeSet<String> = targets.iter().filter(|t| !t.is_empty()).cloned().collect();
        let nodes = target_nodes(store, &targets)?;
        let ids = ids_by_label(&nodes);
        let mut dependents = reverse_dependents(store, &nodes, &ids)?;
        let callers = dependents.values_mut().flat_map(|d| &mut d.callers);
        let code_context_basis = impact_context::attach(store, &mut callers.collect::<Vec<_>>())?;
        let gated = targets.iter().filter(|t| has_cfg_gate(t));
        let plains: BTreeSet<String> = gated.map(|t| strip_cfg_gates(t)).collect();
        let twins = match plains.is_empty() {
            true => HashMap::new(),
            false => store.cfg_twin_sets(&plains)?,
        };
        let mut memberships = HashMap::new();
        for &label in SYMBOL_LABELS {
            if let Some(ids) = ids.get(label) {
                memberships.insert(label, Memberships::load(store, label, Some(ids))?);
            }
        }
        Ok(ImpactFacts {
            store,
            memberships,
            dependents,
            code_context_basis,
            open_sites: OpenSites::load(store, targets.iter().map(|t| bare_name(t)).collect())?,
            value_reads: ValueReads::load(store, &callable_names(nodes.iter()))?,
            twins,
            rust_methods: ids
                .get(NODE_METHOD)
                .map(|ids| rust_methods(store, ids))
                .transpose()?
                .unwrap_or_default(),
            java_doubts: ids
                .get(NODE_METHOD)
                .map(|ids| store.java_doubts(ids))
                .transpose()?
                .unwrap_or_default(),
            types: OnceCell::new(),
            reference_gap: OnceCell::new(),
            cobol_calls_by_value: OnceCell::new(),
            nodes,
        })
    }

    fn nodes_of(&self, target: &str) -> &[(&'static str, String)] {
        self.nodes.get(target).map_or(&[], Vec::as_slice)
    }

    /// The communities of the target, across every symbol kind it names.
    pub(super) fn communities(&self, target: &str) -> Vec<String> {
        let nodes = self.nodes_of(target).iter();
        let nodes = nodes.filter_map(|(label, id)| Some((self.memberships.get(label)?, id)));
        nodes.flat_map(|(of, id)| of.communities(id)).collect()
    }

    /// The processes the target takes part in.
    pub(super) fn processes(&self, target: &str) -> Vec<String> {
        let nodes = self.nodes_of(target).iter();
        let nodes = nodes.filter_map(|(label, id)| Some((self.memberships.get(label)?, id)));
        nodes.flat_map(|(of, id)| of.processes(id)).collect()
    }

    /// The dependents of the target, given away: each target is answered once.
    pub(super) fn take_dependents(&mut self, target: &str) -> Dependents {
        self.dependents.remove(target).unwrap_or_default()
    }

    /// The symbol label of the target, or `None` when it is not a symbol (a File, or nothing).
    pub(super) fn symbol_label(&self, target: &str) -> Option<&'static str> {
        let mut labels = self.nodes_of(target).iter().map(|(label, _)| *label);
        labels.find(|label| SYMBOL_LABELS.contains(label))
    }

    /// The label and the id of the target when it is a function or a method.
    pub(super) fn callable(&self, target: &str) -> Option<(&'static str, &str)> {
        let mut nodes = self.nodes_of(target).iter();
        let found = nodes.find(|(label, _)| is_callable(label));
        found.map(|(label, id)| (*label, id.as_str()))
    }

    pub(super) fn is_file(&self, target: &str) -> bool {
        let mut nodes = self.nodes_of(target).iter();
        nodes.any(|(label, _)| *label == NODE_FILE)
    }

    /// The twins of the target, itself included; empty when it carries no `#[cfg]` gate.
    pub(super) fn twins(&self, target: &str) -> Vec<TwinRow> {
        if !has_cfg_gate(target) {
            return Vec::new();
        }
        let twins = self.twins.get(&strip_cfg_gates(target));
        twins.cloned().unwrap_or_default()
    }

    /// Which open sites cannot be the target, or `None` when their spelling cannot tell.
    pub(super) fn other_owner_filter(
        &self,
        target: &str,
    ) -> Result<Option<OtherOwnerFilter<'_>>, String> {
        let mut nodes = self.nodes_of(target).iter();
        let method = nodes.find_map(|(_, id)| self.rust_methods.get(id));
        let Some((receiver, trait_name)) = method else {
            return Ok(None);
        };
        let types = self.repo_types()?;
        Ok(OtherOwnerFilter::new(types, receiver, trait_name))
    }

    pub(super) fn repo_types(&self) -> Result<&RepoTypes, String> {
        let types = self.types.get_or_init(|| RepoTypes::load(self.store));
        types.as_ref().map_err(String::clone)
    }

    pub(super) fn java_doubt(&self, target: &str) -> Option<Doubt> {
        let mut nodes = self.nodes_of(target).iter();
        nodes.find_map(|(_, id)| self.java_doubts.get(id)).copied()
    }

    pub(super) fn reference_gap(&self) -> Result<Option<String>, String> {
        let gap = || missing_reference_indexing_reason(self.store);
        self.reference_gap.get_or_init(gap).clone()
    }

    /// Whether a COBOL file of the graph runs a program whose name a variable holds.
    pub(super) fn cobol_calls_by_value(&self) -> Result<bool, String> {
        let is_there = || has_a_cobol_call_by_value(self.store);
        self.cobol_calls_by_value.get_or_init(is_there).clone()
    }
}

/// The name a call site spells for `target`: its last segment, without `#[cfg]` gates nor the parser's number.
pub(crate) fn bare_name(target: &str) -> String {
    let ungated = strip_cfg_gates(target);
    strip_definition_number(crate::bridge::last_segment(&ungated)).to_string()
}

/// The labels a target can have: the symbols, then every other end of a dependency.
fn target_labels() -> Vec<&'static str> {
    let mut labels = SYMBOL_LABELS.to_vec();
    for (_, (_, _, to)) in section_tables() {
        if !labels.contains(&to) {
            labels.push(to);
        }
    }
    labels
}

/// The nodes that each target names, as (label, id).
type NodesByTarget = HashMap<String, Vec<(&'static str, String)>>;

/// The tables of the five sections, each with its section's prefix.
fn section_tables(
) -> impl Iterator<Item = (&'static str, (&'static str, &'static str, &'static str))> {
    // A CallSite carries no `qualified_name`: the function that holds it is the dependent, and the resolver
    // records it through a `Calls_Function_*` or `Calls_Method_*` edge as well.
    let tables = REL_TABLES.iter().filter(|t| t.1 != NODE_CALL_SITE);
    tables.filter_map(|table| {
        let section = SECTIONS.into_iter().find(|s| table.0.starts_with(s))?;
        Some((section, *table))
    })
}

fn target_nodes(store: &GraphStore, targets: &BTreeSet<String>) -> Result<NodesByTarget, String> {
    let mut nodes: NodesByTarget = HashMap::new();
    let wanted: Vec<String> = targets.iter().cloned().collect();
    if wanted.is_empty() {
        return Ok(nodes);
    }
    for label in target_labels() {
        // lbug fails the whole query on a column the label does not declare.
        let (by_name, name) = match label_has_qualified_name(label) {
            true => ("OR n.qualified_name IN $targets", "n.qualified_name"),
            false => ("", "n.id"),
        };
        let query =
            format!("MATCH (n:{label}) WHERE n.id IN $targets {by_name} RETURN n.id, {name}");
        let params = vec![("targets", strings(&wanted))];
        for row in &store.held_rows(&query, params)? {
            let names: BTreeSet<&String> = row.iter().collect();
            for target in names.into_iter().filter(|name| targets.contains(*name)) {
                let of_target = nodes.entry(target.clone()).or_default();
                of_target.push((label, row[0].clone()));
            }
        }
    }
    Ok(nodes)
}

fn ids_by_label(nodes: &NodesByTarget) -> HashMap<&'static str, Vec<String>> {
    let mut ids: HashMap<&'static str, BTreeSet<&String>> = HashMap::new();
    for (label, id) in nodes.values().flatten() {
        ids.entry(label).or_default().insert(id);
    }
    let owned = |ids: BTreeSet<&String>| ids.into_iter().cloned().collect();
    ids.into_iter().map(|(l, ids)| (l, owned(ids))).collect()
}

/// Reverse-traverses every table of the five sections: the inverse of the forward "what does X reference?" walk.
fn reverse_dependents(
    store: &GraphStore,
    nodes: &NodesByTarget,
    ids: &HashMap<&'static str, Vec<String>>,
) -> Result<HashMap<String, Dependents>, String> {
    let mut targets_of: HashMap<(&str, &str), Vec<&String>> = HashMap::new();
    for (target, named) in nodes {
        for (label, id) in named {
            targets_of.entry((label, id)).or_default().push(target);
        }
    }
    let mut out: HashMap<String, Dependents> = HashMap::new();
    for (section, (rel, from, to)) in section_tables() {
        let Some(ids) = ids.get(to) else {
            continue;
        };
        // Per-relation-type floor, used when an edge carries no stored confidence (older graphs, untyped edges), so
        // that a dependent is never silently treated as fully confident. source: epistemic module.
        let floor = epistemic::relation_confidence_floor(section);
        for row in dependent_rows(store, (rel, from, to), ids)? {
            for target in targets_of.get(&(to, row[0].as_str())).into_iter().flatten() {
                let of_target = out.entry((*target).clone()).or_default();
                of_target.section(section).push(ImpactNode {
                    id: row[1].clone(),
                    qualified_name: row[2].clone(),
                    label: from.to_string(),
                    confidence: row[3].parse().unwrap_or(floor),
                    context: String::new(),
                });
            }
        }
    }
    Ok(out)
}

/// `[target id, dependent id, dependent name, edge confidence]` for one table.
fn dependent_rows(
    store: &GraphStore,
    (rel, from, to): (&str, &str, &str),
    ids: &[String],
) -> Result<Vec<Vec<String>>, String> {
    // The id is the traversal handle of a label without a `qualified_name` column (a File, an IaC resource): naming
    // the column would fail the whole query and hide manifest to File edges (issue #63).
    let name = match label_has_qualified_name(from) {
        true => "a.qualified_name",
        false => "a.id",
    };
    let query = format!(
        "MATCH (a:{from})-[r:{rel}]->(b:{to}) WHERE b.id IN $ids RETURN b.id, a.id, {name}, r.confidence"
    );
    store.held_rows(&query, vec![("ids", strings(ids))])
}

fn rust_methods(
    store: &GraphStore,
    ids: &[String],
) -> Result<HashMap<String, (String, String)>, String> {
    let query = format!(
        "MATCH (m:{NODE_METHOD}) WHERE m.id IN $ids AND m.language = 'rust' \
         RETURN m.id, m.receiver_type, m.trait_name"
    );
    let mut methods = HashMap::new();
    for row in store.held_rows(&query, vec![("ids", strings(ids))])? {
        if let [id, receiver, trait_name] = row.as_slice() {
            methods.insert(id.clone(), (receiver.clone(), trait_name.clone()));
        }
    }
    Ok(methods)
}

/// The names in `column` of the nodes `label` that `filter` keeps, or `None` when the graph has no such column.
pub(super) fn name_set(
    store: &GraphStore,
    (label, column): (&str, &str),
    filter: &str,
) -> Result<Option<HashSet<String>>, String> {
    if !store.node_column_exists(label, column)? {
        return Ok(None);
    }
    let query = format!("MATCH (n:{label}) {filter} RETURN DISTINCT n.{column}");
    let names = store.held_rows(&query, Vec::new())?.into_iter().flatten();
    Ok(Some(names.filter(|name| !name.is_empty()).collect()))
}

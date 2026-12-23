//! The cycles that a change brings, from a search whose result is checked.
//!
//! The search is Tarjan's, and nothing rests on it. It hands over a
//! certificate: the number of each node's component, and for each component one
//! tree that leads from a root to every node and one that leads from every node
//! back to it. Each edge and each node of the graph is then checked against the
//! certificate with `src/decisions/new_cycle.tsv`. `rattle/new_cycle` proves of a
//! graph of any size that if all of them pass, two nodes have the same component
//! exactly when each can be reached from the other. A certificate that fails is
//! an error, never a verdict. It has one entry for each node, so that the check
//! takes time and memory in proportion to the graph.
//!
//! sources: R. Tarjan, "Depth-First Search and Linear Graph Algorithms", SIAM J.
//! Comput. 1(2):146-160, 1972; R. M. McConnell, K. Mehlhorn, S. Näher and
//! P. Schweitzer, "Certifying algorithms", Computer Science Review 5(2):119-161,
//! 2011, doi:10.1016/j.cosrev.2010.09.009.

mod certificate;
mod search;

use std::collections::{BTreeSet, HashMap, HashSet};

use super::{EdgeSet, NodeSet, Snapshot};
use crate::decisions::new_cycle::{Component, Cycle};
use crate::decisions::{select, Selection};

/// The compared nodes of a snapshot, by their number, and its edges between them.
struct Graph<'a> {
    names: Vec<&'a str>,
    /// No edge is there twice, and none from a node to itself.
    next: Vec<Vec<usize>>,
    edges: HashSet<(usize, usize)>,
    self_edges: BTreeSet<usize>,
}

impl<'a> Graph<'a> {
    fn of(nodes: &'a NodeSet, edges: &EdgeSet) -> Self {
        let mut numbers: HashMap<&str, usize> = HashMap::new();
        let mut names = Vec::new();
        for name in nodes.values().flatten() {
            numbers.entry(name).or_insert_with(|| {
                names.push(name.as_str());
                names.len() - 1
            });
        }
        let mut graph = Self {
            next: vec![Vec::new(); names.len()],
            names,
            edges: HashSet::new(),
            self_edges: BTreeSet::new(),
        };
        for (from, _, to) in edges {
            if let (Some(&from), Some(&to)) = (numbers.get(&**from), numbers.get(&**to)) {
                graph.add(from, to);
            }
        }
        graph
    }

    fn add(&mut self, from: usize, to: usize) {
        if from == to {
            self.self_edges.insert(from);
        } else if self.edges.insert((from, to)) {
            self.next[from].push(to);
        }
    }

    /// The components, whose certificate has passed.
    fn components(&self) -> Result<Vec<Vec<usize>>, String> {
        let components = search::components(&self.next);
        certificate::Certificate::of(&self.next, &components).check(self)?;
        Ok(components)
    }

    /// The names of a component, in the one order that lets two be compared.
    fn sorted_names(&self, component: &[usize]) -> Vec<String> {
        let mut names: Vec<String> = component
            .iter()
            .map(|&node| self.names[node].to_string())
            .collect();
        names.sort_unstable();
        names
    }
}

/// What the report lists, and the components that are new cycles.
pub(super) struct NewCycles {
    /// Each new component with its names joined, and each node that newly has an
    /// edge to itself.
    pub(super) listed: Vec<String>,
    pub(super) components: Selection<Vec<String>>,
}

pub(super) fn new_cycles(before: &Snapshot, after: &Snapshot) -> Result<NewCycles, String> {
    let earlier = Graph::of(&before.nodes, &before.edges);
    let known: BTreeSet<Vec<String>> = earlier
        .components()?
        .iter()
        .map(|component| earlier.sorted_names(component))
        .collect();
    let graph = Graph::of(&after.nodes, &after.edges);
    let components = select(0, graph.components()?, |component| {
        let found = Component {
            several_nodes: component.len() > 1,
            self_edge: component.iter().any(|it| graph.self_edges.contains(it)),
            known_before: known.contains(&graph.sorted_names(component)),
        };
        Ok(found.decide()? == Cycle::New)
    })?;
    let mut rows: Vec<Vec<String>> = components
        .rows
        .iter()
        .map(|component| graph.sorted_names(component))
        .collect();
    rows.sort_unstable();
    let had_self_edge: HashSet<&str> = earlier
        .self_edges
        .iter()
        .map(|&node| earlier.names[node])
        .collect();
    let self_edges = graph.self_edges.iter().map(|&node| graph.names[node]);
    let mut listed: Vec<String> = rows.iter().map(|names| names.join(",")).collect();
    listed.extend(
        self_edges
            .filter(|name| !had_self_edge.contains(name))
            .map(str::to_string),
    );
    listed.sort_unstable();
    Ok(NewCycles {
        listed,
        components: Selection {
            rows,
            is_over_limit: components.is_over_limit,
        },
    })
}

#[cfg(test)]
mod tests;

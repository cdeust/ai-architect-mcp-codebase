//! What shows that the components of a graph are right, and its check.

use std::collections::VecDeque;

use super::Graph;
use crate::decisions::new_cycle::{Direction, Ends, Link, Place};

/// For each node, the neighbour through which a tree reaches it, and in how many
/// steps from the root. A node that a tree doesn't reach is its own neighbour.
struct Tree {
    neighbour: Vec<usize>,
    steps: Vec<usize>,
}

pub(super) struct Certificate {
    /// The number of each node's component. An edge never leads to a higher one.
    component: Vec<usize>,
    /// The root of each component.
    root: Vec<usize>,
    /// It leads from the roots to the nodes.
    from_root: Tree,
    /// It leads from the nodes to the roots.
    to_root: Tree,
}

impl Certificate {
    pub(super) fn of(next: &[Vec<usize>], components: &[Vec<usize>]) -> Self {
        let mut component = vec![0; next.len()];
        for (number, nodes) in components.iter().enumerate() {
            for &node in nodes {
                component[node] = number;
            }
        }
        let root: Vec<usize> = components.iter().map(|nodes| nodes[0]).collect();
        let mut previous = vec![Vec::new(); next.len()];
        for (from, targets) in next.iter().enumerate() {
            for &to in targets {
                previous[to].push(from);
            }
        }
        Self {
            from_root: Tree::grow(next, &component, &root),
            to_root: Tree::grow(&previous, &component, &root),
            component,
            root,
        }
    }

    pub(super) fn check(&self, graph: &Graph<'_>) -> Result<(), String> {
        for &(from, to) in &graph.edges {
            if self.ends(from, to).decide()? == Direction::Wrong {
                let (from, to) = (graph.names[from], graph.names[to]);
                return Err(format!(
                    "semantic_diff: the certificate of the cycles fails on the edge from '{from}' to '{to}'"
                ));
            }
        }
        for (node, name) in graph.names.iter().enumerate() {
            if self.place(graph, node).decide()? == Link::Loose {
                return Err(format!(
                    "semantic_diff: the certificate of the cycles fails on '{name}'"
                ));
            }
        }
        Ok(())
    }

    fn ends(&self, from: usize, to: usize) -> Ends {
        let (from, to) = (self.component[from], self.component[to]);
        Ends {
            same_component: from == to,
            goes_down: from > to,
        }
    }

    fn place(&self, graph: &Graph<'_>, node: usize) -> Place {
        let component = self.component[node];
        let before = self.from_root.neighbour[node];
        let after = self.to_root.neighbour[node];
        Place {
            is_root: node == self.root[component],
            has_edge_in: graph.edges.contains(&(before, node)),
            same_component_in: self.component[before] == component,
            nearer_in: self.from_root.is_nearer(before, node),
            has_edge_out: graph.edges.contains(&(node, after)),
            same_component_out: self.component[after] == component,
            nearer_out: self.to_root.is_nearer(after, node),
        }
    }
}

impl Tree {
    /// Breadth first from every root, along edges that stay in its component.
    fn grow(next: &[Vec<usize>], component: &[usize], roots: &[usize]) -> Self {
        let mut tree = Self {
            neighbour: (0..next.len()).collect(),
            steps: vec![0; next.len()],
        };
        let mut is_reached = vec![false; next.len()];
        let mut queue: VecDeque<usize> = roots.iter().copied().collect();
        for &root in roots {
            is_reached[root] = true;
        }
        while let Some(node) = queue.pop_front() {
            for &target in &next[node] {
                if component[target] == component[node] && !is_reached[target] {
                    is_reached[target] = true;
                    tree.neighbour[target] = node;
                    tree.steps[target] = tree.steps[node] + 1;
                    queue.push_back(target);
                }
            }
        }
        tree
    }

    fn is_nearer(&self, neighbour: usize, node: usize) -> bool {
        self.steps[neighbour] < self.steps[node]
    }
}

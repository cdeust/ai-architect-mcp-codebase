//! The cells and the answers of `new_cycle.tsv`, which `rattle/new_cycle` proves.

use super::decision;

decision! {
    /// What an edge does, by the numbers of the components of its ends.
    pub(crate) answers Direction {
        /// It stays in one component.
        Within = "within",
        /// It goes to a component with a lower number, so that no edge comes back.
        Down = "down",
        /// It goes up: the certificate is wrong.
        Wrong = "wrong",
    }
}

decision! {
    /// How a node hangs on the two trees of its component.
    pub(crate) answers Link {
        Joined = "joined",
        /// A tree doesn't reach it: the certificate is wrong.
        Loose = "loose",
    }
}

decision! {
    /// What a component is to the comparison of two graphs.
    pub(crate) answers Cycle {
        /// One node, with no edge to itself: no cycle.
        Open = "open",
        /// One node with an edge to itself, which is no dependency between two symbols.
        SelfEdge = "self_edge",
        /// The same nodes were a cycle before the change.
        Known = "known",
        /// A cycle of several nodes, which were not one before.
        New = "new",
    }
}

decision! {
    /// How the components of an edge's ends compare.
    pub(crate) cells Ends in "new_cycle.tsv" "edge" {
        same_component,
        /// The component that it enters has a lower number than the one that it leaves.
        goes_down,
    }
    gives Direction
}

decision! {
    /// What the two trees say of one node.
    pub(crate) cells Place in "new_cycle.tsv" "node" {
        /// It is the root of its component.
        is_root,
        /// The graph has the edge by which the first tree enters it.
        has_edge_in,
        /// That edge begins in its component.
        same_component_in,
        /// That edge begins at a node that the tree reaches in fewer steps.
        nearer_in,
        /// The graph has the edge by which the second tree leaves it.
        has_edge_out,
        same_component_out,
        /// That edge ends at a node that has fewer steps left to the root.
        nearer_out,
    }
    gives Link
}

decision! {
    /// What is known of one component.
    pub(crate) cells Component in "new_cycle.tsv" "cycle" {
        several_nodes,
        /// Its only node has an edge to itself.
        self_edge,
        /// The graph before the change has a component of the same nodes.
        known_before,
    }
    gives Cycle
}

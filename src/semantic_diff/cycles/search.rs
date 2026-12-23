//! Tarjan's search for the strongly connected components of a graph.
//!
//! It is iterative, so that a long chain of calls needs no deep stack: D. J.
//! Pearce, "An Improved Algorithm for Finding the Strongly Connected Components
//! of a Directed Graph", Victoria University of Wellington, 2005.

/// The state of one search. `index`, `lowlink` and `on_stack` have an entry for
/// each node.
struct Search {
    index: Vec<Option<usize>>,
    lowlink: Vec<usize>,
    on_stack: Vec<bool>,
    stack: Vec<usize>,
    components: Vec<Vec<usize>>,
    visited: usize,
}

/// The components, each before those that have an edge to it.
pub(super) fn components(next: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut search = Search {
        index: vec![None; next.len()],
        lowlink: vec![0; next.len()],
        on_stack: vec![false; next.len()],
        stack: Vec::new(),
        components: Vec::new(),
        visited: 0,
    };
    for start in 0..next.len() {
        if search.index[start].is_none() {
            search.run(start, next);
        }
    }
    search.components
}

impl Search {
    fn run(&mut self, start: usize, next: &[Vec<usize>]) {
        // A node, with how many of its edges were followed.
        let mut work = vec![(start, 0)];
        self.visit(start);
        while let Some((node, followed)) = work.pop() {
            if let Some(&target) = next[node].get(followed) {
                work.push((node, followed + 1));
                match self.index[target] {
                    None => {
                        self.visit(target);
                        work.push((target, 0));
                    }
                    Some(index) if self.on_stack[target] => {
                        self.lowlink[node] = self.lowlink[node].min(index);
                    }
                    Some(_) => {}
                }
                continue;
            }
            if self.index[node] == Some(self.lowlink[node]) {
                self.close(node);
            }
            if let Some(&(parent, _)) = work.last() {
                self.lowlink[parent] = self.lowlink[parent].min(self.lowlink[node]);
            }
        }
    }

    fn visit(&mut self, node: usize) {
        self.index[node] = Some(self.visited);
        self.lowlink[node] = self.visited;
        self.visited += 1;
        self.stack.push(node);
        self.on_stack[node] = true;
    }

    fn close(&mut self, root: usize) {
        let mut component = Vec::new();
        while let Some(node) = self.stack.pop() {
            self.on_stack[node] = false;
            component.push(node);
            if node == root {
                break;
            }
        }
        self.components.push(component);
    }
}

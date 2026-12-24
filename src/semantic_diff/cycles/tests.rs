use super::certificate::Certificate;
use super::*;

/// A graph whose nodes are named by their numbers.
fn graph(names: &[&'static str], edges: &[(usize, usize)]) -> Graph<'static> {
    let mut graph = Graph {
        names: names.to_vec(),
        next: vec![Vec::new(); names.len()],
        edges: HashSet::new(),
        self_edges: BTreeSet::new(),
    };
    for &(from, to) in edges {
        graph.add(from, to);
    }
    graph
}

fn snapshot(names: &[&str], edges: &[(&str, &str)]) -> Snapshot {
    let nodes = names.iter().map(|it| it.to_string()).collect();
    let edges = edges
        .iter()
        .map(|&(from, to)| (from.into(), "Calls".into(), to.into()));
    Snapshot {
        nodes: [("Function".to_string(), nodes)].into(),
        edges: edges.collect(),
        unresolved: 0,
    }
}

/// Which nodes can be reached from which, found by trying every way.
fn reachable(size: usize, edges: &HashSet<(usize, usize)>) -> Vec<Vec<bool>> {
    let mut reach: Vec<Vec<bool>> = (0..size)
        .map(|from| {
            (0..size)
                .map(|to| from == to || edges.contains(&(from, to)))
                .collect()
        })
        .collect();
    for through in 0..size {
        for from in 0..size {
            for to in 0..size {
                reach[from][to] |= reach[from][through] && reach[through][to];
            }
        }
    }
    reach
}

#[test]
fn every_graph_of_four_nodes_has_the_components_of_its_reachability() {
    const NAMES: [&str; 4] = ["a", "b", "c", "d"];
    let pairs: Vec<(usize, usize)> = (0..4)
        .flat_map(|from| (0..4).map(move |to| (from, to)))
        .filter(|(from, to)| from != to)
        .collect();
    for choice in 0..1_u32 << pairs.len() {
        let chosen = pairs
            .iter()
            .enumerate()
            .filter(|(bit, _)| choice >> bit & 1 == 1);
        let edges: Vec<(usize, usize)> = chosen.map(|(_, &pair)| pair).collect();
        let graph = graph(&NAMES, &edges);
        let components = graph.components().expect("the certificate passes");
        let reach = reachable(4, &graph.edges);
        let number = |node| components.iter().position(|it| it.contains(&node));
        for &(from, to) in &pairs {
            let is_mutual = reach[from][to] && reach[to][from];
            assert_eq!(number(from) == number(to), is_mutual, "{edges:?}");
        }
    }
}

#[test]
fn a_component_that_joins_or_splits_too_much_fails_its_certificate() {
    // a and b call each other, and b calls c.
    let graph = graph(&["a", "b", "c"], &[(0, 1), (1, 0), (1, 2)]);
    let check = |components: &[Vec<usize>]| {
        Certificate::of(&graph.next, components)
            .check(&graph)
            .err()
            .unwrap_or_default()
    };
    assert_eq!(check(&[vec![2], vec![0, 1]]), "");
    let joined = check(&[vec![0, 1, 2]]);
    assert!(joined.ends_with("fails on 'c'"), "{joined}");
    for split in [[vec![2], vec![1], vec![0]], [vec![2], vec![0], vec![1]]] {
        let split = check(&split);
        assert!(split.contains("fails on the edge from"), "{split}");
    }
    let turned_round = check(&[vec![0, 1], vec![2]]);
    assert!(
        turned_round.ends_with("fails on the edge from 'b' to 'c'"),
        "{turned_round}"
    );
}

#[test]
fn a_chain_as_long_as_a_large_repository_is_one_cycle_if_it_closes() {
    // A recursive search would need a frame for each node, of 16 bytes at least, and a test's
    // thread has a stack of 2 MiB. source: `std::thread`, "Stack size".
    const SIZE: usize = 200_000;
    let names = vec!["n"; SIZE];
    let mut edges: Vec<(usize, usize)> = (1..SIZE).map(|node| (node - 1, node)).collect();
    let open = graph(&names, &edges).components().expect("it passes");
    assert_eq!(open.len(), SIZE);
    edges.push((SIZE - 1, 0));
    let closed = graph(&names, &edges).components().expect("it passes");
    assert_eq!(closed.len(), 1);
}

#[test]
fn only_a_component_of_several_nodes_that_was_not_there_blocks() {
    let names = ["a", "b", "c", "d"];
    let before = snapshot(&names, &[("a", "b"), ("b", "a")]);
    let same = new_cycles(&before, &before).expect("a verdict");
    assert!(same.listed.is_empty() && !same.components.is_over_limit);

    let after = snapshot(
        &names,
        &[("a", "b"), ("b", "a"), ("c", "d"), ("d", "c"), ("a", "a")],
    );
    let found = new_cycles(&before, &after).expect("a verdict");
    assert_eq!(found.listed, ["a", "c,d"]);
    assert_eq!(found.components.rows, [["c", "d"]]);
    assert!(found.components.is_over_limit);

    let itself = snapshot(&names, &[("a", "b"), ("b", "a"), ("c", "c")]);
    let found = new_cycles(&before, &itself).expect("a verdict");
    assert_eq!(found.listed, ["c"]);
    assert!(!found.components.is_over_limit);
}

#[test]
fn an_edge_to_a_name_that_is_no_node_is_in_no_cycle() {
    let before = snapshot(&["a"], &[]);
    let after = snapshot(&["a"], &[("a", "ghost"), ("ghost", "a")]);
    let found = new_cycles(&before, &after).expect("a verdict");
    assert!(found.listed.is_empty() && !found.components.is_over_limit);
}

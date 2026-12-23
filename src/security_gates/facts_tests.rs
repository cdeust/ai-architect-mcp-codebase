use super::*;
use crate::graph_store::{cypher_str, NODE_COMMUNITY, NODE_FILE, NODE_IMPORT, NODE_STRUCT};
use crate::security_gates::check_gates;

fn open(directory: &tempfile::TempDir) -> GraphStore {
    let store = GraphStore::open_or_create(&directory.path().join("graph")).expect("a store");
    store.create_schema().expect("a schema");
    store
}

/// Adds a node with these properties beside its id.
fn add(store: &GraphStore, label: &str, id: &str, properties: &[(&str, &str)]) {
    let id = cypher_str(id);
    let mut all = vec![("id", id.as_str())];
    all.extend_from_slice(properties);
    store.insert_node(label, &all).expect("a node");
}

/// Adds a symbol of this qualified name, which is its id too.
fn add_symbol(store: &GraphStore, label: &str, name: &str, visibility: &str) {
    let (quoted, visibility) = (cypher_str(name), cypher_str(visibility));
    let properties = [
        ("name", quoted.as_str()),
        ("qualified_name", &quoted),
        ("visibility", &visibility),
        ("language", "'rust'"),
    ];
    add(store, label, name, &properties);
}

fn join(store: &GraphStore, label: &str, name: &str, community: &str) {
    let table = format!("MemberOf_{label}_Community");
    store
        .insert_edge(&table, name, community, &[])
        .expect("a member");
}

fn load(store: &GraphStore, symbols: &[&str]) -> Facts {
    let symbols = symbols.iter().map(|it| it.to_string()).collect();
    Facts::load(store, &symbols).expect("facts")
}

/// Issue #16: the changed symbols are the names of an untrusted change. One
/// that ends a string and goes on with a statement is a name like another.
#[test]
fn a_name_that_holds_a_statement_is_only_a_name() {
    let directory = tempfile::tempdir().expect("a directory");
    let store = open(&directory);
    let hostile = r"evil\'::token() DETACH DELETE n //";
    add(&store, NODE_COMMUNITY, "c", &[]);
    for name in [hostile, "safe::f"] {
        add_symbol(&store, NODE_FUNCTION, name, "pub");
        join(&store, NODE_FUNCTION, name, "c");
    }
    let facts = load(&store, &[hostile, "safe::f"]);
    assert_eq!(facts.communities.get(hostile), Some(&"c".to_string()));
    assert_eq!(facts.communities.get("safe::f"), Some(&"c".to_string()));
}

/// Review #262: an empty id on the label that is read first is no community,
/// and the next label still gets its turn.
#[test]
fn an_empty_community_id_hides_no_other() {
    let directory = tempfile::tempdir().expect("a directory");
    let store = open(&directory);
    let name = "shadowed::token";
    for (label, community) in [(NODE_FUNCTION, ""), (NODE_STRUCT, "real")] {
        add(&store, NODE_COMMUNITY, community, &[]);
        add_symbol(&store, label, name, "pub");
        join(&store, label, name, community);
    }
    let facts = load(&store, &[name]);
    assert_eq!(facts.communities.get(name), Some(&"real".to_string()));
}

/// A name can be that of a function and of a struct, and the change can touch
/// either: it is public if one of them is.
#[test]
fn a_private_item_hides_no_public_one_of_its_name() {
    let directory = tempfile::tempdir().expect("a directory");
    let store = open(&directory);
    add_symbol(&store, NODE_FUNCTION, "a.rs::Shape", "");
    add_symbol(&store, NODE_STRUCT, "a.rs::Shape", "pub");
    let facts = load(&store, &["a.rs::Shape"]);
    assert_eq!(facts.visibilities["a.rs::Shape"], "pub");
}

#[test]
fn an_import_counts_for_the_longest_file_that_its_id_begins_with() {
    let directory = tempfile::tempdir().expect("a directory");
    let store = open(&directory);
    for path in ["a.rs", "a.rs::b.rs", "c:", "d.rs"] {
        let quoted = cypher_str(path);
        add(&store, NODE_FILE, path, &[("path", &quoted)]);
    }
    for (id, is_resolved) in [
        ("a.rs::m::x", "false"),
        ("a.rs::y", "false"),
        ("a.rs::z", "true"),
        ("a.rs::b.rs::x", "false"),
        ("c:::x", "false"),
        ("d.rs::x", "true"),
        ("e.rs::x", "false"),
    ] {
        add(&store, NODE_IMPORT, id, &[("is_resolved", is_resolved)]);
    }
    let symbols = [
        "a.rs::f",
        "a.rs::m::g",
        "a.rs::b.rs::f",
        "c:::f",
        "d.rs::f",
        "e.rs::f",
    ];
    let facts = load(&store, &symbols);
    let file = |symbol: &str| facts.import_files.get(symbol).map(String::as_str);
    let owners = ["a.rs", "a.rs", "a.rs::b.rs", "c:", "d.rs"].map(Some);
    assert_eq!(
        symbols[..5].iter().map(|it| file(it)).collect::<Vec<_>>(),
        owners
    );
    assert_eq!(file("e.rs::f"), None);
    let counts = [("a.rs", 2), ("a.rs::b.rs", 1), ("c:", 1)];
    let counts = counts.map(|(file, count)| (file.to_string(), count));
    assert_eq!(facts.unresolved_imports, HashMap::from(counts));
}

/// The cost of an answer is the size of the graph, and not that times the
/// number of symbols.
#[test]
fn a_thousand_symbols_take_as_many_queries_as_one() {
    let directory = tempfile::tempdir().expect("a directory");
    let store = open(&directory);
    let name = |i: usize| format!("src/auth.rs::token_{i}");
    let row = |i: usize| {
        let text = cypher_str(&name(i));
        ["id", "name", "qualified_name"]
            .map(|column| (column.to_string(), text.clone()))
            .to_vec()
    };
    let rows: Vec<_> = (0..1_000).map(row).collect();
    store
        .bulk_insert_nodes(NODE_FUNCTION, &rows)
        .expect("nodes");
    add(&store, NODE_COMMUNITY, "c", &[]);
    join(&store, NODE_FUNCTION, &name(0), "c");
    add(
        &store,
        NODE_FILE,
        "src/auth.rs",
        &[("path", "'src/auth.rs'")],
    );
    let count = |name: &dyn Fn(usize) -> String, symbols: usize| {
        let symbols: Vec<String> = (0..symbols).map(name).collect();
        store.count_queries(|| {
            let report = check_gates(&store, &symbols).expect("a report");
            assert_eq!(report.summary.changed_symbols, symbols.len() as u64);
        })
    };
    assert_eq!(count(&name, 1_000), count(&name, 1));
    let absent = |i: usize| format!("src/absent.rs::f{i}");
    assert_eq!(count(&absent, 1_000), count(&absent, 1));
}

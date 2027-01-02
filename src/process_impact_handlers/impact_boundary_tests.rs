//! `get_impact` never answers `exact` of a graph that it could not read, its own or a sibling (ADR-0061).

use super::super::impact::{do_get_impact, run_get_impact};
use super::*;
use std::path::PathBuf;

/// A repository of one Rust file, indexed and resolved.
fn index(root: &Path, name: &str, source: &str) -> PathBuf {
    index_file(root, name, ("lib.rs", source))
}

/// A repository of one file, given as its name and its text. Its coverage is saved beside the graph, as
/// `index_codebase` does for a user: without that record every answer is a lower bound already.
fn index_file(root: &Path, name: &str, (file, source): (&str, &str)) -> PathBuf {
    let sources = root.join(name).join("src");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::write(sources.join(file), source).unwrap();
    let graph = root.join(name).join("graph");
    let indexed = crate::indexer::index_codebase(&sources, &graph).expect("index");
    let coverage = crate::indexer::coverage::coverage_path(&root.join(name));
    crate::indexer::coverage::save(&coverage, &indexed.coverage).expect("coverage");
    let store = graph_store::GraphStore::open_or_create(&graph).expect("open");
    crate::resolver::resolve_graph(&store).expect("resolve");
    graph
}

/// Takes from the graph a column that its call sites are read by.
fn damage(graph: &Path) {
    let store = graph_store::GraphStore::open_or_create(graph).expect("open");
    let drop_column = "ALTER TABLE CallSite DROP callee_name";
    store.execute_query(drop_column).expect("damage");
}

fn reasons(answer: &Value) -> Vec<&str> {
    let reasons = answer["epistemic_reasons"].as_array().expect("reasons");
    reasons.iter().filter_map(Value::as_str).collect()
}

#[test]
fn a_sibling_that_does_not_answer_makes_the_impact_a_lower_bound() {
    let tmp = tempfile::tempdir().unwrap();
    let graph = index(tmp.path(), "own", "pub fn pay() -> bool {\n    true\n}\n");
    let silent = index(tmp.path(), "silent", "pub fn shop() {}\n");
    let ask = |siblings: Value| {
        let mut asked = json!({ "graph_path": graph, "qualified_name": "lib.rs::pay" });
        asked["sibling_graphs"] = siblings;
        do_get_impact(&asked).expect("impact")
    };
    let answered = ask(json!([silent]));
    assert!(answered.get("sibling_graphs_skipped").is_none());
    assert_eq!(answered["foreign_callers_total"], 0);
    let unanswered = |answer: &Value| {
        let mut said = reasons(answer).into_iter();
        said.any(|it| it.starts_with("1 sibling graph(s) did not answer"))
    };
    assert!(!unanswered(&answered), "{answered}");

    damage(&silent);
    let absent = tmp.path().join("absent");
    for sibling in [&silent, &absent] {
        let answer = ask(json!([sibling]));
        assert_eq!(answer["sibling_graphs_skipped"], json!([sibling]));
        assert_eq!(answer["epistemic"], "lower-bound", "{answer}");
        assert!(unanswered(&answer), "{answer}");
    }
}

/// The id of a Java method ends in a number, which no call of another repository spells.
#[test]
fn a_sibling_that_calls_a_numbered_symbol_makes_the_impact_a_lower_bound() {
    let tmp = tempfile::tempdir().unwrap();
    let library = "public class Till {\n  public static boolean pay() { return true; }\n}\n";
    let shop = "class Shop {\n  void sell() { Till.pay(); }\n}\n";
    let graph = index_file(tmp.path(), "own", ("Till.java", library));
    let sibling = index_file(tmp.path(), "shop", ("Shop.java", shop));
    let pay = json!({ "graph_path": graph, "qualified_name": "Till.java::Till::pay#1" });
    let alone = do_get_impact(&pay).expect("impact");
    assert_eq!(alone["epistemic"], "exact", "{alone}");

    let mut asked = pay;
    asked["sibling_graphs"] = json!([sibling]);
    let answer = do_get_impact(&asked).expect("impact");
    assert_eq!(answer["foreign_callers_total"], 1, "{answer}");
    assert_eq!(answer["epistemic"], "lower-bound", "{answer}");
    let crossed = |it: &&str| it.starts_with("1 cross-repo caller(s)");
    assert!(reasons(&answer).iter().any(crossed), "{answer}");
}

/// Review of #677: a file with a syntax error is no gap only in a graph where the resolver wrote which methods it names.
/// A graph of an earlier release, or one that changed since, keeps the gap.
#[test]
fn a_java_answer_is_exact_only_over_a_whole_pass_of_the_resolver() {
    let tmp = tempfile::tempdir().unwrap();
    let sources = tmp.path().join("own").join("src");
    std::fs::create_dir_all(&sources).unwrap();
    let broken = "class Broken {\n  void run(Api a) { a.refresh( ; }\n}\n";
    std::fs::write(sources.join("Broken.java"), broken).unwrap();
    let api = "class Api {\n  void refresh() {}\n  void calm() {}\n}\n";
    let graph = index_file(tmp.path(), "own", ("Api.java", api));
    let ask = |name: &str| {
        let asked =
            json!({ "graph_path": graph, "qualified_name": format!("Api.java::Api::{name}") });
        let answer = do_get_impact(&asked).expect("impact");
        let said = answer["epistemic"].as_str();
        said.unwrap_or_else(|| panic!("{answer}")).to_owned()
    };
    assert_eq!(ask("calm#2"), "exact");
    assert_eq!(ask("refresh#1"), "lower-bound");
    let changed = |change: &dyn Fn(&graph_store::GraphStore)| {
        change(&graph_store::GraphStore::open_or_create(&graph).expect("open"));
    };
    changed(&|it| it.set_java_pass(false).expect("the marker"));
    assert_eq!(ask("calm#2"), "lower-bound");
    changed(&|it| it.set_java_pass(true).expect("the marker"));
    assert_eq!(ask("calm#2"), "exact");

    // A row that cannot be read hides what its file calls, until an index writes it again.
    changed(&|it| {
        let query = "MATCH (n:JavaUnit) WHERE n.file = 'Broken.java' DELETE n";
        it.execute_query(query).expect("one row less");
        let mut rows = vec![("Broken.java".to_owned(), b"no frame".to_vec())];
        it.write_java_units(&mut rows).expect("a damaged row");
        crate::resolver::resolve_graph(it).expect("resolve");
    });
    assert_eq!(ask("calm#2"), "lower-bound");

    // As the release before wrote it: another form, and neither table.
    changed(&|it| {
        for query in [
            "MATCH (m) WHERE m.id = 'java_fact_form' SET m.value = '1'",
            "DROP TABLE JavaUnit",
            "DROP TABLE JavaDoubt",
        ] {
            it.execute_query(query).expect("an older graph");
        }
    });
    assert_eq!(ask("calm#2"), "lower-bound");
    assert_eq!(ask("refresh#1"), "lower-bound");
    changed(&|it| assert!(!it.has_node_table("JavaDoubt").expect("the tables")));
}

/// Review of #680: the calls of a file whose row is refused went to the one method of their name in the graph.
#[test]
fn a_file_whose_facts_are_refused_has_no_call_bound_by_its_name() {
    let tmp = tempfile::tempdir().unwrap();
    let sources = tmp.path().join("src");
    std::fs::create_dir_all(&sources).unwrap();
    for (name, text) in [
        (
            "Caller.java",
            "class Caller extends x.Base {\n  void run() { pay(); }\n}\n",
        ),
        ("Other.java", "class Other {\n  void pay() {}\n}\n"),
    ] {
        std::fs::write(sources.join(name), text).unwrap();
    }
    let graph = tmp.path().join("graph");
    crate::indexer::index_codebase(&sources, &graph).expect("index");
    let store = graph_store::GraphStore::open_or_create(&graph).expect("open");
    let query = "MATCH (n:JavaUnit) WHERE n.file = 'Caller.java' DELETE n";
    store.execute_query(query).expect("one row less");
    let mut rows = vec![("Caller.java".to_owned(), b"no frame".to_vec())];
    store.write_java_units(&mut rows).expect("a damaged row");
    crate::resolver::resolve_graph(&store).expect("resolve");
    let rows = |query: &str| store.execute_query(query).expect("an answer").rows;
    let site = rows("MATCH (c:CallSite) RETURN c.callee_name, c.unresolved_detail");
    assert_eq!(site, [["pay", "java_open_type"]]);
    let calls = "MATCH (:Method)-[r:Calls_Method_Method]->(:Method) RETURN r.confidence";
    assert!(
        rows(calls).is_empty(),
        "the other class is bound by its name"
    );
}

/// Review of #677: a build decodes its Java sources by a setting of its own (JLS §3.1). Each of these clients calls both
/// methods for a `javac -encoding` that names its encoding; what the decoding lost here is a doubt.
#[test]
fn a_caller_in_another_encoding_leaves_a_doubt() {
    let client = "class Client { void t(Api a) { a.refresh(); a.créer(); } }\n";
    let calm = "// été\nclass Client { String t(Api a) { a.refresh(); return \"été\"; } }\n";
    let wide = |it: &str, unit: fn(u16) -> [u8; 2]| it.encode_utf16().flat_map(unit).collect();
    let utf32 = |it: &str| it.chars().flat_map(|c| (c as u32).to_be_bytes()).collect();
    let latin = |it: &str| it.chars().map(|c| c as u8).collect::<Vec<u8>>();
    let marked = |mark: [u8; 2], it: Vec<u8>| [mark.to_vec(), it].concat();
    let xml = "<bean class=\"p.Api\" init-method=\"refresh\"/>\n";
    let (both, one, none) = (
        ["lower-bound", "lower-bound"],
        ["exact", "lower-bound"],
        ["exact", "exact"],
    );
    let cases: [(&str, Vec<u8>, [&str; 2]); 11] = [
        ("Client.java", client.into(), none),
        ("Client.java", wide(client, u16::to_le_bytes), both),
        ("Client.java", wide(client, u16::to_be_bytes), both),
        (
            "Client.java",
            marked([0xff, 0xfe], wide(client, u16::to_le_bytes)),
            both,
        ),
        (
            "Client.java",
            marked([0xfe, 0xff], wide(client, u16::to_be_bytes)),
            both,
        ),
        ("Client.java", utf32(client), both),
        ("Client.java", latin(client), both),
        // The accents of a comment and of a literal hide no call.
        ("Client.java", latin(calm), none),
        ("run.groovy", latin("new Api().créer()\n"), one),
        ("beans.xml", wide(xml, u16::to_le_bytes), both),
        // `class Client{void t(Api a){a.refresh();}}` in the code page 037 of IBM.
        ("Client.java", EBCDIC.into(), both),
    ];
    let api = "class Api {\n  void refresh() {}\n  void créer() {}\n}\n";
    for (index, (file, bytes, expected)) in cases.into_iter().enumerate() {
        let tmp = tempfile::tempdir().unwrap();
        let sources = tmp.path().join("own").join("src");
        std::fs::create_dir_all(&sources).unwrap();
        std::fs::write(sources.join(file), bytes).unwrap();
        let graph = index_file(tmp.path(), "own", ("Api.java", api));
        let ask = |name: &str| {
            let name = format!("Api.java::Api::{name}");
            let asked = json!({ "graph_path": graph, "qualified_name": name });
            do_get_impact(&asked).expect("impact")["epistemic"].clone()
        };
        assert_eq!([ask("refresh#1"), ask("créer#2")], expected, "case {index}");
    }
}

const EBCDIC: &[u8] = b"\x83\x93\x81\xa2\xa2\x40\xc3\x93\x89\x85\x95\xa3\xc0\xa5\x96\x89\x84\x40\xa3\x4d\xc1\x97\x89\x40\x81\x5d\xc0\x81\x4b\x99\x85\x86\x99\x85\xa2\x88\x4d\x5d\x5e\xd0\xd0\x25";

#[test]
fn a_graph_that_cannot_be_read_has_no_impact() {
    let tmp = tempfile::tempdir().unwrap();
    let graph = index(tmp.path(), "own", "pub fn pay() -> bool {\n    true\n}\n");
    damage(&graph);
    let answer = run_get_impact(&json!({ "graph_path": graph, "qualified_name": "lib.rs::pay" }));
    assert_eq!(answer["status"], "error", "{answer}");
    let said = answer["message"].as_str().unwrap();
    assert!(said.contains("callee_name"), "{said}");
    assert!(answer.get("epistemic").is_none());
}

//! A sibling graph that does not answer is named in the answer (issue #352): nothing is known of what it holds.

use super::*;

fn refuse(path: &Path) -> Result<(), String> {
    Err(format!(
        "graph_handle_in_use: {} is held by a running request",
        path.display()
    ))
}

/// A graph where `caller` calls `f`, which it does not define.
fn a_caller_of_f(path: &Path) -> GraphStore {
    let store = GraphStore::open_or_create(path).expect("create");
    store.create_schema().expect("schema");
    let site = "CREATE (:CallSite {id: 'm.rs::caller::call@1:2', callee_name: 'f'})";
    store.execute_query(site).expect("call site");
    store
}

fn siblings_at(paths: &[&Path]) -> SiblingGraphs {
    let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    SiblingGraphs::from_arg(&json!({ "sibling_graphs": paths }), Path::new("/self"))
}

// The hook is per thread and each test runs on its own thread, so registering
// a refusing one here leaves every other test alone.
#[test]
fn a_sibling_refused_as_held_is_named_by_every_question() {
    let tmp = tempfile::tempdir().expect("tmp");
    let path = tmp.path().join("g");
    drop(a_caller_of_f(&path));
    let siblings = siblings_at(&[&path]);
    let answer = foreign_callers(&siblings, "f");
    assert_eq!((answer.found.len(), answer.skipped.len()), (1, 0));

    graph_store::register_release_hook(refuse);
    let held = [path.display().to_string()];
    assert_eq!(foreign_callers(&siblings, "f").skipped, held);
    assert_eq!(resolve_definition(&siblings, "f").skipped, held);
    let targets = ["f".to_string()];
    assert_eq!(cross_repo_resolvable(&siblings, &targets).skipped, held);
    assert_eq!(federated_search(&siblings, "f", 1).skipped, held);
}

/// Its failed read used to count as "no caller here".
#[test]
fn a_sibling_whose_read_fails_is_named_and_the_others_answer() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (whole, damaged) = (tmp.path().join("whole"), tmp.path().join("damaged"));
    drop(a_caller_of_f(&whole));
    let store = a_caller_of_f(&damaged);
    let drop_column = "ALTER TABLE CallSite DROP callee_name";
    store.execute_query(drop_column).expect("damage");
    drop(store);
    let answer = foreign_callers(&siblings_at(&[&damaged, &whole]), "f");
    let repos: Vec<&str> = answer.found.iter().map(|c| c.repo.as_str()).collect();
    assert_eq!(repos, [whole.display().to_string()]);
    assert_eq!(answer.skipped, [damaged.display().to_string()]);
}

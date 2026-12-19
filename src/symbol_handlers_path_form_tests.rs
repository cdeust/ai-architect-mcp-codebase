use super::{build_fixture, graph_store::GraphStore, json, run_resolve_graph};

const CALLS: &str =
    "MATCH (a:Function)-[:Calls_Function_Function]->(b:Function) RETURN a.id,b.id ORDER BY a.id,b.id";

#[test]
fn resolve_graph_requires_current_repo_path_form_before_materializing_calls() {
    for form in [None, Some("1"), Some("2")] {
        let (_guard, graph) = build_fixture("resolve-path-form");
        {
            let store = GraphStore::open_or_create(&graph).unwrap();
            assert!(!store.execute_query(CALLS).unwrap().rows.is_empty());
            // A standalone resolve would restore these calls on a current
            // index. Leave no pre-existing edge that could hide a materialization.
            store
                .execute_query(
                    "MATCH (:Function)-[r:Calls_Function_Function]->(:Function) DELETE r",
                )
                .unwrap();
            match form {
                None => store
                    .execute_query("MATCH (m:GraphMarker {id: 'repo_path_form'}) DELETE m")
                    .unwrap(),
                Some(value) => store
                    .execute_query(&format!(
                        "MATCH (m:GraphMarker {{id: 'repo_path_form'}}) SET m.value = '{value}'"
                    ))
                    .unwrap(),
            };
        }

        let out = run_resolve_graph(&json!({"graph_path": graph}));
        let store = GraphStore::open_or_create(&graph).unwrap();
        let calls = store.execute_query(CALLS).unwrap().rows;
        if form == Some("2") {
            assert_eq!(out["status"], "ok", "{out}");
            assert!(!calls.is_empty(), "current form restores the known calls");
        } else {
            assert_eq!(out["status"], "error", "form {form:?}: {out}");
            assert_eq!(out["reason"], "resolve_failed");
            assert!(
                out["message"]
                    .as_str()
                    .unwrap()
                    .contains("graph lacks canonical repo-relative path identities"),
                "form {form:?}: {out}"
            );
            assert!(
                calls.is_empty(),
                "form {form:?} materialized calls: {calls:?}"
            );
        }
    }
}

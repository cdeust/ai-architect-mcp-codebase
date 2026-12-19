use super::*;

#[test]
fn joins_exact_nodes_and_breaks_the_join_on_a_different_base() {
    let tmp = tempfile::tempdir().unwrap();
    let g = graph(&tmp.path().join("graph"));
    let m = manifest();
    let profile = hash(b"production");
    let tenant = hash(b"tenant");
    let a = angular(&profile, "/api/labels", &hash(TS.as_bytes()));
    let j = java("org.springframework.web.bind.annotation.GetMapping");
    let r = checked(&g, &m, &a, std::slice::from_ref(&j), &profile).unwrap();
    assert_eq!(r["authority"], "declared_source_and_profile_only");
    assert_eq!(r["matches"][0]["client_id"], CALL);
    assert_eq!(r["matches"][0]["handler_id"], METHOD);
    let at = angular(&tenant, "/tenant/api/labels", &hash(TS.as_bytes()));
    assert_eq!(
        checked(&g, &m, &at, std::slice::from_ref(&j), &profile),
        Err(Refusal::WrongProfile)
    );
    assert_eq!(
        checked(&g, &m, &at, &[j], &tenant).unwrap()["matches"],
        json!([])
    );
}
#[test]
fn refuses_stale_files_wrong_annotation_and_duplicate_routes() {
    let tmp = tempfile::tempdir().unwrap();
    let g = graph(&tmp.path().join("graph"));
    let m = manifest();
    let profile = hash(b"production");
    let a = angular(&profile, "/api/labels", &hash(TS.as_bytes()));
    assert_eq!(
        checked(&g, &m, &a, &[java("example.GetMapping")], &profile),
        Err(Refusal::WrongInput)
    );
    let j = java("org.springframework.web.bind.annotation.GetMapping");
    assert_eq!(
        checked(&g, &m, &a, &[j.clone(), j.clone()], &profile),
        Err(Refusal::AmbiguousRoute)
    );
    let mut moved = manifest();
    let mut changed: FileManifest = serde_json::from_slice(&moved).unwrap();
    changed.files.get_mut(TS).unwrap().content_hash = hash(b"new source");
    moved = serde_json::to_vec(&changed).unwrap();
    assert_eq!(
        checked(&g, &moved, &a, &[j], &profile),
        Err(Refusal::StaleIndex)
    );
}
#[test]
fn handler_requires_one_structural_owner_with_the_declared_java_package() {
    let tmp = tempfile::tempdir().unwrap();
    let g = graph(&tmp.path().join("graph"));
    let m = manifest();
    let profile = hash(b"production");
    let a = angular(&profile, "/api/labels", &hash(TS.as_bytes()));
    let mut supplied = java("org.springframework.web.bind.annotation.GetMapping");
    let evaluate = |fact: &Value| measured(&g, &m, &a, std::slice::from_ref(fact), &profile);
    let (accepted, counts) = evaluate(&supplied).unwrap();
    assert_eq!(accepted["matches"][0]["handler_id"], METHOD);
    assert_eq!(
        counts,
        CandidateReads {
            queries: 2,
            candidate_rows: 2
        }
    );

    supplied["owner"] = json!("another.Label");
    assert_eq!(evaluate(&supplied), Err(Refusal::MissingNode));
    supplied["owner"] = json!("example.Label");
    let method = cypher_str(METHOD);
    g.execute_query(&format!(
        "MATCH (:Struct)-[r:HasMethod_Struct_Method]->(:Method {{id:{method}}}) DELETE r"
    ))
    .unwrap();
    assert_eq!(evaluate(&supplied), Err(Refusal::MissingNode));

    check_owner_types(&g, &evaluate, &mut supplied, &method);

    bind_owner(
        &g,
        METHOD,
        "Struct",
        "service/Label.java::Label",
        "example:Label",
    );
    bind_owner(
        &g,
        METHOD,
        "Trait",
        "service/Label.java::Extra",
        "another:Label",
    );
    assert_eq!(evaluate(&supplied), Err(Refusal::MissingNode));
}

fn check_owner_types(
    g: &GraphStore,
    evaluate: &impl Fn(&Value) -> Result<(Value, CandidateReads), Refusal>,
    supplied: &mut Value,
    method: &str,
) {
    bind_owner(g, METHOD, "Struct", "service/Label.java::Label", ":Label");
    supplied["owner"] = json!("Label");
    assert_eq!(
        evaluate(supplied).unwrap().0["matches"][0]["handler_id"],
        METHOD
    );
    g.execute_query(&format!(
        "MATCH (:Struct)-[r:HasMethod_Struct_Method]->(:Method {{id:{method}}}) DELETE r"
    ))
    .unwrap();
    supplied["owner"] = json!("example.Label");

    for label in ["Enum", "Trait"] {
        bind_owner(
            g,
            METHOD,
            label,
            "service/Label.java::Label",
            "example:Label",
        );
        assert_eq!(
            evaluate(supplied).unwrap().0["matches"][0]["handler_id"],
            METHOD
        );
        g.execute_query(&format!(
            "MATCH (:{label})-[r:HasMethod_{label}_Method]->(:Method {{id:{method}}}) DELETE r"
        ))
        .unwrap();
    }
}

use super::*;

#[test]
#[ignore = "manual witness with previously generated public JHipster graph and compiler outputs"]
fn public_jhipster_graph() {
    let root = std::env::var("CODEBASE_JHIPSTER_COMPILER_WITNESS").unwrap();
    let base = std::path::Path::new(&root);
    let manifest = fs::read(base.join("file_manifest.json")).unwrap();
    let a = fs::read(base.join("angular.json")).unwrap();
    let j = fs::read(base.join("spring.jsonl")).unwrap();
    let oracle: Value =
        serde_json::from_slice(&fs::read(base.join("oracle.json")).unwrap()).unwrap();
    let g = GraphStore::open_sealed_read_only(&base.join("graph")).unwrap();
    let metadata = fs::read(base.join("meta.json")).unwrap();
    let analysis_seal = fs::read(base.join("graph.analysis_seal.json")).unwrap();
    let result = correlate(
        &g,
        IndexEvidence {
            manifest: &manifest,
            metadata: &metadata,
            analysis_seal: &analysis_seal,
        },
        &a,
        &j,
        Expected {
            snapshot: oracle["snapshot"].as_str().unwrap(),
            manifest_sha256: oracle["graph_manifest_sha256"].as_str().unwrap(),
            profile_sha256: oracle["angular_profile_sha256"].as_str().unwrap(),
            angular_facts_sha256: oracle["angular_facts_sha256"].as_str().unwrap(),
            spring_facts_sha256: oracle["java_facts_sha256"].as_str().unwrap(),
            http_declaration_sha256:
                "dc7add0264bebdd676b057fc44dd7ec5e5a10b23ed7fffc65f8dc47dc18e81f4",
            spring_web_sha256: "ef4359e641b60aeeb5d3d2cdb0de7d0bad1f37a5f2e47c51b908539475d5f833",
            frontend: "src/main/webapp",
            backend: "src/main/java",
        },
    )
    .unwrap();
    let r = serde_json::to_value(result).unwrap();
    assert_jhipster_pairs(&r, &oracle);
    println!("{}", serde_json::to_string_pretty(&r).unwrap());
}

fn assert_jhipster_pairs(r: &Value, oracle: &Value) {
    let rows = r["matches"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for expected in oracle["matched"].as_array().unwrap() {
        let row = rows
            .iter()
            .find(|row| row["client_id"] == expected["client_id"])
            .unwrap();
        for field in [
            "handler_id",
            "client_line",
            "handler_start_line",
            "client_utf8",
            "handler_utf8",
        ] {
            assert_eq!(row[field], expected[field], "{field}");
        }
    }
}

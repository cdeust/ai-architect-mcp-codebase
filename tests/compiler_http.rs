use ai_architect_mcp::{
    compiler_http::{
        correlate, correlate_with_metrics, CandidateReads, Expected, IndexEvidence, Refusal,
    },
    graph_store::{cypher_str, GraphStore},
    indexer::manifest::{hash_bytes as hash, FileManifest, FileState, IndexScope},
};
use serde_json::{json, Value};
use std::fs;

#[path = "compiler_http/input_pins.rs"]
mod input_pins;

const SHA: &str = "cd6f935f6733d51b7051d1f50d418263ebc0dcd2";
const TS: &str = "web/label.ts";
const JAVA: &str = "service/Label.java";
const CALL: &str = "web/label.ts::Api::get::call@7:11#40-60";
const METHOD: &str = "service/Label.java::Label::labels#0";

fn manifest() -> Vec<u8> {
    let mut m = FileManifest::new();
    m.scope = Some(IndexScope {
        indexer_version: Some("test".to_owned()),
        language: None,
        dependency_scope: "none".to_owned(),
        exclude_dirs: Vec::new(),
        full_ast: false,
    });
    for file in [TS, JAVA, "angular.json", "build/defines.ts"] {
        m.files.insert(
            file.to_owned(),
            FileState {
                mtime_ns: 0,
                size: 100,
                content_hash: hash(file.as_bytes()),
            },
        );
    }
    serde_json::to_vec(&m).unwrap()
}
fn angular(profile: &str, path: &str, fingerprint: &str) -> Value {
    json!({
        "schema":"angular-declared-http-facts/v1", "snapshot":SHA, "profileSha256":profile,
        "profile":{"authority":"declared_build_inputs_only","pluginExecution":false,
          "files":[{"file":"angular.json","sha256":hash(b"angular.json")}],
          "plugins":[{"file":"build/defines.ts","sha256":hash(b"build/defines.ts")}]},
        "rows":[{"verb":"GET","path":path,"site":{"file":TS,"sha256":fingerprint,"line":7,"startByte":40,"endByte":60},
          "evidence":[{"kind":"http-client-signature","file":"node_modules/@angular/common/types/http.d.ts","sha256":hash(b"types")}]}],
    })
}
fn java(annotation: &str) -> Value {
    json!({"snapshot":SHA,"file":"Label.java","file_sha256":hash(JAVA.as_bytes()),"owner":"example.Label",
           "method":"labels","verb":"GET","path":"/api/labels","annotation":annotation,"utf8_start":15,"utf8_end_exclusive":50,
           "start_line":3,"end_line":5,"mapping_line":3,"spring_web_sha256":hash(b"spring"),"javac_error_count":0})
}
fn graph(path: &std::path::Path) -> GraphStore {
    let graph = GraphStore::open_or_create(path).unwrap();
    graph.create_schema().unwrap();
    graph
        .execute_query(&format!(
            "CREATE (:CallSite {{id:'{CALL}', language:'typescript',line:7}})"
        ))
        .unwrap();
    insert_method(&graph, METHOD, "labels", 3, 5);
    graph
}
fn measured(
    graph: &GraphStore,
    manifest: &[u8],
    angular: &Value,
    java: &[Value],
    profile: &str,
) -> Result<(Value, CandidateReads), Refusal> {
    let a = serde_json::to_vec(angular).unwrap();
    let j = java
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let seal = json!({"manifest_sha256":hash(manifest)}).to_string();
    let meta = json!({"commit_sha":SHA}).to_string();
    correlate_with_metrics(
        graph,
        IndexEvidence {
            manifest,
            metadata: meta.as_bytes(),
            analysis_seal: seal.as_bytes(),
        },
        &a,
        j.as_bytes(),
        Expected {
            snapshot: SHA,
            manifest_sha256: &hash(manifest),
            profile_sha256: profile,
            angular_facts_sha256: &hash(&a),
            spring_facts_sha256: &hash(j.as_bytes()),
            http_declaration_sha256: &hash(b"types"),
            spring_web_sha256: &hash(b"spring"),
            frontend: "web",
            backend: "service",
        },
    )
    .map(|(value, metrics)| (serde_json::to_value(value).unwrap(), metrics))
}
fn checked(
    graph: &GraphStore,
    manifest: &[u8],
    angular: &Value,
    java: &[Value],
    profile: &str,
) -> Result<Value, Refusal> {
    measured(graph, manifest, angular, java, profile).map(|(value, _)| value)
}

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
fn insert_site(g: &GraphStore, id: &str, line: u64) {
    g.insert_node(
        "CallSite",
        &[
            ("id", &cypher_str(id)),
            ("language", "'typescript'"),
            ("line", &line.to_string()),
        ],
    )
    .unwrap();
}
fn insert_method(g: &GraphStore, id: &str, name: &str, start: u64, end: u64) {
    g.insert_node(
        "Method",
        &[
            ("id", &cypher_str(id)),
            ("language", "'java'"),
            ("name", &cypher_str(name)),
            ("start_line", &start.to_string()),
            ("end_line", &end.to_string()),
        ],
    )
    .unwrap();
    let declaring_type = id.split_once("::").unwrap().0.to_owned() + "::Label";
    bind_owner(g, id, "Struct", &declaring_type, "example:Label");
}

fn bind_owner(g: &GraphStore, method: &str, label: &str, id: &str, owner: &str) {
    let (method, id, owner) = (cypher_str(method), cypher_str(id), cypher_str(owner));
    g.execute_query(&format!(
        "MERGE (o:{label} {{id:{id}}}) SET o.java_owner={owner}, o.language='java' WITH o MATCH (m:Method {{id:{method}}}) CREATE (o)-[:HasMethod_{label}_Method]->(m)"
    ))
    .unwrap();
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

    bind_owner(&g, METHOD, "Struct", "service/Label.java::Label", ":Label");
    supplied["owner"] = json!("Label");
    assert_eq!(
        evaluate(&supplied).unwrap().0["matches"][0]["handler_id"],
        METHOD
    );
    g.execute_query(&format!(
        "MATCH (:Struct)-[r:HasMethod_Struct_Method]->(:Method {{id:{method}}}) DELETE r"
    ))
    .unwrap();
    supplied["owner"] = json!("example.Label");

    for label in ["Enum", "Trait"] {
        bind_owner(
            &g,
            METHOD,
            label,
            "service/Label.java::Label",
            "example:Label",
        );
        assert_eq!(
            evaluate(&supplied).unwrap().0["matches"][0]["handler_id"],
            METHOD
        );
        g.execute_query(&format!(
            "MATCH (:{label})-[r:HasMethod_{label}_Method]->(:Method {{id:{method}}}) DELETE r"
        ))
        .unwrap();
    }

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

#[cfg(unix)]
#[test]
fn check_posix_paths_with_distinct_backslash_graph_files() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("repo");
    let graph = tmp.path().join("graph");
    let manifest = tmp.path().join("manifest.json");
    // The separator-looking spellings really coexist on disk in Unix. Index
    // both, with identical bytes so a digest alone cannot distinguish them.
    let ts = "class Api { get() { return this.http.get('/api/labels'); } }";
    let jvm = "class Label { void labels() {} }";
    for (name, body) in [
        (TS, ts),
        (JAVA, jvm),
        ("angular.json", "angular.json"),
        ("config/defines.ts", "build/defines.ts"),
    ] {
        let path = source.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
    }
    fs::write(source.join(TS.replace('/', "\\")), ts).unwrap();
    fs::write(source.join(JAVA.replace('/', "\\")), jvm).unwrap();
    let options = ai_architect_mcp::indexer::IndexOptions::default();
    ai_architect_mcp::indexer::index_codebase_with_language(&source, &graph, &options).unwrap();
    ai_architect_mcp::indexer::write_full_manifest(&source, &manifest, &options).unwrap();
    let g = GraphStore::open_or_create(&graph).unwrap();
    let encoded = fs::read(&manifest).unwrap();
    let mut m: FileManifest = serde_json::from_slice(&encoded).unwrap();
    for file in [TS, JAVA] {
        assert_eq!(
            m.files[file].content_hash,
            m.files[&file.replace('/', "\\")].content_hash
        );
    }
    let calls = g
        .execute_query("MATCH (c:CallSite) RETURN c.id")
        .unwrap()
        .rows;
    assert_eq!(calls.len(), 2);
    let call = &calls.iter().find(|row| row[0].starts_with(TS)).unwrap()[0];
    let span = call.rsplit_once('#').unwrap().1;
    let (begin, end) = span.split_once('-').unwrap();
    let handlers = g
        .execute_query("MATCH (m:Method) WHERE m.name = 'labels' RETURN m.id")
        .unwrap()
        .rows;
    assert_eq!(handlers.len(), 2);
    let handler = &handlers
        .iter()
        .find(|row| row[0].starts_with(JAVA))
        .unwrap()[0];
    let profile = hash(b"production");
    let mut a = angular(&profile, "/api/labels", &hash(ts.as_bytes()));
    a["profile"]["plugins"][0]["file"] = json!("config/defines.ts");
    let site = &mut a["rows"][0]["site"];
    site["line"] = json!(1);
    site["startByte"] = json!(begin.parse::<u64>().unwrap());
    site["endByte"] = json!(end.parse::<u64>().unwrap());
    let mut j = [java("org.springframework.web.bind.annotation.GetMapping")];
    j[0]["file_sha256"] = json!(hash(jvm.as_bytes()));
    j[0]["owner"] = json!("Label");
    j[0]["start_line"] = json!(1);
    j[0]["end_line"] = json!(1);
    j[0]["mapping_line"] = json!(1);
    j[0]["utf8_start"] = json!(14);
    j[0]["utf8_end_exclusive"] = json!(30);
    let (r, work) = measured(&g, &encoded, &a, &j, &profile).unwrap();
    assert_eq!(r["matches"].as_array().unwrap().len(), 1);
    assert_eq!(r["matches"][0]["client_id"], *call);
    assert_eq!(r["matches"][0]["handler_id"], *handler);
    assert_eq!(
        work,
        CandidateReads {
            queries: 2,
            candidate_rows: 2
        }
    );

    g.execute_query(&format!(
        "MATCH (c:CallSite {{id: {}}}) DETACH DELETE c",
        cypher_str(call)
    ))
    .unwrap();
    assert_eq!(
        checked(&g, &encoded, &a, &j, &profile),
        Err(Refusal::MissingNode)
    );
    let client = m.files.remove(TS).unwrap();
    assert_eq!(
        checked(&g, &serde_json::to_vec(&m).unwrap(), &a, &j, &profile),
        Err(Refusal::StaleIndex)
    );
    m.files.insert(TS.to_uppercase(), client);
    assert_eq!(
        checked(&g, &serde_json::to_vec(&m).unwrap(), &a, &j, &profile),
        Err(Refusal::StaleIndex)
    );
}

#[test]
fn two_candidate_queries_for_128_pairs_with_distractors() {
    const PAIRS: u64 = 128;
    let tmp = tempfile::tempdir().unwrap();
    let g = GraphStore::open_or_create(&tmp.path().join("graph")).unwrap();
    g.create_schema().unwrap();
    let mut manifest: FileManifest = serde_json::from_slice(&manifest()).unwrap();
    for file in [TS, JAVA] {
        manifest.files.get_mut(file).unwrap().size = 100_000;
    }
    let m = serde_json::to_vec(&manifest).unwrap();
    let profile = hash(b"production");
    let mut doc = angular(&profile, "/api/labels", &hash(TS.as_bytes()));
    let mut js = Vec::new();
    let mut cs = Vec::new();
    for i in 0..PAIRS {
        let path = format!("/api/r{i}");
        let mut a = angular(&profile, &path, &hash(TS.as_bytes()))["rows"][0].clone();
        let line = i + 10;
        let start = 40 + i * 100;
        let end = start + 20;
        a["site"]["line"] = json!(line);
        a["site"]["startByte"] = json!(start);
        a["site"]["endByte"] = json!(end);
        insert_site(
            &g,
            &format!("{TS}::Api::get::call@{line}:11#{start}-{end}"),
            line,
        );
        // Same requested file/line, different byte span: a real candidate row,
        // but not evidence for the declared call.
        let other_start = end + 4;
        let other_end = other_start + 5;
        insert_site(
            &g,
            &format!("{TS}::Api::get::call@{line}:42#{other_start}-{other_end}"),
            line,
        );
        insert_site(
            &g,
            &format!("other/irrelevant.ts::Api::get::call@{line}:11#{start}-{end}"),
            line,
        );
        let mut j = java("org.springframework.web.bind.annotation.GetMapping");
        let method = format!("labels{i}");
        j["path"] = json!(path);
        j["method"] = json!(method);
        j["start_line"] = json!(line);
        j["end_line"] = json!(line + 2);
        j["mapping_line"] = json!(line);
        insert_method(
            &g,
            &format!("{JAVA}::Label::{method}#0"),
            &method,
            line,
            line + 2,
        );
        insert_method(
            &g,
            &format!("other/Label.java::Label::{method}#0"),
            &method,
            line,
            line + 2,
        );
        cs.push(a);
        js.push(j);
    }
    doc["rows"] = json!(cs);
    let (result, work) = measured(&g, &m, &doc, &js, &profile).unwrap();
    assert_eq!(result["matches"].as_array().unwrap().len(), PAIRS as usize);
    assert_eq!(
        work,
        CandidateReads {
            queries: 2,
            candidate_rows: (3 * PAIRS) as usize
        }
    );
    println!("pairs={PAIRS}, tables=2, parameterized_global_passes={}, candidate_rows={}, irrelevant_graph_rows={}",
        work.queries,work.candidate_rows,2*PAIRS);
}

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
    println!("{}", serde_json::to_string_pretty(&r).unwrap());
}

#[test]
fn candidate_limit_applies_to_requested_coordinates_not_cross_product() {
    const TS2: &str = "web/another.ts";
    const CAP: usize = 2048;
    let tmp = tempfile::tempdir().unwrap();
    let g = graph(&tmp.path().join("graph"));
    let profile = hash(b"production");
    let mut m: FileManifest = serde_json::from_slice(&manifest()).unwrap();
    m.files.insert(
        TS2.to_owned(),
        FileState {
            mtime_ns: 0,
            size: 100,
            content_hash: hash(TS2.as_bytes()),
        },
    );
    let encoded = serde_json::to_vec(&m).unwrap();
    let mut a = angular(&profile, "/api/labels", &hash(TS.as_bytes()));
    let mut another = angular(&profile, "/api/another", &hash(TS2.as_bytes()))["rows"][0].clone();
    another["site"]["file"] = json!(TS2);
    another["site"]["line"] = json!(9);
    a["rows"].as_array_mut().unwrap().push(another);
    let j = java("org.springframework.web.bind.annotation.GetMapping");
    let mut j2 = j.clone();
    j2["path"] = json!("/api/another");
    j2["method"] = json!("another");
    j2["start_line"] = json!(4);
    j2["mapping_line"] = json!(4);
    insert_method(&g, "service/Label.java::Label::another#0", "another", 4, 5);
    insert_site(&g, "web/another.ts::Api::get::call@9:11#40-60", 9);
    let js = [j, j2];

    let overscan = |file: &str, line: u64, n: usize| {
        let props: Vec<_> = (0..n)
            .map(|i| {
                vec![
                    (
                        "id".to_owned(),
                        cypher_str(&format!(
                            "{file}::Api::get::call@{line}:42#{}-{}",
                            100 + i,
                            101 + i
                        )),
                    ),
                    ("language".to_owned(), "'typescript'".to_owned()),
                    ("line".to_owned(), line.to_string()),
                ]
            })
            .collect();
        g.bulk_insert_nodes("CallSite", &props).unwrap();
    };
    // line 9 is requested for TS2, not for TS. These rows used to consume
    // all output budget before the in-memory file + span validation.
    overscan(TS, 9, CAP + 1);
    let (result, work) = measured(&g, &encoded, &a, &js, &profile).unwrap();
    assert_eq!(result["matches"].as_array().unwrap().len(), 2);
    assert_eq!(
        work,
        CandidateReads {
            queries: 2,
            candidate_rows: 4
        }
    );

    // At the actual cap the two client rows still resolve unambiguously,
    // alongside the changed-span decoys on a requested coordinate.
    overscan(TS, 7, CAP - 2);
    let (result, work) = measured(&g, &encoded, &a, &js, &profile).unwrap();
    assert_eq!(result["matches"].as_array().unwrap().len(), 2);
    assert_eq!(
        work,
        CandidateReads {
            queries: 2,
            candidate_rows: CAP + 2
        }
    );
    insert_site(&g, "web/label.ts::Api::get::call@7:42#9000-9001", 7);
    assert_eq!(
        checked(&g, &encoded, &a, &js, &profile),
        Err(Refusal::CandidateLimitExceeded)
    );
}

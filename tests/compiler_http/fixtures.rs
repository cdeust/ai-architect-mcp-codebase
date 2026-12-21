use super::{
    correlate_with_metrics, cypher_str, hash, json, CandidateReads, Expected, FileManifest,
    FileState, GraphStore, IndexEvidence, IndexScope, Refusal, Value,
};

pub(super) const SHA: &str = "cd6f935f6733d51b7051d1f50d418263ebc0dcd2";
pub(super) const TS: &str = "web/label.ts";
pub(super) const JAVA: &str = "service/Label.java";
pub(super) const CALL: &str = "web/label.ts::Api::get::call@7:11#40-60";
pub(super) const METHOD: &str = "service/Label.java::Label::labels#0";

pub(super) fn manifest() -> Vec<u8> {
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
pub(super) fn angular(profile: &str, path: &str, fingerprint: &str) -> Value {
    json!({
        "schema":"angular-declared-http-facts/v1", "snapshot":SHA, "profileSha256":profile,
        "profile":{"authority":"declared_build_inputs_only","pluginExecution":false,
          "files":[{"file":"angular.json","sha256":hash(b"angular.json")}],
          "plugins":[{"file":"build/defines.ts","sha256":hash(b"build/defines.ts")}]},
        "rows":[{"verb":"GET","path":path,"site":{"file":TS,"sha256":fingerprint,"line":7,"startByte":40,"endByte":60},
          "evidence":[{"kind":"http-client-signature","file":"node_modules/@angular/common/types/http.d.ts","sha256":hash(b"types")}]}],
    })
}
pub(super) fn java(annotation: &str) -> Value {
    json!({"snapshot":SHA,"file":"Label.java","file_sha256":hash(JAVA.as_bytes()),"owner":"example.Label",
           "method":"labels","verb":"GET","path":"/api/labels","annotation":annotation,"utf8_start":15,"utf8_end_exclusive":50,
           "start_line":3,"end_line":5,"mapping_line":3,"spring_web_sha256":hash(b"spring"),"javac_error_count":0})
}
pub(super) fn graph(path: &std::path::Path) -> GraphStore {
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
pub(super) fn measured(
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
pub(super) fn checked(
    graph: &GraphStore,
    manifest: &[u8],
    angular: &Value,
    java: &[Value],
    profile: &str,
) -> Result<Value, Refusal> {
    measured(graph, manifest, angular, java, profile).map(|(value, _)| value)
}

pub(super) fn insert_site(g: &GraphStore, id: &str, line: u64) {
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
pub(super) fn insert_method(g: &GraphStore, id: &str, name: &str, start: u64, end: u64) {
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

pub(super) fn bind_owner(g: &GraphStore, method: &str, label: &str, id: &str, owner: &str) {
    let (method, id, owner) = (cypher_str(method), cypher_str(id), cypher_str(owner));
    g.execute_query(&format!(
        "MERGE (o:{label} {{id:{id}}}) SET o.java_owner={owner}, o.language='java' WITH o MATCH (m:Method {{id:{method}}}) CREATE (o)-[:HasMethod_{label}_Method]->(m)"
    ))
    .unwrap();
}

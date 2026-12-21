use super::*;

#[test]
fn check_posix_paths_with_distinct_backslash_graph_files() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("repo");
    let graph = tmp.path().join("graph");
    let manifest = tmp.path().join("manifest.json");
    write_coexisting_sources(&source);
    let options = ai_architect_mcp::indexer::IndexOptions::default();
    ai_architect_mcp::indexer::index_codebase_with_language(&source, &graph, &options).unwrap();
    ai_architect_mcp::indexer::write_full_manifest(&source, &manifest, &options).unwrap();
    let g = GraphStore::open_or_create(&graph).unwrap();
    let encoded = fs::read(&manifest).unwrap();
    let mut m = assert_path_hashes(&encoded);
    let (call, handler) = indexed_ids(&g);
    let profile = hash(b"production");
    let (a, j) = compiler_facts(&call, &profile);
    let (r, work) = measured(&g, &encoded, &a, &j, &profile).unwrap();
    assert_eq!(r["matches"].as_array().unwrap().len(), 1);
    assert_eq!(r["matches"][0]["client_id"], call);
    assert_eq!(r["matches"][0]["handler_id"], handler);
    assert_eq!(
        work,
        CandidateReads {
            queries: 2,
            candidate_rows: 2
        }
    );

    g.execute_query(&format!(
        "MATCH (c:CallSite {{id: {}}}) DETACH DELETE c",
        cypher_str(&call)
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

const TS_SOURCE: &str = "class Api { get() { return this.http.get('/api/labels'); } }";
const JAVA_SOURCE: &str = "class Label { void labels() {} }";

fn write_coexisting_sources(source: &std::path::Path) {
    // The separator-looking spellings really coexist on disk in Unix. Index
    // both, with identical bytes so a digest alone cannot distinguish them.
    for (name, body) in [
        (TS, TS_SOURCE),
        (JAVA, JAVA_SOURCE),
        ("angular.json", "angular.json"),
        ("config/defines.ts", "build/defines.ts"),
    ] {
        let path = source.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
    }
    fs::write(source.join(TS.replace('/', "\\")), TS_SOURCE).unwrap();
    fs::write(source.join(JAVA.replace('/', "\\")), JAVA_SOURCE).unwrap();
}

fn assert_path_hashes(encoded: &[u8]) -> FileManifest {
    let m: FileManifest = serde_json::from_slice(encoded).unwrap();
    for file in [TS, JAVA] {
        assert_eq!(
            m.files[file].content_hash,
            m.files[&file.replace('/', "\\")].content_hash
        );
    }
    m
}

fn indexed_ids(g: &GraphStore) -> (String, String) {
    let calls = g
        .execute_query("MATCH (c:CallSite) RETURN c.id")
        .unwrap()
        .rows;
    assert_eq!(calls.len(), 2);
    let call = &calls.iter().find(|row| row[0].starts_with(TS)).unwrap()[0];
    let handlers = g
        .execute_query("MATCH (m:Method) WHERE m.name = 'labels' RETURN m.id")
        .unwrap()
        .rows;
    assert_eq!(handlers.len(), 2);
    let handler = &handlers
        .iter()
        .find(|row| row[0].starts_with(JAVA))
        .unwrap()[0];
    (call.clone(), handler.clone())
}

fn compiler_facts(call: &str, profile: &str) -> (Value, [Value; 1]) {
    let span = call.rsplit_once('#').unwrap().1;
    let (begin, end) = span.split_once('-').unwrap();
    let mut a = angular(profile, "/api/labels", &hash(TS_SOURCE.as_bytes()));
    a["profile"]["plugins"][0]["file"] = json!("config/defines.ts");
    let site = &mut a["rows"][0]["site"];
    site["line"] = json!(1);
    site["startByte"] = json!(begin.parse::<u64>().unwrap());
    site["endByte"] = json!(end.parse::<u64>().unwrap());
    let mut j = [java("org.springframework.web.bind.annotation.GetMapping")];
    j[0]["file_sha256"] = json!(hash(JAVA_SOURCE.as_bytes()));
    j[0]["owner"] = json!("Label");
    j[0]["start_line"] = json!(1);
    j[0]["end_line"] = json!(1);
    j[0]["mapping_line"] = json!(1);
    j[0]["utf8_start"] = json!(14);
    j[0]["utf8_end_exclusive"] = json!(30);
    (a, j)
}

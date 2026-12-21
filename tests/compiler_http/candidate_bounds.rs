use super::*;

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
        let (a, j) = add_pair(&g, &profile, i);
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
fn candidate_limit_applies_to_requested_coordinates_not_cross_product() {
    const CAP: usize = 2048;
    let tmp = tempfile::tempdir().unwrap();
    let Boundary {
        g,
        encoded,
        a,
        js,
        profile,
    } = boundary_fixture(&tmp.path().join("graph"));
    // line 9 is requested for TS2, not for TS. These rows used to consume
    // all output budget before the in-memory file + span validation.
    insert_overscan(&g, TS, 9, CAP + 1);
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
    insert_overscan(&g, TS, 7, CAP - 2);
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
fn add_pair(g: &GraphStore, profile: &str, i: u64) -> (Value, Value) {
    let path = format!("/api/r{i}");
    let mut a = angular(profile, &path, &hash(TS.as_bytes()))["rows"][0].clone();
    let line = i + 10;
    let start = 40 + i * 100;
    let end = start + 20;
    a["site"]["line"] = json!(line);
    a["site"]["startByte"] = json!(start);
    a["site"]["endByte"] = json!(end);
    insert_client_candidates(g, line, start, end);
    let mut j = java("org.springframework.web.bind.annotation.GetMapping");
    let method = format!("labels{i}");
    j["path"] = json!(path);
    j["method"] = json!(method);
    j["start_line"] = json!(line);
    j["end_line"] = json!(line + 2);
    j["mapping_line"] = json!(line);
    insert_method(
        g,
        &format!("{JAVA}::Label::{method}#0"),
        &method,
        line,
        line + 2,
    );
    insert_method(
        g,
        &format!("other/Label.java::Label::{method}#0"),
        &method,
        line,
        line + 2,
    );
    (a, j)
}

struct Boundary {
    g: GraphStore,
    encoded: Vec<u8>,
    a: Value,
    js: [Value; 2],
    profile: String,
}

fn boundary_fixture(graph_path: &std::path::Path) -> Boundary {
    const TS2: &str = "web/another.ts";
    let g = graph(graph_path);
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
    Boundary {
        g,
        encoded,
        a,
        js,
        profile,
    }
}

fn insert_overscan(g: &GraphStore, file: &str, line: u64, n: usize) {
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
}

fn insert_client_candidates(g: &GraphStore, line: u64, start: u64, end: u64) {
    insert_site(
        g,
        &format!("{TS}::Api::get::call@{line}:11#{start}-{end}"),
        line,
    );
    // Same requested file/line, different byte span: a real candidate row,
    // but not evidence for the declared call.
    let other_start = end + 4;
    let other_end = other_start + 5;
    insert_site(
        g,
        &format!("{TS}::Api::get::call@{line}:42#{other_start}-{other_end}"),
        line,
    );
    insert_site(
        g,
        &format!("other/irrelevant.ts::Api::get::call@{line}:11#{start}-{end}"),
        line,
    );
}

use super::{angular, correlate, graph, hash, manifest, Expected, IndexEvidence, Refusal, SHA, TS};
use serde_json::json;

#[test]
fn repo_compat_empty_supplied_facts_still_require_valid_declaration_pins() {
    let tmp = tempfile::tempdir().unwrap();
    let graph = graph(&tmp.path().join("graph"));
    let manifest = manifest();
    let manifest_sha256 = hash(&manifest);
    let profile = hash(b"production");
    let mut angular = angular(&profile, "/api/labels", &hash(TS.as_bytes()));
    angular["rows"] = json!([]);
    let angular = serde_json::to_vec(&angular).unwrap();
    let seal = json!({"manifest_sha256":manifest_sha256}).to_string();
    let metadata = json!({"commit_sha":SHA}).to_string();
    let expected = Expected {
        snapshot: SHA,
        manifest_sha256: &manifest_sha256,
        profile_sha256: &profile,
        angular_facts_sha256: &hash(&angular),
        spring_facts_sha256: &hash(b""),
        http_declaration_sha256: &hash(b"types"),
        spring_web_sha256: &hash(b"spring"),
        frontend: "web",
        backend: "service",
    };
    let check = |expected| {
        correlate(
            &graph,
            IndexEvidence {
                manifest: &manifest,
                metadata: metadata.as_bytes(),
                analysis_seal: seal.as_bytes(),
            },
            &angular,
            b"",
            expected,
        )
    };
    assert!(check(expected).unwrap().matches.is_empty());
    for malformed in [
        Expected {
            http_declaration_sha256: "",
            ..expected
        },
        Expected {
            spring_web_sha256: "",
            ..expected
        },
    ] {
        assert!(matches!(check(malformed), Err(Refusal::WrongInput)));
    }
}

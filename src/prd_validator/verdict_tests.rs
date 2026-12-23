use super::*;
use crate::graph_store::{cypher_str, NODE_FILE};
use crate::search::SymbolNotFound;

// source: review finding #3 on issue #13's fix — the file lookup used
// to build its Cypher literal via a naive single-quote-only
// `String::replace` escape, which a `\'` payload in claim.token
// (LLM-generated PRD content, not trusted)
// can defeat: the escape turns `\'` into `\\'`, an escaped backslash
// followed by an UNescaped closing quote, breaking out of the string
// literal early. Mirrors graph_store::tests::test_cypher_injection_rejected.
#[test]
fn test_files_held_escapes_adversarial_path() {
    // GraphStore persists as a single-file embedded db, not a directory
    // (source: main.rs::remove_stale_graph_artifact / the ENOTDIR fix it
    // documents), so the db lives inside a wrapping directory — matching
    // graph_store::tests::test_cypher_injection_rejected.
    //
    // source: issue #21 — a fixed `temp_dir().join("prd_validator_cypher_
    // inject_test")` path collides under default parallel `cargo test`
    // execution. tempfile::TempDir allocates a unique-per-call directory
    // and cleans itself up on drop (mirrors the #13-fix pattern in
    // tests/lbug_bulk_investigation.rs).
    let dir = tempfile::Builder::new()
        .prefix("prd_validator_cypher_inject_test")
        .tempdir()
        .expect("create temp dir");
    let db_path = dir.path().join("testdb");
    let store = GraphStore::open_or_create(&db_path).expect("open_or_create");
    store.create_schema().expect("create_schema");

    // Adversarial path: a literal `\'` sequence followed by a Cypher
    // payload. Under the old naive escape this closes the string early
    // and lets `DETACH DELETE n` execute as live Cypher.
    let evil_path = r"weird\'.rs' DETACH DELETE n //";
    let insert = |path: &str, name: &str| {
        let columns = [
            ("id", &*cypher_str(path)),
            ("path", &cypher_str(path)),
            ("name", &cypher_str(name)),
            ("extension", &cypher_str("rs")),
            ("size_bytes", "0"),
        ];
        store
            .insert_node(NODE_FILE, &columns)
            .expect("insert file node");
    };
    insert(evil_path, "evil.rs");
    // A second, benign node — if the adversarial path's DETACH DELETE
    // had executed, this node would vanish too.
    insert("safe.rs", "safe.rs");

    let held = files_held(&store, &[&format!("{evil_path}::f"), "safe.rs::g"]).unwrap();
    assert!(
        held.contains(evil_path),
        "the adversarial path must still round-trip as an ordinary string and match its own node"
    );
    assert!(
        held.contains("safe.rs"),
        "the benign node must survive — the adversarial path must not have executed DETACH DELETE"
    );
}

// source: PR #487 review. A failed probe must be `None` (-> `Unscored`), never
// "no match" (-> `Absent`): a store with no schema fails every query. Once the
// schema exists, an empty answer also proves every CFG_GATE_LABELS table has the
// `name` column the probe reads; a label without one would fail the query.
#[test]
fn test_names_held_probes_every_label_and_reports_failure() {
    let dir = tempfile::Builder::new()
        .prefix("prd_validator_name_exists")
        .tempdir()
        .expect("create temp dir");
    let store = GraphStore::open_or_create(&dir.path().join("testdb")).expect("open_or_create");
    let held = || names_held(&store, ["Anything"].into());
    assert_eq!(held(), None, "no tables: probe fails");
    store.create_schema().expect("create_schema");
    assert_eq!(held(), Some(HashSet::new()));
}

/// A graph that does not answer has no gap to report: the question failed.
#[test]
fn a_failed_read_of_the_files_is_an_error() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let store = GraphStore::open_or_create(&dir.path().join("testdb")).expect("open_or_create");
    assert!(unverifiable_reasons(&store, &["main.rs::f"]).is_err());
    assert_eq!(unverifiable_reasons(&store, &["f"]), Ok(vec![None]));
}

// source: PR #487 review. `classify_one` must map a failed probe to
// `Unscored`, never `Absent`: a store with no schema fails every probe.
#[test]
fn test_classify_one_failed_probe_is_unscored_not_absent() {
    let dir = tempfile::Builder::new()
        .prefix("prd_validator_classify_failed_probe")
        .tempdir()
        .expect("create temp dir");
    let store = GraphStore::open_or_create(&dir.path().join("testdb")).expect("open_or_create");
    let claim = super::super::SymbolClaim {
        token: "FabricatedThing".into(),
        change_kind: "unknown".into(),
        origin: ClaimOrigin::Backticked,
        rationale: "regex_fallback".into(),
    };
    let r = ResolvedClaim {
        claim: &claim,
        resolved: Err(SymbolNotFound::default()),
    };
    let verdicts = classify_unresolved(&store, &[r]);
    assert_eq!(verdicts.unwrap(), [ClaimVerdict::Unscored]);
}

#[test]
fn test_is_identifier() {
    for ok in ["Tool", "_x", "retry_count", "A1"] {
        assert!(is_identifier(ok), "{ok}");
    }
    for bad in ["", "9lives", "localhost:8080", "a-b", "a.b"] {
        assert!(!is_identifier(bad), "{bad}");
    }
}

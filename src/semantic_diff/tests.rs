use super::*;

#[test]
fn test_regression_score_clean() {
    let s = DiffSummary::default();
    assert_eq!(regression_score(&s), 0.0);
    assert_eq!(classify_verdict(0.0), "clean");
}

#[test]
fn test_regression_score_dangling_dominates() {
    let s = DiffSummary {
        dangling_references: 3,
        ..Default::default()
    };
    let score = regression_score(&s);
    assert!((score - 3.0).abs() < 1e-9, "got {score}");
    assert_eq!(classify_verdict(score), "concerning");
}

#[test]
fn test_regression_score_cap() {
    let s = DiffSummary {
        dangling_references: 100,
        new_cycles: 100,
        ..Default::default()
    };
    let score = regression_score(&s);
    assert!(
        (score - REGRESSION_SCORE_CAP).abs() < 1e-9,
        "cap not enforced: got {score}"
    );
    assert_eq!(classify_verdict(score), "regression");
}

#[test]
fn test_verdict_thresholds() {
    assert_eq!(classify_verdict(0.0), "clean");
    assert_eq!(classify_verdict(0.999), "clean");
    assert_eq!(classify_verdict(1.0), "concerning");
    assert_eq!(classify_verdict(4.999), "concerning");
    assert_eq!(classify_verdict(5.0), "regression");
    assert_eq!(classify_verdict(10.0), "regression");
}

#[test]
fn test_compute_dangling_flags_missing_target() {
    let mut nodes: NodeSet = BTreeMap::new();
    let mut fns: BTreeSet<String> = BTreeSet::new();
    fns.insert("a".into());
    nodes.insert("Function".into(), fns);
    let mut edges: EdgeSet = HashSet::new();
    edges.insert(("a".into(), "Calls".into(), "ghost".into()));
    let dangling = compute_dangling(&nodes, &edges).expect("a row for each edge");
    assert_eq!(dangling.rows.len(), 1);
    assert!(dangling.is_over_limit);
}

#[test]
fn snapshot_collect_does_not_create_missing_graph() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing = tmp.path().join("nonexistent-graph");
    let err = Snapshot::collect(&missing).err().expect("must refuse");
    assert!(err.contains("does not exist"), "got: {err}");
    assert!(
        !missing.exists(),
        "Snapshot::collect must never create a database on a missing path"
    );
}

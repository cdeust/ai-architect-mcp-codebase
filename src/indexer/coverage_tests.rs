use super::*;

#[test]
fn round_trips_and_counts() {
    let dir = tempfile::Builder::new()
        .prefix("coverage_rt_")
        .tempdir()
        .expect("temp dir");
    let path = coverage_path(dir.path());

    let mut report = CoverageReport::new("full", 10);
    report.files.insert(
        "src/a.rs".into(),
        FileCoverage {
            kind: CoverageKind::ParsePartial,
            detail: "1 error range(s)".into(),
            error_ranges: vec![(3, 5)],
        },
    );
    report.files.insert(
        "src/big.rs".into(),
        FileCoverage {
            kind: CoverageKind::Skipped,
            detail: "oversized".into(),
            error_ranges: vec![],
        },
    );
    report.files.insert(
        "src/boom.rs".into(),
        FileCoverage {
            kind: CoverageKind::Quarantined,
            detail: "panic in parser".into(),
            error_ranges: vec![],
        },
    );
    report.files.insert(
        "kani/h.rs".into(),
        FileCoverage {
            kind: CoverageKind::OutsideBuildTargets,
            detail: "not in any Cargo target".into(),
            error_ranges: vec![],
        },
    );
    save(&path, &report).expect("save");

    let loaded = load(&path).expect("load");
    assert_eq!(loaded.files.len(), 4);
    let counts = loaded.counts();
    assert_eq!(
        (
            counts.parse_partial,
            counts.skipped,
            counts.quarantined,
            counts.outside_build_targets
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(loaded.files["src/a.rs"].error_ranges, vec![(3, 5)]);
    assert_eq!(loaded.files["src/big.rs"].kind, CoverageKind::Skipped);
}

#[test]
fn absent_or_newer_schema_is_none() {
    let dir = tempfile::Builder::new()
        .prefix("coverage_none_")
        .tempdir()
        .expect("temp dir");
    let path = coverage_path(dir.path());
    assert!(load(&path).is_none());
    let future = format!(
        "{{\"schema_version\":{},\"index_mode\":\"full\",\"files_indexed\":0,\"files\":{{}}}}",
        COVERAGE_SCHEMA_VERSION + 1
    );
    fs::write(&path, future).unwrap();
    assert!(load(&path).is_none());
}

#[test]
fn collector_accumulates_each_kind() {
    let mut c = CoverageCollector::default();
    c.note_indexed();
    c.note_indexed();
    c.record_partial("a.rs", vec![(1, 2)]);
    c.record_skipped("b.rs", "oversized".into());
    c.record_quarantined("c.rs", "panic in parser".into());
    assert_eq!(c.files_indexed(), 2);
    let files = c.into_files();
    assert_eq!(files.len(), 3);
    assert_eq!(files["a.rs"].kind, CoverageKind::ParsePartial);
    assert_eq!(files["c.rs"].kind, CoverageKind::Quarantined);
}

#[test]
fn record_outside_targets_never_overwrites_a_stronger_existing_gap() {
    let mut c = CoverageCollector::default();
    c.record_skipped("oversized_and_outside.rs", "oversized".into());
    c.record_outside_targets("oversized_and_outside.rs", OUTSIDE_TARGETS_DETAIL_FOR_TEST);
    c.record_outside_targets("kani/h.rs", OUTSIDE_TARGETS_DETAIL_FOR_TEST);
    let files = c.into_files();
    assert_eq!(
        files["oversized_and_outside.rs"].kind,
        CoverageKind::Skipped,
        "a pre-existing skipped/quarantined/partial gap must win over outside-targets"
    );
    assert_eq!(files["kani/h.rs"].kind, CoverageKind::OutsideBuildTargets);
}

/// Issue #447: an unsupported-language file is tallied by extension; a
/// supported one (`.h` included) is not, an extensionless file is named,
/// not dropped, and a file the IaC pass extracted from is not tallied.
#[test]
fn no_extraction_tallies_only_files_nothing_extracted_from() {
    let iac: HashSet<String> = ["Dockerfile".to_string(), "k8s/deploy.yaml".to_string()]
        .into_iter()
        .collect();
    let tally = no_extraction_by_extension(
        [
            "src/a.php",
            "src/b.php",
            "lib/c.scala",
            "init.lua",
            "src/main.rs",
            "include/x.h",
            "web/app.js",
            "Makefile",
            "trailing.",
            "Dockerfile",
            "k8s/deploy.yaml",
        ],
        &iac,
    );
    let expected: BTreeMap<String, u64> = [
        ("php".to_string(), 2),
        ("scala".to_string(), 1),
        ("lua".to_string(), 1),
        // `Makefile` and `trailing.` (an empty extension is not a key).
        (NO_EXTENSION_KEY.to_string(), 2),
    ]
    .into_iter()
    .collect();
    assert_eq!(tally, expected);
}

/// Issue #447: the tally survives the sidecar, stays out of the gap
/// counts, an old sidecar without it loads as `None` (not recorded), and
/// a recorded empty tally round-trips as `Some({})`.
#[test]
fn no_extraction_round_trips_and_an_old_sidecar_is_not_recorded() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = coverage_path(dir.path());
    let mut report = CoverageReport::new("full", 2);
    report.no_extraction = Some(no_extraction_by_extension(
        ["a.php", "b.lua"],
        &HashSet::new(),
    ));
    save(&path, &report).expect("save");
    let loaded = load(&path).expect("load");
    assert_eq!(loaded.no_extraction, report.no_extraction);
    assert_eq!(loaded.counts(), CoverageCounts::default());

    fs::write(
        &path,
        r#"{"schema_version":1,"index_mode":"full","files_indexed":2,"files":{}}"#,
    )
    .unwrap();
    assert_eq!(
        load(&path).expect("old sidecar").no_extraction,
        None,
        "an old sidecar is not recorded, never an empty tally"
    );

    report.no_extraction = Some(BTreeMap::new());
    save(&path, &report).expect("save an empty tally");
    assert_eq!(
        load(&path).expect("load").no_extraction,
        Some(BTreeMap::new()),
        "a recorded empty tally survives the round trip as recorded"
    );
}

const OUTSIDE_TARGETS_DETAIL_FOR_TEST: &str = "not in any Cargo target (test fixture)";

/// Issue #316: a sidecar written before `cargo_attribution` existed loads
/// with `None`, which means "not recorded", never "unknown".
#[test]
fn an_old_sidecar_loads_with_no_cargo_attribution_recorded() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = coverage_path(dir.path());
    fs::write(
        &path,
        r#"{"schema_version":1,"index_mode":"full","files_indexed":2,"files":{}}"#,
    )
    .unwrap();
    let loaded = load(&path).expect("an old sidecar still loads");
    assert_eq!(loaded.cargo_attribution, None);
}

#[test]
fn cargo_attribution_round_trips_through_the_sidecar() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = coverage_path(dir.path());
    let mut report = CoverageReport::new("full", 1);
    report.cargo_attribution = Some(CargoAttributionStatus::Unknown {
        detail: "cargo not found on PATH".into(),
    });
    save(&path, &report).expect("save");
    let loaded = load(&path).expect("load");
    assert_eq!(loaded.cargo_attribution, report.cargo_attribution);
}

#[test]
fn unlinked_file_round_trips_and_never_overwrites_an_existing_gap() {
    let dir = tempfile::Builder::new()
        .prefix("coverage_unlinked_")
        .tempdir()
        .expect("temp dir");
    let path = coverage_path(dir.path());
    let mut report = CoverageReport::new("full", 3);
    report.files.insert(
        "kani/h.rs".into(),
        FileCoverage {
            kind: CoverageKind::OutsideBuildTargets,
            detail: OUTSIDE_TARGETS_DETAIL_FOR_TEST.into(),
            error_ranges: vec![],
        },
    );
    report.record_unlinked_file("kani/h.rs", "unlinked".into());
    report.record_unlinked_file("src/orphan.rs", "unlinked".into());
    save(&path, &report).expect("save");

    let loaded = load(&path).expect("load");
    assert_eq!(
        loaded.files["kani/h.rs"].kind,
        CoverageKind::OutsideBuildTargets,
        "an existing gap must win over the LSP verdict"
    );
    assert_eq!(
        loaded.files["src/orphan.rs"].kind,
        CoverageKind::UnlinkedFile
    );
    let counts = loaded.counts();
    assert_eq!((counts.outside_build_targets, counts.unlinked_file), (1, 1));
    let raw = fs::read_to_string(&path).expect("read");
    assert!(
        raw.contains("\"unlinked_file\""),
        "snake_case wire tag: {raw}"
    );
}

#[test]
fn fail_next_save_is_one_shot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = coverage_path(dir.path());
    let report = CoverageReport::new("full", 1);
    fail_next_save();
    let err = save(&path, &report).expect_err("first save must fail");
    assert!(err.contains("injected test failure"), "got: {err}");
    save(&path, &report).expect("second save must succeed");
}

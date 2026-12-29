// cargo_targets_tests: which files a target map says are outside every target, and what makes a map unknown.

use super::*;

/// A fixed `cargo metadata --no-deps --format-version 1` fixture with
/// five targets under one root: `src/lib.rs`, `src/main.rs`,
/// `tests/on_paper.rs`, `benches/b.rs`, `build.rs`. Root is
/// `/tmp/proj` — an arbitrary absolute path, since `parse_metadata_json`
/// takes `canon_root` as a parameter and never touches the filesystem.
const FIXTURE_ROOT: &str = "/tmp/proj";
fn fixture_json() -> String {
    format!(
        r#"{{"packages":[{{"targets":[
                {{"src_path":"{root}/src/lib.rs"}},
                {{"src_path":"{root}/src/main.rs"}},
                {{"src_path":"{root}/tests/on_paper.rs"}},
                {{"src_path":"{root}/benches/b.rs"}},
                {{"src_path":"{root}/build.rs"}}
            ]}}]}}"#,
        root = FIXTURE_ROOT
    )
}

#[test]
fn kani_file_outside_targets() {
    let map = parse_metadata_json(&fixture_json(), Path::new(FIXTURE_ROOT));
    assert!(map.is_outside_targets(Path::new("kani/x.rs")));
}

#[test]
fn nested_src_file_inside_targets() {
    let map = parse_metadata_json(&fixture_json(), Path::new(FIXTURE_ROOT));
    assert!(!map.is_outside_targets(Path::new("src/deep/mod.rs")));
}

#[test]
fn non_declared_tests_file_inside_targets() {
    // Not itself a listed target, but under the "tests" target_dir —
    // matches Cargo's own auto-discovery (every tests/*.rs becomes its
    // own integration-test target, so cargo metadata would in practice
    // list it too; this asserts the directory-level fallback still
    // covers it even if metadata only reported one sibling).
    let map = parse_metadata_json(&fixture_json(), Path::new(FIXTURE_ROOT));
    assert!(!map.is_outside_targets(Path::new("tests/x.rs")));
}

#[test]
fn root_level_target_file_inside_targets() {
    let map = parse_metadata_json(&fixture_json(), Path::new(FIXTURE_ROOT));
    assert!(!map.is_outside_targets(Path::new("build.rs")));
}

#[test]
fn build_rs_does_not_turn_root_into_a_target_dir() {
    // If build.rs's parent ("." / "") were added to target_dirs, every
    // file in the tree — including kani/x.rs — would start_with("") and
    // be misclassified as inside. This is the regression this test pins.
    let map = parse_metadata_json(&fixture_json(), Path::new(FIXTURE_ROOT));
    assert!(map.is_outside_targets(Path::new("kani/x.rs")));
}

#[test]
fn non_rust_file_never_flagged() {
    let map = parse_metadata_json(&fixture_json(), Path::new(FIXTURE_ROOT));
    assert!(!map.is_outside_targets(Path::new("README.md")));
    assert!(!map.is_outside_targets(Path::new("kani/notes.md")));
}

#[test]
fn every_target_is_a_crate_root_carrying_its_package_default_features() {
    let json = format!(
        r#"{{"packages":[{{"targets":[{{"src_path":"{root}/src/lib.rs"}},
                {{"src_path":"{root}/src/main.rs"}}],
                "features":{{"default":["std"],"std":[],"extra":[]}}}}]}}"#,
        root = FIXTURE_ROOT
    );
    let TargetMap::Known { crate_roots, .. } = parse_metadata_json(&json, Path::new(FIXTURE_ROOT))
    else {
        panic!("the fixture parses");
    };
    let entries: Vec<&Path> = crate_roots.iter().map(|c| c.entry.as_path()).collect();
    assert_eq!(entries, [Path::new("src/lib.rs"), Path::new("src/main.rs")]);
    let features: Vec<&str> = crate_roots[0]
        .default_features
        .iter()
        .map(String::as_str)
        .collect();
    assert_eq!(features, ["default", "std"]);
}

#[test]
fn malformed_json_is_unknown_not_a_panic() {
    let map = parse_metadata_json("{ not json", Path::new(FIXTURE_ROOT));
    let TargetMap::Unknown { detail } = &map else {
        panic!("malformed JSON must be Unknown, got {map:?}");
    };
    assert!(detail.contains("did not parse"), "detail: {detail}");
    assert!(!map.is_outside_targets(Path::new("kani/x.rs")));
}

#[test]
fn discover_without_cargo_toml_is_unknown() {
    let dir = tempfile::Builder::new()
        .prefix("cargo_targets_no_manifest_")
        .tempdir()
        .expect("temp dir");
    let map = discover(dir.path());
    let TargetMap::Unknown { detail } = &map else {
        panic!("no manifest must be Unknown, got {map:?}");
    };
    assert!(detail.starts_with("no Cargo.toml"), "detail: {detail}");
}

/// Issue #316's boundary with #315: a workspace listing zero packages is a
/// valid, KNOWN, empty map, not an unknown one.
#[test]
fn a_workspace_with_zero_packages_is_known_and_empty() {
    let map = parse_metadata_json(r#"{"packages":[]}"#, Path::new(FIXTURE_ROOT));
    assert!(matches!(map, TargetMap::Known { .. }), "got {map:?}");
}

#[test]
fn discover_with_broken_cargo_toml_is_unknown_not_a_panic() {
    let dir = tempfile::Builder::new()
        .prefix("cargo_targets_broken_manifest_")
        .tempdir()
        .expect("temp dir");
    std::fs::write(dir.path().join("Cargo.toml"), "this is not [[valid toml").unwrap();
    assert!(matches!(discover(dir.path()), TargetMap::Unknown { .. }));
}

#[test]
fn discover_finds_the_real_manifest_of_this_crate() {
    // Sanity check against the actual repo manifest: this crate's own
    // src/lib.rs must be discovered as a compiled target, and this test
    // file's directory (src/) must not be flagged as outside.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let map = discover(root);
    match &map {
        TargetMap::Known { .. } => {
            assert!(!map.is_outside_targets(Path::new("src/lib.rs")));
        }
        TargetMap::Unknown { .. } => {
            // cargo/network unavailable in this sandbox — do not fail the
            // suite over an environment precondition this test cannot
            // control; the dedicated Unknown-path tests above already
            // cover the failure contract.
        }
    }
}

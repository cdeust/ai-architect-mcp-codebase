use super::*;

fn commit(committed: i64, files: &[&str]) -> Commit {
    let files = files.iter().map(ToString::to_string).collect();
    Commit {
        committed,
        authored: committed - 1,
        files,
    }
}

#[test]
fn the_aggregates_count_files_and_pairs() {
    let commits = [
        commit(10, &["b", "a"]),
        commit(20, &["a", "b"]),
        commit(30, &[]),
        commit(40, &["a"]),
    ];
    let found = aggregate(&commits);
    assert_eq!(found.file_changes, [("a", 3), ("b", 2)].into());
    assert_eq!(found.pairs, [(("a", "b"), (2, 19))].into());
}

#[test]
fn a_commit_is_read_with_the_files_of_the_subtree() {
    let read = |files: &str| read_commit(&format!("20\u{1f}10\n{files}\n"), "app/").unwrap();
    let found = read("app/a.py\napp/b.py\nother/c.py").unwrap();
    assert_eq!((found.committed, found.authored), (20, 10));
    assert_eq!(found.files, ["a.py", "b.py"]);
    assert_eq!(read("other/c.py"), None);
    let sweep: String = (0..25).map(|i| format!("app/f{i}\n")).collect();
    assert_eq!(read(&sweep).unwrap().files, [""; 0]);
    let err = read_commit("20\u{1f}x\na.py\n", "").unwrap_err();
    assert!(err.contains("no two dates"), "{err}");
}

#[test]
fn a_state_of_another_schema_is_mined_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = state_path(dir.path());
    let mut state = CochangeState {
        schema_version: COCHANGE_SCHEMA_VERSION,
        last_sha: "ab".into(),
        commits: vec![commit(10, &["a", "b"])],
    };
    save_state(&path, &state).unwrap();
    assert_eq!(load_state(&path).unwrap().commits, state.commits);
    for other in [COCHANGE_SCHEMA_VERSION - 1, COCHANGE_SCHEMA_VERSION + 1] {
        state.schema_version = other;
        save_state(&path, &state).unwrap();
        assert!(load_state(&path).is_none());
    }
}

#[test]
fn thresholds_are_the_sourced_values() {
    assert_eq!(MIN_COCHANGE, 3);
    assert_eq!(MAX_FILES_PER_COMMIT, 20);
    assert!((MIN_COUPLING - 0.30).abs() < f64::EPSILON);
}

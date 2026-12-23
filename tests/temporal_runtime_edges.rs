// temporal_runtime_edges — issue #58 gate (library level).
//
// External proof for FILE_CHANGES_WITH co-change mining: build a repo with a
// REAL git history whose co-change pairs are known by construction, mine it, and
// assert the EXACT edges + properties. Then extend the history and mine
// incrementally, asserting the aggregates grew rather than being recomputed from
// a re-walk (the append-only contract). Also asserts the edges are reachable via
// a plain Cypher MATCH (the query_graph surface).

use ai_architect_mcp::cochange::{self, Mode};
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::indexer::{self, IndexOptions};
use std::path::Path;
use std::process::Command;

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn init_git(repo: &Path) {
    git(repo, &["init", "-q"]);
    git(repo, &["config", "user.email", "t@ap.dev"]);
    git(repo, &["config", "user.name", "AP Test"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
}

fn write(repo: &Path, name: &str, body: &str) {
    std::fs::write(repo.join(name), body).expect("write file");
}

fn commit(repo: &Path, msg: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", msg]);
}

/// A commit of the working tree `days` days ago.
fn commit_dated(repo: &Path, msg: &str, days: u64) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let date = format!("@{} +0000", now.unwrap().as_secs() - days * 24 * 3600);
    git(repo, &["add", "-A"]);
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["commit", "-q", "-m", msg])
        .envs([("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)])
        .status();
    assert!(out.expect("run git").success());
}

/// cochange_count on the FILE_CHANGES_WITH edge between two files (stored a<b),
/// or None if no edge.
fn cochange_count(store: &GraphStore, a: &str, b: &str) -> Option<i64> {
    let q = format!(
        "MATCH (x:File)-[r:FILE_CHANGES_WITH]-(y:File) \
         WHERE x.id = '{a}' AND y.id = '{b}' RETURN r.cochange_count"
    );
    let qr = store.execute_query(&q).ok()?;
    qr.rows
        .first()
        .and_then(|row| row.first())
        .and_then(|c| c.parse::<i64>().ok())
}

fn index(repo: &Path, out: &Path) -> std::path::PathBuf {
    let graph = out.join("graph");
    indexer::index_codebase_with_language(repo, &graph, &IndexOptions::default()).expect("index");
    graph
}

/// Construct a known co-change history in `repo`:
///   c1..c4: a.py AND b.py change together  → (a,b) co-change = 4
///   c5:     a.py alone                     → changes_a = 5, changes_b = 4
///   c6:     c.py AND d.py together (once)   → (c,d) co-change = 1 (below the min)
fn build_cochange_history(repo: &Path) {
    write(repo, "a.py", "def a0():\n    return 0\n");
    write(repo, "b.py", "def b0():\n    return 0\n");
    commit(repo, "c1 a+b");
    for i in 1..4 {
        write(repo, "a.py", &format!("def a0():\n    return {i}\n"));
        write(repo, "b.py", &format!("def b0():\n    return {i}\n"));
        commit(repo, &format!("c{} a+b", i + 1));
    }
    write(repo, "a.py", "def a0():\n    return 99\n");
    commit(repo, "c5 a only");
    write(repo, "c.py", "def c0():\n    return 0\n");
    write(repo, "d.py", "def d0():\n    return 0\n");
    commit(repo, "c6 c+d");
}

/// Assert the derived support/coupling/jaccard properties on the a.py<->b.py
/// FILE_CHANGES_WITH edge produced by `build_cochange_history`.
fn assert_ab_cochange_props(store: &GraphStore) {
    let props = store
        .execute_query(
            "MATCH (x:File)-[r:FILE_CHANGES_WITH]-(y:File) \
             WHERE x.id = 'a.py' AND y.id = 'b.py' \
             RETURN r.support, r.coupling, r.jaccard",
        )
        .expect("props query");
    let row = &props.rows[0];
    assert_eq!(row[0], "4", "support = min(changes_a=5, changes_b=4) = 4");
    assert!(
        (row[1].parse::<f64>().unwrap() - 1.0).abs() < 1e-6,
        "coupling = 4/4 = 1.0, got {}",
        row[1]
    );
    assert!(
        (row[2].parse::<f64>().unwrap() - 0.8).abs() < 1e-6,
        "jaccard = 4/(5+4-4) = 0.8, got {}",
        row[2]
    );
}

#[test]
fn co_change_mining_emits_exact_expected_edges() {
    let tmp = tempfile::Builder::new()
        .prefix("cochange_exact_")
        .tempdir()
        .expect("temp dir");
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).expect("mk repo");
    init_git(&repo);
    build_cochange_history(&repo);

    let out = tmp.path().join("out");
    std::fs::create_dir_all(&out).expect("mk out");
    let graph = index(&repo, &out);
    let store = GraphStore::open_or_create(&graph).expect("open");

    let result = cochange::mine(&store, &repo, &out, Mode::Full, None)
        .expect("mine")
        .expect("git repo");
    assert_eq!(result.mode, "full");

    // (a,b) cleared the thresholds: 4 co-changes, coupling 4/min(5,4)=1.0.
    assert_eq!(
        cochange_count(&store, "a.py", "b.py"),
        Some(4),
        "a.py <-> b.py must have exactly 4 co-changes"
    );
    assert_ab_cochange_props(&store);

    // (c,d) had only 1 co-change → below the min-3 threshold → NO edge.
    assert_eq!(
        cochange_count(&store, "c.py", "d.py"),
        None,
        "c.py <-> d.py (1 co-change) must NOT be an edge"
    );

    // Exactly one FILE_CHANGES_WITH edge total (a<->b).
    let total = store
        .execute_query("MATCH ()-[r:FILE_CHANGES_WITH]->() RETURN count(r)")
        .expect("count");
    assert_eq!(total.rows[0][0], "1", "exactly one co-change edge expected");
    assert_eq!(result.edges_written, 1);
}

#[test]
fn incremental_mining_extends_the_aggregates() {
    let tmp = tempfile::Builder::new()
        .prefix("cochange_incr_")
        .tempdir()
        .expect("temp dir");
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).expect("mk repo");
    init_git(&repo);
    write(&repo, "a.py", "def a0():\n    return 0\n");
    write(&repo, "b.py", "def b0():\n    return 0\n");
    commit(&repo, "c1");
    for i in 1..3 {
        write(&repo, "a.py", &format!("def a0():\n    return {i}\n"));
        write(&repo, "b.py", &format!("def b0():\n    return {i}\n"));
        commit(&repo, &format!("c{}", i + 1));
    }

    let out = tmp.path().join("out");
    std::fs::create_dir_all(&out).expect("mk out");
    let graph = index(&repo, &out);
    let store = GraphStore::open_or_create(&graph).expect("open");

    // Full mine of the first 3 commits → (a,b) = 3.
    cochange::mine(&store, &repo, &out, Mode::Full, None)
        .expect("mine full")
        .expect("git");
    assert_eq!(cochange_count(&store, "a.py", "b.py"), Some(3));

    // Two MORE co-change commits.
    for i in 3..5 {
        write(&repo, "a.py", &format!("def a0():\n    return {i}\n"));
        write(&repo, "b.py", &format!("def b0():\n    return {i}\n"));
        commit(&repo, &format!("c{}", i + 1));
    }

    // Incremental mine: load the prior state, extend with only the new commits.
    let prior = cochange::load_state(&cochange::state_path(&out)).expect("prior state");
    let result = cochange::mine(&store, &repo, &out, Mode::Incremental, Some(prior))
        .expect("mine incremental")
        .expect("git");
    assert_eq!(result.mode, "incremental");
    assert_eq!(
        result.commits_scanned, 2,
        "incremental must scan ONLY the 2 new commits, not re-walk all 5"
    );
    assert_eq!(
        cochange_count(&store, "a.py", "b.py"),
        Some(5),
        "aggregates must EXTEND (3 + 2) not recompute from a partial walk"
    );
}

/// The aggregates only ever grew: a pair that stopped changing a year ago stayed coupled until a full pass. The
/// window now moves with each pass, and the sidecar holds the commits of the window alone.
#[test]
fn an_incremental_pass_moves_the_window_and_answers_as_a_full_one() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (repo, out) = (tmp.path().join("repo"), tmp.path().join("out"));
    std::fs::create_dir_all(&repo).expect("mk repo");
    std::fs::create_dir_all(&out).expect("mk out");
    init_git(&repo);
    let change = |files: [&str; 2], i: usize, days: u64| {
        for file in files {
            write(&repo, file, &format!("X = {i}\n"));
        }
        commit_dated(&repo, &format!("{files:?} {i}"), days);
    };
    for i in 0..4 {
        change(["a.py", "b.py"], i, 364);
    }
    let mine = |mode, prior| {
        let graph = index(&repo, &out);
        let store = GraphStore::open_or_create(&graph).expect("open");
        let mined = cochange::mine(&store, &repo, &out, mode, prior)
            .unwrap()
            .unwrap();
        let ab = cochange_count(&store, "a.py", "b.py");
        (mined, ab, cochange_count(&store, "c.py", "d.py"))
    };
    let (mined, ab, _) = mine(Mode::Full, None);
    assert_eq!((mined.window_commits, ab), (4, Some(4)));

    // Two days later: the sidecar says so, since the clock cannot.
    let path = cochange::state_path(&out);
    let state = std::fs::read_to_string(&path).unwrap();
    let mut state: serde_json::Value = serde_json::from_str(&state).unwrap();
    for commit in state["commits"].as_array_mut().unwrap() {
        commit["committed"] = (commit["committed"].as_i64().unwrap() - 2 * 24 * 3600).into();
    }
    std::fs::write(&path, state.to_string()).unwrap();
    for i in 0..3 {
        change(["c.py", "d.py"], i, 0);
    }
    let (moved, ab, cd) = mine(Mode::Incremental, cochange::load_state(&path));
    assert_eq!((moved.mode, moved.commits_scanned), ("incremental", 3));
    assert_eq!((moved.window_commits, moved.edges_written), (3, 1));
    assert_eq!((ab, cd), (None, Some(3)));
}

/// `<last sha>..HEAD` of a rewritten branch leaves the dropped commits in the count.
#[test]
fn a_rewritten_history_is_mined_from_scratch() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (repo, out) = (tmp.path().join("repo"), tmp.path().join("out"));
    std::fs::create_dir_all(&repo).expect("mk repo");
    std::fs::create_dir_all(&out).expect("mk out");
    init_git(&repo);
    build_cochange_history(&repo);
    let graph = index(&repo, &out);
    let store = GraphStore::open_or_create(&graph).expect("open");
    cochange::mine(&store, &repo, &out, Mode::Full, None).unwrap();
    git(&repo, &["reset", "-q", "--hard", "HEAD~3"]);
    let prior = cochange::load_state(&cochange::state_path(&out));
    let mined = cochange::mine(&store, &repo, &out, Mode::Incremental, prior);
    assert_eq!(mined.unwrap().unwrap().mode, "full");
    assert_eq!(cochange_count(&store, "a.py", "b.py"), Some(3));
}

/// The log was read up to its 10,000th commit; the count of a large repository missed the others.
#[test]
fn every_commit_of_the_window_counts() {
    const COMMITS: usize = 10_050;
    let tmp = tempfile::tempdir().expect("temp dir");
    let (repo, out) = (tmp.path().join("repo"), tmp.path().join("out"));
    std::fs::create_dir_all(&repo).expect("mk repo");
    std::fs::create_dir_all(&out).expect("mk out");
    init_git(&repo);
    fast_import(&repo, COMMITS);
    let graph = index(&repo, &out);
    let store = GraphStore::open_or_create(&graph).expect("open");
    let mined = cochange::mine(&store, &repo, &out, Mode::Full, None)
        .unwrap()
        .unwrap();
    assert_eq!(mined.window_commits, COMMITS);
    assert_eq!(cochange_count(&store, "a.py", "b.py"), Some(COMMITS as i64));
}

/// `commits` commits that each change a.py and b.py.
fn fast_import(repo: &Path, commits: usize) {
    use std::io::Write;
    let mut stream = String::new();
    for i in 0..commits {
        stream += "commit refs/heads/main\ncommitter T <t@ap.dev> now\ndata 1\nc\n";
        for file in ["a.py", "b.py"] {
            let body = format!("X = {i}\n");
            stream += &format!("M 644 inline {file}\ndata {}\n{body}\n", body.len());
        }
    }
    let mut command = Command::new("git");
    command.arg("-C").arg(repo);
    command.args(["fast-import", "--quiet", "--date-format=now"]);
    let mut run = command
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("run git");
    run.stdin
        .take()
        .unwrap()
        .write_all(stream.as_bytes())
        .unwrap();
    assert!(run.wait().unwrap().success());
    git(repo, &["checkout", "-q", "-f", "main"]);
}

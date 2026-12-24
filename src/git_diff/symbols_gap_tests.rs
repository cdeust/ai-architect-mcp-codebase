use super::*;
use crate::test_support::work_time;

fn loaded(candidates: Vec<Candidate>) -> DiffSymbols {
    DiffSymbols {
        known_files: HashSet::from(["m.rs".to_string()]),
        nested_files: HashSet::new(),
        by_file: HashMap::from([("m.rs".to_string(), candidates)]),
    }
}

/// A hunk whose lines and gaps are all non-blank.
fn hunk(added: &[u64], gaps: &[u64]) -> FileHunk {
    FileHunk {
        file_path: "m.rs".to_string(),
        changed_lines: Vec::new(),
        added_lines: added.to_vec(),
        removal_gaps: gaps.to_vec(),
        nonblank_lines: added.to_vec(),
        nonblank_gaps: gaps.to_vec(),
        malformed: false,
        binary: false,
        renamed: false,
        is_new: false,
        is_deleted: false,
    }
}

fn function(id: &str, start: u64, end: u64) -> Candidate {
    Candidate {
        id: id.to_string(),
        name: id.to_string(),
        qualified_name: id.to_string(),
        label: "Function",
        start,
        end,
        overlap: 0,
    }
}

/// Claude review of PR #482: deleting `fn foo` just above `fn bar` (the
/// removal sits before line 5, where `bar` starts) is not a change of `bar`.
#[test]
fn a_removal_just_above_a_symbol_is_not_that_symbol() {
    let d = loaded(vec![function("m.rs::bar", 5, 8)]);
    let a = d.attribute(&hunk(&[], &[5]));
    assert_eq!(a.candidates[0].overlap, 0);
    assert_eq!(a.unattributed_lines, 1);
}

#[test]
fn a_removal_inside_a_symbol_is_that_symbol() {
    let d = loaded(vec![function("m.rs::bar", 5, 8)]);
    let a = d.attribute(&hunk(&[], &[7]));
    assert_eq!(a.candidates[0].overlap, 1);
    assert_eq!(a.unattributed_lines, 0);
}

/// Codex review of PR #482 (P2 on 205b1db): `@@ -2 +1,0 @@` removes the
/// first statement of a function on lines 1-3; the gap sits before line 2,
/// inside the function.
#[test]
fn a_removal_of_a_first_statement_is_its_function() {
    let d = loaded(vec![function("m.rs::f", 1, 3)]);
    let a = d.attribute(&hunk(&[], &[2]));
    assert_eq!(a.candidates[0].overlap, 1);
    // A gap before line 1 lies above every symbol.
    let a = d.attribute(&hunk(&[], &[1]));
    assert_eq!(a.candidates[0].overlap, 0);
    assert_eq!(a.unattributed_lines, 1);
}

/// Codex review of PR #482: a blank line inside a function (a multiline
/// string) is that function's change; outside every symbol it is no gap.
#[test]
fn a_blank_change_counts_inside_a_symbol_only() {
    let d = loaded(vec![function("m.rs::f", 1, 3)]);
    let mut h = hunk(&[2, 9], &[9]);
    h.nonblank_lines.clear();
    h.nonblank_gaps.clear();
    let a = d.attribute(&h);
    assert_eq!(a.candidates[0].overlap, 1);
    assert_eq!(a.unattributed_lines, 0, "blank line and blank gap at 9");
}

#[test]
fn rows_go_to_the_file_their_id_extends() {
    let owner = |files: &[&str], id: &'static str| {
        let mut d = loaded(Vec::new());
        d.known_files = files.iter().map(|it| it.to_string()).collect();
        d.owning_file(id)
    };
    assert_eq!(
        owner(&["a.rs", "src/a.rs"], "src/a.rs::f"),
        Some("src/a.rs")
    );
    assert_eq!(owner(&["a.rs"], "a.rsx::f"), None);
    // Longest match: a directory literally named `d::e.rs` beside a file `d`
    // (both legal on Unix).
    assert_eq!(owner(&["d", "d::e.rs"], "d::e.rs::f"), Some("d::e.rs"));
    // The name of a file can end with a colon too.
    assert_eq!(owner(&["d:"], "d:::f"), Some("d:"));
}

/// Codex security review of PR #482: a whole-file edit of 60,000
/// one-line symbols is one sweep, not a scan of every symbol per line.
#[test]
fn many_changed_lines_over_many_symbols_stay_fast() {
    let n = 60_000u64;
    let c: Vec<Candidate> = (1..=n)
        .map(|l| function(&format!("m.rs::T{l}"), l, l))
        .collect();
    let lines: Vec<u64> = (1..=n).collect();
    let (a, worked) = work_time(|| loaded(c).attribute(&hunk(&lines, &[])));
    assert!(worked < std::time::Duration::from_secs(10));
    assert!(!a.budget_exceeded);
    assert_eq!(a.unattributed_lines, 0);
    assert!(a.candidates.iter().all(|c| c.overlap == 1));
}

/// Deep nesting over many changed lines is one recomputation, not one
/// per line; a holding set that changes on every line runs out of the
/// work budget and says so, instead of running unbounded.
#[test]
fn deep_nesting_is_cheap_and_churn_hits_the_work_budget() {
    let depth = 3_000u64;
    let lines = 4_000u64;
    let nested: Vec<Candidate> = (0..depth)
        .map(|d| function(&format!("m.rs::N{d}"), 1, lines + depth - d))
        .collect();
    let changed: Vec<u64> = (1..=lines).collect();
    let a = loaded(nested.clone()).attribute(&hunk(&changed, &[]));
    assert!(!a.budget_exceeded);
    assert_eq!(a.unattributed_lines, 0);
    // One extra symbol per line makes the holding set change each time.
    let mut churn = nested;
    churn.extend((1..=lines).map(|l| function(&format!("m.rs::N0::L{l}"), l, l)));
    let a = loaded(churn).attribute(&hunk(&changed, &[]));
    assert!(a.budget_exceeded);
}

/// Codex security review of PR #482: one huge identifier over many
/// changed lines costs its bytes once, not once per line.
#[test]
fn a_huge_identifier_over_many_lines_is_charged_once() {
    let id = format!("m.rs::{}", "x".repeat(512 * 1024));
    let lines = 500_000u64;
    let c = vec![function(&id, 1, lines)];
    let changed: Vec<u64> = (1..=lines).collect();
    let (a, worked) = work_time(|| loaded(c).attribute(&hunk(&changed, &[])));
    assert!(worked < std::time::Duration::from_secs(10));
    assert!(!a.budget_exceeded);
    assert_eq!(a.candidates[0].overlap, lines);
}

/// Codex security review of PR #482: tens of thousands of nested Files
/// (`a.rs::<n>.rs`) cost one set lookup per `::` of each symbol id.
#[test]
fn nested_owner_lookup_is_linear() {
    let n = 50_000;
    let mut d = loaded(Vec::new());
    d.known_files = HashSet::from(["a.rs".to_string()]);
    d.nested_files = (0..n).map(|k| format!("a.rs::{k}.rs")).collect();
    let is_owned = |k: &i32| d.owning_file(&format!("a.rs::{k}.rs::f")).is_some();
    let (owned, worked) = work_time(|| (0..n).filter(is_owned).count());
    assert_eq!(owned, 0);
    assert_eq!(d.owning_file("a.rs::wide"), Some("a.rs"));
    assert!(worked < std::time::Duration::from_secs(10));
}

/// A diff of a thousand files costs one read of each table, not one for each
/// file or for each sixty-four of them.
#[test]
fn a_thousand_files_take_as_many_queries_as_one() {
    let dir = tempfile::tempdir().expect("a directory");
    let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("a store");
    store.create_schema().expect("a schema");
    let path = |i: usize| format!("src/m{i}.rs");
    let text = crate::graph_store::cypher_str;
    let file = |i: usize| ["id", "path"].map(|column| (column.to_string(), text(&path(i))));
    let function = |i: usize| {
        let id = text(&format!("{}::f", path(i)));
        let column = |name: &str, value: &str| (name.to_string(), value.to_string());
        let lines = [column("start_line", "1"), column("end_line", "2")];
        [column("id", &id), column("qualified_name", &id)]
            .into_iter()
            .chain(lines)
    };
    let files: Vec<_> = (0..1_000).map(|i| file(i).to_vec()).collect();
    let functions: Vec<Vec<_>> = (0..1_000).map(|i| function(i).collect()).collect();
    store.bulk_insert_nodes("File", &files).expect("files");
    store
        .bulk_insert_nodes("Function", &functions)
        .expect("functions");
    let count = |files: usize| {
        let paths: Vec<String> = (0..files).map(path).collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        store.count_queries(|| {
            let loaded = DiffSymbols::load(&store, &paths).expect("read");
            assert_eq!(loaded.by_file.len(), files);
        })
    };
    assert_eq!(count(1_000), count(1));
}

/// `d:::f` is of `d:` when the graph has that file, and of `d` when it does not.
#[test]
fn a_file_whose_name_ends_with_a_colon_is_known_and_keeps_its_symbols() {
    let owners = |files: &[&str], asked: &[&str]| {
        let dir = tempfile::tempdir().expect("a directory");
        let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("a store");
        store.create_schema().expect("a schema");
        let text = crate::graph_store::cypher_str;
        for file in files {
            let id = text(file);
            store
                .execute_query(&format!("CREATE (:File {{id: {id}, path: {id}}})"))
                .expect("a file");
        }
        let row = "{id: 'd:::f', qualified_name: 'd:::f', start_line: 1, end_line: 2}";
        store
            .execute_query(&format!("CREATE (:Function {row})"))
            .expect("a function");
        let loaded = DiffSymbols::load(&store, asked).expect("read");
        let known = asked.iter().filter(|it| loaded.known_files.contains(**it));
        let mut owners: Vec<String> = loaded.by_file.into_keys().collect();
        owners.sort();
        (known.count(), owners)
    };
    assert_eq!(owners(&["d", "d:"], &["d:"]), (1, vec!["d:".to_string()]));
    assert_eq!(owners(&["d", "d:"], &["d"]), (1, vec![]));
    assert_eq!(owners(&["d"], &["d"]), (1, vec!["d".to_string()]));
}

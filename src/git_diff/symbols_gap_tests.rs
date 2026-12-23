use super::*;

fn loaded(candidates: Vec<Candidate>) -> DiffSymbols {
    DiffSymbols {
        known_files: HashSet::from(["m.rs".to_string()]),
        nested_files: HashSet::new(),
        by_file: HashMap::from([("m.rs".to_string(), candidates)]),
        query_failed: false,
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
    assert_eq!(
        owning_file(&["a.rs", "src/a.rs"], "src/a.rs::f"),
        Some("src/a.rs")
    );
    assert_eq!(owning_file(&["a.rs"], "a.rsx::f"), None);
    // Longest match, whatever the order: a directory literally named
    // `d::e.rs` beside a file `d` (both legal on Unix).
    assert_eq!(
        owning_file(&["d", "d::e.rs"], "d::e.rs::f"),
        Some("d::e.rs")
    );
    assert_eq!(
        owning_file(&["d::e.rs", "d"], "d::e.rs::f"),
        Some("d::e.rs")
    );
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
    let started = std::time::Instant::now();
    let a = loaded(c).attribute(&hunk(&lines, &[]));
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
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
    let started = std::time::Instant::now();
    let a = loaded(c).attribute(&hunk(&changed, &[]));
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert!(!a.budget_exceeded);
    assert_eq!(a.candidates[0].overlap, lines);
}

/// Codex security review of PR #482: tens of thousands of nested Files
/// (`a.rs::<n>.rs`) cost one set lookup per `::` of each symbol id.
#[test]
fn nested_owner_lookup_is_linear() {
    let n = 50_000;
    let mut d = loaded(Vec::new());
    d.nested_files = (0..n).map(|k| format!("a.rs::{k}.rs")).collect();
    let started = std::time::Instant::now();
    let owned = (0..n)
        .filter(|k| d.owned_by_nested("a.rs", &format!("a.rs::{k}.rs::f")))
        .count();
    assert_eq!(owned, n);
    assert!(!d.owned_by_nested("a.rs", "a.rs::wide"));
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

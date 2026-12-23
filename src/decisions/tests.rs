use std::collections::BTreeSet;
use std::fmt::Debug;
use std::path::Path;

use super::table::{Answer, Table};
use super::verify_verdict::Findings;
use super::{
    change_scope, cloned, complexity, dangling_reference, dead_symbol, doc_claims, god_node,
    new_cycle, over_limit, security_gates, select,
};
use crate::simplification::VerifyVerdict;

/// Looks every combination of a section up, and compares the answer with the
/// row that a second reader finds at its place.
fn read_whole<A: Answer + Debug + PartialEq>(table: &'static Table<A>) -> (String, String) {
    let rows: Vec<Vec<&str>> = table
        .text
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let skipped = usize::from(!table.section.is_empty());
    let header = rows
        .iter()
        .position(|row| {
            (skipped == 0 || row[0] == table.section)
                && row[skipped..row.len() - 1] == *table.columns
        })
        .unwrap_or_else(|| panic!("{} has no section '{}'", table.file, table.section));
    let combinations = 1usize << table.columns.len();
    for place in 0..combinations {
        let cells = table.cells(place);
        let row = &rows[header + 1 + place];
        let expected: Vec<&str> = cells.iter().map(|&c| if c { "1" } else { "0" }).collect();
        assert_eq!(row[skipped..row.len() - 1], expected, "{}", table.file);
        let answer = table.answer(&cells).expect("a row for each combination");
        let named = A::NAMES.iter().find(|(_, known)| *known == answer);
        assert_eq!(named.map(|(name, _)| *name), row.last().copied());
    }
    // The section ends there: what follows is another, or the end of the file.
    let next = rows.get(header + 1 + combinations);
    assert!(next.is_none_or(|row| skipped == 1 && row[0] != table.section));
    (table.file.to_string(), table.section.to_string())
}

fn sections_read() -> BTreeSet<(String, String)> {
    BTreeSet::from([
        read_whole(Findings::table()),
        read_whole(change_scope::Selectors::table()),
        read_whole(cloned::Node::table()),
        read_whole(cloned::Ends::table()),
        read_whole(cloned::Limits::table()),
        read_whole(cloned::Copies::table()),
        read_whole(complexity::Node::table()),
        read_whole(complexity::Child::table()),
        read_whole(complexity::Measures::table()),
        read_whole(dangling_reference::Edge::table()),
        read_whole(dead_symbol::Declaration::table()),
        read_whole(dead_symbol::Symbol::table()),
        read_whole(doc_claims::Claim::table()),
        read_whole(doc_claims::Name::table()),
        read_whole(doc_claims::Trace::table()),
        read_whole(doc_claims::Declaration::table()),
        read_whole(doc_claims::Declarations::table()),
        read_whole(doc_claims::File::table()),
        read_whole(doc_claims::Function::table()),
        read_whole(doc_claims::Total::table()),
        read_whole(doc_claims::Shape::table()),
        read_whole(god_node::Symbol::table()),
        read_whole(new_cycle::Ends::table()),
        read_whole(new_cycle::Place::table()),
        read_whole(new_cycle::Component::table()),
        read_whole(security_gates::Neighbours::table()),
        read_whole(security_gates::Marks::table()),
        read_whole(security_gates::Surface::table()),
        read_whole(security_gates::Imports::table()),
        read_whole(security_gates::Coverage::table()),
        read_whole(security_gates::Input::table()),
    ])
}

/// A cell of a row is `0` or `1`, so any other line is a header.
fn sections_of_the_files() -> BTreeSet<(String, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/decisions");
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(folder).expect("the folder of the tables") {
        let path = entry.expect("an entry").path();
        if path.extension().is_none_or(|it| it != "tsv") {
            continue;
        }
        let file = path.file_name().expect("a name").to_string_lossy();
        for line in std::fs::read_to_string(&path).expect("a table").lines() {
            let cells: Vec<&str> = line.split('\t').collect();
            if matches!(cells[cells.len() - 2], "0" | "1") {
                continue;
            }
            let has_name = file != "verify_verdict.tsv" && !HAVE_ONE_SECTION.contains(&&*file);
            let section = if has_name { cells[0] } else { "" };
            found.insert((file.to_string(), section.to_string()));
        }
    }
    found
}

const HAVE_ONE_SECTION: [&str; 3] = ["change_scope.tsv", "dangling_reference.tsv", "god_node.tsv"];

#[test]
fn every_row_of_every_table_is_read() {
    assert_eq!(sections_read(), sections_of_the_files());
}

#[test]
fn a_table_that_lacks_a_row_or_a_name_gives_an_error() {
    let lacking = |text| {
        let table: &'static Table<VerifyVerdict> =
            Box::leak(Box::new(Table::new(("t.tsv", text), "", &["found"])));
        [table.answer(&[false]), table.answer(&[true])]
    };
    let no_header = lacking("0\tpass\n1\tblock\n");
    assert_eq!(
        no_header,
        [(); 2].map(|()| Err("t.tsv: no line begins with \"found\\t\"".to_string()))
    );
    let no_row = lacking("found\tverdict\n0\tpass\n");
    assert_eq!(
        no_row,
        [(); 2].map(|()| Err("t.tsv: no line begins with \"1\\t\"".to_string()))
    );
    let no_name = lacking("found\tverdict\n0\tpass\n1\tmaybe\n");
    assert_eq!(
        no_name,
        [(); 2].map(|()| Err("t.tsv: unknown answer 'maybe'".to_string()))
    );
}

/// The policy, written a second way.
#[test]
fn every_verdict_is_that_of_its_findings() {
    for place in 0..1usize << 9 {
        let expected = match (place >> 4, place & 0b1111) {
            (0, 0) => VerifyVerdict::Pass,
            (0, _) => VerifyVerdict::SimplifyRecommended,
            _ => VerifyVerdict::Block,
        };
        let cells = Findings::table().cells(place);
        assert_eq!(Findings::table().answer(&cells), Ok(expected), "{place}");
    }
}

#[test]
fn a_tally_is_over_when_more_rows_count_than_the_limit() {
    for rows in 0..1usize << 6 {
        let counts: Vec<bool> = (0..6).map(|place| rows >> place & 1 == 1).collect();
        let counted = counts.iter().filter(|&&it| it).count();
        for limit in 0..8 {
            let is_over = counted > limit;
            assert_eq!(over_limit(limit, &counts), is_over);
            let selected = select(limit, counts.iter(), |&&it| Ok(it)).expect("a selection");
            assert_eq!(selected.rows.len(), counted);
            assert_eq!(selected.is_over_limit, is_over);
        }
    }
}

#[test]
fn a_row_that_cannot_be_read_is_no_answer() {
    let unread = select(0, [true, false], |&it| match it {
        true => Ok(true),
        false => Err("unread".to_string()),
    });
    assert_eq!(unread.expect_err("an error"), "unread");
}

use super::{verify_verdict, Findings, TABLE};
use crate::simplification::VerifyVerdict;

const COLUMNS: [&str; 10] = [
    "dangling_reference",
    "new_cycle",
    "security_failed",
    "doc_contradicted",
    "scope_incomplete",
    "over_threshold",
    "cloned",
    "dead_symbol",
    "god_node",
    "verdict",
];

/// The bits of `row`, highest first, in the order of the columns.
fn findings(row: u16) -> Findings {
    let has = |place: u16| row & (1 << (8 - place)) != 0;
    Findings {
        dangling_reference: has(0),
        new_cycle: has(1),
        security_failed: has(2),
        doc_contradicted: has(3),
        scope_incomplete: has(4),
        over_threshold: has(5),
        cloned: has(6),
        dead_symbol: has(7),
        god_node: has(8),
    }
}

#[test]
fn the_table_has_one_row_for_each_combination() {
    let rows: Vec<&str> = TABLE.lines().collect();
    assert_eq!(rows[0], COLUMNS.join("\t"));
    // Nine findings, so 2^9 combinations.
    assert_eq!(rows.len(), 1 + (1 << 9));
    for row in 0..1 << 9 {
        assert!(rows[1 + usize::from(row)].starts_with(&findings(row).cells()));
    }
}

/// The proof stops at the decision: that the program printed it in the right
/// row is checked here, against the policy written a second way.
#[test]
fn every_row_holds_the_verdict_of_its_findings() {
    for row in 0..1u16 << 9 {
        let expected = match (row >> 4, row & 0b1111) {
            (0, 0) => VerifyVerdict::Pass,
            (0, _) => VerifyVerdict::SimplifyRecommended,
            _ => VerifyVerdict::Block,
        };
        assert_eq!(verify_verdict(findings(row)), Ok(expected), "row {row}");
    }
}

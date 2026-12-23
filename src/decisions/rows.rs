//! Whether more rows count than a limit allows, whatever their number.
//!
//! The server compiles this text less its contracts: `scripts/proved_sources.py` copies it from
//! `rattle/row_rules/src/lib.rt` to `src/decisions/rows.rs` (ADR-0062).

/// Whether more than `limit` of these rows count. It stops at the row that is one too many.
pub fn over_limit(limit: usize, rows: &[bool]) -> bool {
    let mut left = limit;
    for &counts in rows {
        if counts {
            if left == 0 {
                return true;
            }
            left -= 1;
        }
    }
    false
}

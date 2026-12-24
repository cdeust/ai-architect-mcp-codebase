//! What the nodes of a function's syntax tree add up to, and which sums are over their threshold.
//!
//! The server compiles this text less its contracts: `scripts/proved_sources.py` copies it from
//! `rattle/complexity/src/measures.rt` to `src/decisions/complexity/measures.rs` (ADR-0062).

use super::{Measures, Step};

/// A node as a walk through the tree meets it: before the nodes below it, and after them.
#[derive(Clone, Copy)]
pub enum Visit {
    Open(Step),
    Close(Step),
}

/// What is measured of a function, or what is allowed.
#[derive(Clone, Copy, Debug)]
pub struct Counts {
    pub cyclomatic: usize,
    pub cognitive: usize,
    pub nesting: usize,
    pub lines: usize,
}

/// The measures of a function on `lines` lines. A sum that doesn't fit is the greatest number.
pub fn measure(visits: &[Visit], lines: usize) -> Counts {
    let mut cyclomatic: usize = 1;
    let mut cognitive: usize = 0;
    let mut nesting: usize = 0;
    let mut depth: usize = 0;
    for &visit in visits {
        match visit {
            Visit::Open(Step::Nest) => {
                depth += 1;
                nesting = nesting.max(depth);
                cyclomatic = cyclomatic.saturating_add(1);
                cognitive = cognitive.saturating_add(depth);
            }
            Visit::Open(Step::Branch) => {
                cyclomatic = cyclomatic.saturating_add(1);
                cognitive = cognitive.saturating_add(1);
            }
            Visit::Open(Step::Deepen) => {
                depth += 1;
                nesting = nesting.max(depth);
            }
            Visit::Close(Step::Nest | Step::Deepen) => depth = depth.saturating_sub(1),
            Visit::Open(Step::Enter | Step::Pass) => {}
            Visit::Close(Step::Enter | Step::Branch | Step::Pass) => {}
        }
    }
    Counts {
        cyclomatic,
        cognitive,
        nesting,
        lines,
    }
}

/// Which of the measures are greater than their threshold.
pub fn compare(counts: Counts, thresholds: Counts) -> Measures {
    Measures {
        cyclomatic_over: counts.cyclomatic > thresholds.cyclomatic,
        cognitive_over: counts.cognitive > thresholds.cognitive,
        nesting_over: counts.nesting > thresholds.nesting,
        lines_over: counts.lines > thresholds.lines,
    }
}

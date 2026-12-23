//! The verdict of `codebase_verify`, read from a decision table.
//!
//! `src/decisions/verify_verdict.tsv` is the output of `rattle/verify_verdict`,
//! a program whose decision is proved: a blocking finding always blocks, one
//! more finding never makes the verdict milder, and only the absence of any
//! finding passes. This module holds no rule of its own. `scripts/ci_rattle.sh`,
//! in the job `proof` of the Pipeline, proves the program again, runs it, and
//! refuses a table that differs by one byte.

use super::VerifyVerdict;

const TABLE: &str = include_str!("../decisions/verify_verdict.tsv");

/// What the five checks found. The first five findings block; the last four
/// ask for simplification.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Findings {
    pub dangling_reference: bool,
    pub new_cycle: bool,
    pub security_failed: bool,
    pub doc_contradicted: bool,
    pub scope_incomplete: bool,
    pub over_threshold: bool,
    pub cloned: bool,
    pub dead_symbol: bool,
    pub god_node: bool,
}

impl Findings {
    /// The cells that open this combination's row, in the order of the header.
    fn cells(self) -> String {
        [
            self.dangling_reference,
            self.new_cycle,
            self.security_failed,
            self.doc_contradicted,
            self.scope_incomplete,
            self.over_threshold,
            self.cloned,
            self.dead_symbol,
            self.god_node,
        ]
        .map(|found| if found { "1\t" } else { "0\t" })
        .concat()
    }
}

/// An error names a combination the table lacks, or a verdict it misspells:
/// no verdict is made up in its place.
pub(super) fn verify_verdict(found: Findings) -> Result<VerifyVerdict, String> {
    let cells = found.cells();
    let name = TABLE
        .lines()
        .find_map(|row| row.strip_prefix(cells.as_str()))
        .ok_or_else(|| format!("codebase_verify: no verdict for {found:?}"))?;
    [
        VerifyVerdict::Pass,
        VerifyVerdict::SimplifyRecommended,
        VerifyVerdict::Block,
    ]
    .into_iter()
    .find(|verdict| verdict.as_str() == name)
    .ok_or_else(|| format!("codebase_verify: unknown verdict '{name}' for {found:?}"))
}

#[cfg(test)]
#[path = "verify_verdict_tests.rs"]
mod tests;

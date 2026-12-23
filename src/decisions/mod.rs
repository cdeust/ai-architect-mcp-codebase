//! Decisions, read from the tables that proved programs print (ADR-0062).
//!
//! Each `.tsv` file here is the output of the program of `rattle/` with its
//! name. The theorem of the program covers both the decision and the bytes that
//! it writes. A file has one or more sections. A section starts with a header
//! that names its cells, and has one row for each combination of them. Nothing
//! in the server decides what a row already says: the code reads the cells from
//! the graph, the diff or the source, and looks the answer up.
//!
//! A table is finite, and a loop is not. The loops that decide over rows or nodes
//! of any number, `rows` and `complexity::measures`, are the proved text itself:
//! `scripts/proved_sources.py` copies it here without its contracts.

pub(crate) mod change_scope;
pub(crate) mod cloned;
pub(crate) mod complexity;
pub(crate) mod dangling_reference;
pub(crate) mod dead_symbol;
pub(crate) mod doc_claims;
pub(crate) mod god_node;
pub(crate) mod new_cycle;
mod rows;
pub(crate) mod security_gates;
mod select;
mod table;
pub(crate) mod verify_verdict;

pub(crate) use rows::over_limit;
pub(crate) use select::{select, Selection};
pub(crate) use table::{decision, Answer, Table};

#[cfg(test)]
mod tests;

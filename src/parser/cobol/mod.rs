//! The COBOL reader, written by hand (ADR-0070): no grammar for it can be taken as a dependency.
//!
//! - `words`: the reference formats, comments, continued lines, literals;
//! - `replacing`: `REPLACE`, and the rules of `COPY ... REPLACING`;
//! - `reader`: divisions, programs, sections, paragraphs, `COPY`, `EXEC`;
//! - `statements`: `PERFORM`, `GO TO`, `CALL` and what else runs a name;
//! - `emit`: the nodes.
//!
//! COBOL compares names without case, so every name is kept in upper case: the resolver compares them as they are.
//! A copied file is read on its own. What it becomes in each file that copies it is for `resolver::cobol` to say.

mod emit;
mod reader;
mod replacing;
mod statements;
#[cfg(test)]
mod tests;
mod words;

pub(crate) use emit::{
    KIND_ENTRY, KIND_FUNCTION, KIND_PARAGRAPH, KIND_PROGRAM, KIND_SECTION, LINKAGE_COMMON,
};
pub(crate) use replacing::NameRules;

use super::{merged_ranges, IndexedParse, ParseResult};

/// The symbols of a COBOL file, and the names it holds as values.
///
/// postcondition: the ids of the nodes of one label are distinct; the time and the memory taken are in proportion to
/// the length of `source`, whatever it holds.
pub(super) fn parse(source: &str, file: &str) -> IndexedParse {
    let words = replacing::replaced(words::words_of(source));
    let read = reader::Reader::of(file, &words).read();
    let error_ranges = merged_ranges(read.unread);
    IndexedParse {
        java_unit: None,
        parsed: ParseResult {
            nodes: read.out.nodes,
            refs: read.out.refs,
            parse_errors: u32::try_from(error_ranges.len()).unwrap_or(u32::MAX),
            error_ranges,
        },
        ts_module_imports: None,
        value_reads: read.values,
    }
}

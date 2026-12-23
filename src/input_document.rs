//! A document that a caller names by path: a finding, a PRD, the affected symbols of a PRD.
//!
//! It is read whole into memory, so it has the bound of the same document sent inline.

use crate::indexer::manifest::read_regular_capped;
use std::path::Path;

/// source: `stdio_frame`, whose frames of 32 MiB carry the documents that are sent inline.
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// The bytes of the document at `path`, or a refusal that says why.
pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let refused = || {
        let path = path.display();
        format!("{path}: not a regular file, not readable, or over {MAX_BYTES} bytes")
    };
    read_regular_capped(path, MAX_BYTES)
        .map(|(bytes, _)| bytes)
        .ok_or_else(refused)
}

//! One bounded read of a source file, shared by the parse and by the passes that scan its text (links, IaC).
//!
//! A file past `MAX_PARSE_BYTES` is not read: its size is known before its bytes. The walk keeps it, so it has a
//! File node whatever its size, and the pass that leaves it out names it in the coverage report (ADR-0061).

use super::MAX_PARSE_BYTES;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(in crate::indexer) enum SourceText {
    Text(String),
    /// Past `MAX_PARSE_BYTES`, with its size.
    Oversized(u64),
    /// Not opened, or not UTF-8, with the reason.
    Unreadable(String),
}

/// postcondition: at most one byte past `MAX_PARSE_BYTES` is read, even when the file grows meanwhile.
pub(in crate::indexer) fn read(path: &Path) -> SourceText {
    let mut bytes = Vec::new();
    let read = File::open(path).and_then(|file| {
        let size = file.metadata()?.len();
        if size <= MAX_PARSE_BYTES {
            file.take(MAX_PARSE_BYTES + 1).read_to_end(&mut bytes)?;
        }
        Ok(size.max(bytes.len() as u64))
    });
    match read {
        Err(e) => SourceText::Unreadable(format!("read_error: {e}")),
        Ok(size) if size > MAX_PARSE_BYTES => SourceText::Oversized(size),
        Ok(_) => String::from_utf8(bytes)
            .map(SourceText::Text)
            .unwrap_or_else(|e| SourceText::Unreadable(format!("read_error: {e}"))),
    }
}

/// How the coverage report says that a file is past the bound.
pub(in crate::indexer) fn oversized(size: u64) -> String {
    format!("oversized: {size} bytes > MAX_PARSE_BYTES {MAX_PARSE_BYTES}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(size: u64) -> SourceText {
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(size).unwrap();
        read(file.path())
    }

    #[test]
    fn the_bound_itself_is_read_and_one_byte_more_is_named_with_its_size() {
        assert!(
            matches!(written(MAX_PARSE_BYTES), SourceText::Text(t) if t.len() as u64 == MAX_PARSE_BYTES)
        );
        let over = MAX_PARSE_BYTES + 1;
        assert!(matches!(written(over), SourceText::Oversized(size) if size == over));
    }

    #[test]
    fn bytes_that_are_no_text_are_unreadable() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), [0xff, 0xfe]).unwrap();
        assert!(matches!(read(file.path()), SourceText::Unreadable(why) if why.contains("utf-8")));
        assert!(matches!(
            read(Path::new("/nonexistent/file")),
            SourceText::Unreadable(_)
        ));
    }
}

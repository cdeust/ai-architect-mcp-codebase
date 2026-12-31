//! One bounded read of a source file, shared by the parse and by the passes that read its text (links, IaC,
//! search index).
//!
//! A file past `MAX_PARSE_BYTES` is not read: its size is known before its bytes. The walk keeps it, so it has a
//! File node whatever its size, and the pass that leaves it out names it in the coverage report (ADR-0061).

use super::{coverage::OVERSIZED, MAX_PARSE_BYTES};
use crate::decisions::source_file::{Content, Reading};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Extensions of prose, which the search index holds whole and the parser turns into no symbol. Deliberately narrow:
/// it lists well-known documentation formats, not whatever is text, since the bodies of the sources would repeat the
/// index of their symbols at several times its size.
const PROSE_EXTENSIONS: &[&str] = &["md", "markdown", "mdx", "txt", "rst", "adoc"];

pub(crate) fn is_prose(extension: &str) -> bool {
    let known = PROSE_EXTENSIONS.iter();
    known.into_iter().any(|e| extension.eq_ignore_ascii_case(e))
}

pub(crate) enum SourceText {
    Text(String),
    /// Past `MAX_PARSE_BYTES`, with its size.
    Oversized(u64),
    /// Not opened, or not UTF-8, with the reason.
    Unreadable(String),
}

/// The text of a source: bytes that are not UTF-8 are no text.
pub(in crate::indexer) fn read(path: &Path) -> SourceText {
    content_of(path, false)
}

/// The text of a file whose encoding is set outside of it: a prose file, or a Java source, which a build decodes by a
/// setting of its own (JLS §3.1). An old encoding costs the words that hold a byte of it, not the document.
pub(crate) fn read_mended(path: &Path) -> SourceText {
    content_of(path, true)
}

fn content_of(path: &Path, is_prose: bool) -> SourceText {
    let unreadable = |why: &dyn std::fmt::Display| format!("read_error: {why}");
    let mut found = Reading {
        is_prose,
        ..Reading::default()
    };
    let (mut size, mut text, mut why) = (0, String::new(), String::new());
    match read_bytes(path) {
        Err(e) => why = unreadable(&e),
        Ok((length, bytes)) => {
            size = length;
            found.was_read = true;
            found.is_too_large = size > MAX_PARSE_BYTES;
            match String::from_utf8(bytes) {
                Ok(whole) => {
                    found.is_text = true;
                    text = whole;
                }
                Err(e) => {
                    why = unreadable(&e);
                    text = String::from_utf8_lossy(e.as_bytes()).into_owned();
                }
            }
        }
    }
    match found.decide() {
        Ok(Content::Text | Content::Mended) => SourceText::Text(text),
        Ok(Content::Oversized) => SourceText::Oversized(size),
        Ok(Content::Unreadable) => SourceText::Unreadable(why),
        Err(undecided) => SourceText::Unreadable(undecided),
    }
}

/// The size of a file and its bytes, of which none is read when the size is past `MAX_PARSE_BYTES`.
/// postcondition: at most one byte past `MAX_PARSE_BYTES` is read, even when the file grows meanwhile.
fn read_bytes(path: &Path) -> std::io::Result<(u64, Vec<u8>)> {
    let mut bytes = Vec::new();
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    if size <= MAX_PARSE_BYTES {
        file.take(MAX_PARSE_BYTES + 1).read_to_end(&mut bytes)?;
    }
    Ok((size.max(bytes.len() as u64), bytes))
}

/// The size of a file past `MAX_PARSE_BYTES`, without reading it.
pub(in crate::indexer) fn size_past_the_bound(path: &Path) -> Option<u64> {
    let size = std::fs::metadata(path).ok()?.len();
    (size > MAX_PARSE_BYTES).then_some(size)
}

/// How the coverage report says that a file is past the bound.
pub(in crate::indexer) fn oversized(size: u64) -> String {
    format!("{OVERSIZED}: {size} bytes > MAX_PARSE_BYTES {MAX_PARSE_BYTES}")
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
        assert!(matches!(read_mended(file.path()), SourceText::Text(_)));
        assert!(matches!(
            read(Path::new("/nonexistent/file")),
            SourceText::Unreadable(_)
        ));
    }
}

//! The bytes of a [`Unit`] in the graph.
use super::Unit;
use crate::parser::MAX_PARSE_BYTES;
use std::io::{Read, Write};

/// The bytes that the graph keeps. JSON, because the crate already reads and writes it, and because a field that a later
/// release adds makes an old row unreadable, never misread; compressed, because the names of a file repeat.
/// source: the fastest level of zstd that is not a negative one: a row is written once for each file of an index.
const LEVEL: i32 = 1;

/// The most that one row may expand to. A graph can come from somebody else's repository, and a few kilobytes of zstd
/// expand to gigabytes.
/// source: 16 times the largest source that the index reads. Of the 3,955 rows of twelve public repositories, the one
/// that grows the most has 8.5 bytes for each byte of its source, and the largest has 1.2 MB (1 January 2027).
const MAX_ROW: u64 = 16 * MAX_PARSE_BYTES;

/// How many times its own size a row may expand to, so that many small rows are no way around `MAX_ROW`.
/// source: a policy value, 18 times the 14 of the same rows that is the most.
const MAX_RATIO: u64 = 256;

/// The window of a frame, as a power of two: the decoder allocates it before it reads a byte.
/// source: RFC 8878 §3.1.1.1.2, 8 MB for a decoder, and no more asked of an encoder.
const MAX_WINDOW_LOG: u32 = 23;

/// The row of a file. One that `unpack` would refuse is never written: what stands for it says that the file may call
/// every name.
pub(crate) fn pack(path: &str, unit: &Unit) -> Result<Vec<u8>, String> {
    let failed = || format!("java unit: {path} has no row");
    row(unit)
        .or_else(|| row(&super::unread(path, None)))
        .ok_or_else(failed)
}

fn row(unit: &Unit) -> Option<Vec<u8>> {
    let mut text = Bounded(Vec::new());
    serde_json::to_writer(&mut text, unit).ok()?;
    let bytes = zstd::encode_all(text.0.as_slice(), LEVEL).ok()?;
    unpack(&bytes).is_some().then_some(bytes)
}

/// None for a row that another release wrote in another form, and for one that no source of the index gives: its file
/// then proves nothing. Besides the sizes, serde_json refuses a text of more than 127 levels.
pub(crate) fn unpack(bytes: &[u8]) -> Option<Unit> {
    let unit: Unit = serde_json::from_slice(&expanded(bytes)?).ok()?;
    unit.is_whole().then_some(unit)
}

fn expanded(bytes: &[u8]) -> Option<Vec<u8>> {
    let most = MAX_ROW.min(MAX_RATIO * bytes.len() as u64);
    let mut frames = zstd::stream::read::Decoder::with_buffer(bytes).ok()?;
    frames.window_log_max(MAX_WINDOW_LOG).ok()?;
    let mut text = Vec::new();
    frames.take(most + 1).read_to_end(&mut text).ok()?;
    (text.len() as u64 <= most).then_some(text)
}

/// A text that never grows past `MAX_ROW`.
struct Bounded(Vec<u8>);

impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if (self.0.len() + bytes.len()) as u64 > MAX_ROW {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.0.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

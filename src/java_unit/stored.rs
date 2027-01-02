//! The bytes of a [`Unit`] in the graph.
use super::Unit;
use crate::parser::MAX_PARSE_BYTES;
use std::io::{Read, Write};
use std::ops::Range;

/// The bytes that the graph keeps. JSON, because the crate already reads and writes it, and because a field that a later
/// release adds makes an old row unreadable, never misread; compressed, because the names of a file repeat.
/// source: the fastest level of zstd that is not a negative one: a row is written once for each file of an index.
const LEVEL: i32 = 1;

/// The most that one row may expand to. A graph can come from somebody else's repository, and a few kilobytes of zstd
/// expand to gigabytes.
/// source: 32 times the largest source that the index reads. Of 20 statements and declarations repeated to that size, those
/// that a class file can hold grow the most as `a();`, 24 bytes for each byte of the source (1 January 2027). Over the
/// 3,803 sources of twelve public applications the most is 13.
const MAX_ROW: u64 = 32 * MAX_PARSE_BYTES;

/// How many times its own size a row may expand to, so that many small rows are no way around `MAX_ROW`. A source that
/// repeats itself, as a table that a generator writes, goes far past it: [`padded`].
/// source: a policy value, 19 times the 13 that is the most over the same sources (1 January 2027).
const MAX_RATIO: u64 = 256;

/// What all the rows of a graph may expand to together: this, and so many times their own size. Without it, a hundred
/// rows of 128 KB that each keep to their own bound took 3 GB. The ratio of one row is for a source that repeats itself,
/// and a repository is not made of these alone.
/// source: policy values. The largest row that a source can have, sixteen times; and more than twice the 13 that is the most
/// for one row over the same sources as `MAX_RATIO` (1 January 2027).
const ALL_ROWS: u64 = 16 * MAX_ROW;
const MAX_RATIO_OF_ALL: u64 = 32;

/// The head of a frame that a decoder skips.
/// source: RFC 8878 §3.1.2
const SKIPPED: u32 = 0x184D_2A50;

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
    let bytes = padded(bytes, text.0.len());
    unpack(&bytes).is_some().then_some(bytes)
}

/// The row with as many bytes as `MAX_RATIO` asks for a text of this length, in a frame that says nothing: what a source
/// repeats does not make it unread, and a row still pays for what it expands to.
fn padded(mut bytes: Vec<u8>, length: usize) -> Vec<u8> {
    let least = length.div_ceil(MAX_RATIO as usize);
    if let Some(missing) = least.checked_sub(bytes.len()).filter(|it| *it > 0) {
        bytes.extend(SKIPPED.to_le_bytes());
        bytes.extend((missing as u32).to_le_bytes());
        bytes.resize(bytes.len() + missing, 0);
    }
    bytes
}

/// None for a row that another release wrote in another form, and for one that no source of the index gives: its file
/// then proves nothing. serde_json refuses a text of more than 127 levels, and no source gives one: a type is a list of
/// tokens (`type_tokens.rs`), and the other parts name each other by their index.
pub(crate) fn unpack(bytes: &[u8]) -> Option<Unit> {
    let unit: Unit = serde_json::from_slice(&expanded(bytes)?).ok()?;
    unit.is_whole().then_some(unit)
}

fn expanded(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut text = Vec::new();
    expand(bytes, &mut text).map(|_| text)
}

/// How many bytes it writes; none when that is more than a row may have.
fn expand(bytes: &[u8], to: &mut impl Write) -> Option<u64> {
    let most = most_of(bytes.len());
    let mut frames = zstd::stream::read::Decoder::with_buffer(bytes).ok()?;
    frames.window_log_max(MAX_WINDOW_LOG).ok()?;
    let length = std::io::copy(&mut frames.take(most + 1), to).ok()?;
    (length <= most).then_some(length)
}

/// How many bytes a row expands to, without keeping them: zero for one that [`unpack`] refuses by its size.
pub(crate) fn length(bytes: &[u8]) -> u64 {
    expand(bytes, &mut std::io::sink()).unwrap_or(0)
}

/// How many rows are read, of all those of a graph in their order, given by their sizes: they are in memory together, so
/// they have a bound together. Past it a row is not read, and its file proves nothing. `lengths` gives the [`length`] of
/// some of them, which costs the time to expand them: it is asked for as many at once as `ALL_ROWS` holds at most, and for
/// none once the bound is passed.
pub(crate) fn within_all(
    sizes: &[usize],
    mut lengths: impl FnMut(Range<usize>) -> Result<Vec<u64>, String>,
) -> Result<usize, String> {
    let size: u64 = sizes.iter().map(|it| *it as u64).sum();
    let most = ALL_ROWS + MAX_RATIO_OF_ALL * size;
    let (mut start, mut all) = (0, 0);
    while start < sizes.len() {
        let mut asked = 0;
        let next = sizes[start..].iter().take_while(|it| {
            asked += most_of(**it);
            asked <= ALL_ROWS
        });
        let end = start + next.count();
        for (index, length) in (start..end).zip(lengths(start..end)?) {
            all += length;
            if all > most {
                return Ok(index);
            }
        }
        start = end;
    }
    Ok(start)
}

/// The most that a row of this size may expand to.
fn most_of(size: usize) -> u64 {
    MAX_ROW.min(MAX_RATIO * size as u64)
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

//! Bounded line framing for stdio JSON-RPC 2.0 transport.
//!
//! Prevents unbounded memory growth from runaway or malformed frames while
//! keeping framing synchronized across subsequent newline-delimited messages.

use std::io::{self, BufRead};

/// Hard ceiling for a single newline-delimited JSON-RPC frame on stdio (32 MiB).
pub(crate) const MAX_RPC_FRAME_BYTES: usize = 32 * 1024 * 1024;

pub(crate) enum FrameRead {
    Eof,
    Line(Vec<u8>),
    TooLarge,
}

/// Reads one newline-delimited frame without allocating past `max_bytes`.
/// When a line exceeds `max_bytes`, the buffered prefix is dropped and the
/// remaining bytes up to the next `\n` (or EOF) are drained so the next
/// message starts cleanly on a frame boundary.
pub(crate) fn read_bounded_line(
    input: &mut impl BufRead,
    max_bytes: usize,
) -> io::Result<FrameRead> {
    let mut buf = Vec::new();
    let mut overflowed = false;
    loop {
        let available = input.fill_buf()?;
        if available.is_empty() {
            return Ok(if overflowed {
                FrameRead::TooLarge
            } else if buf.is_empty() {
                FrameRead::Eof
            } else {
                FrameRead::Line(buf)
            });
        }
        let nl_pos = available.iter().position(|&b| b == b'\n');
        let chunk_len = nl_pos.map_or(available.len(), |pos| pos + 1);
        if !overflowed {
            if buf.len().saturating_add(chunk_len) > max_bytes {
                overflowed = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&available[..chunk_len]);
            }
        }
        input.consume(chunk_len);
        if nl_pos.is_some() {
            return Ok(if overflowed {
                FrameRead::TooLarge
            } else {
                FrameRead::Line(buf)
            });
        }
    }
}

//! Bounded line framing for stdio JSON-RPC 2.0 transport.
//!
//! Prevents unbounded memory growth from runaway or malformed frames while
//! keeping framing synchronized across subsequent newline-delimited messages.

use serde_json::Value;
use std::io::{self, BufRead};

/// Hard ceiling for a single newline-delimited JSON-RPC frame on stdio (32 MiB): a frame is buffered whole, and a
/// peer that never ends its line must not take the memory. A longer one is answered with a named error.
pub(crate) const MAX_RPC_FRAME_BYTES: usize = crate::input_document::MAX_BYTES as usize;

#[derive(Debug)]
pub(crate) struct RpcRequest {
    /// `None` iff the `"id"` member was absent (JSON-RPC 2.0 Notification).
    /// `Some(Value::Null)` iff `"id": null` was explicitly present (Request).
    pub(crate) id: Option<Value>,
    pub(crate) method: String,
    pub(crate) params: Value,
}

pub(crate) enum ParsedFrame {
    Request(RpcRequest),
    ParseError(String),
    InvalidRequest { id: Value, detail: String },
}

/// Parses a trimmed stdio line into a JSON-RPC 2.0 request, cleanly separating
/// JSON syntax failures (`-32700 Parse error`) from invalid request envelopes
/// (`-32600 Invalid Request`) and preserving explicit `"id": null` as a
/// request rather than a notification (JSON-RPC 2.0 §4–§5).
pub(crate) fn parse_rpc_frame(trimmed: &str) -> ParsedFrame {
    let raw = match serde_json::from_str::<Value>(trimmed) {
        Ok(v) => v,
        Err(e) => return ParsedFrame::ParseError(e.to_string()),
    };
    let Value::Object(mut obj) = raw else {
        return ParsedFrame::InvalidRequest {
            id: Value::Null,
            detail: "request frame must be a JSON object".to_string(),
        };
    };
    let id = match obj.remove("id") {
        None => None,
        Some(v) if v.is_null() || v.is_string() || v.is_number() => Some(v),
        Some(_) => {
            return ParsedFrame::InvalidRequest {
                id: Value::Null,
                detail: "request id must be a string, number, or null".to_string(),
            };
        }
    };
    let method = match obj.remove("method") {
        Some(Value::String(m)) => m,
        _ => {
            return ParsedFrame::InvalidRequest {
                id: id.unwrap_or(Value::Null),
                detail: "request method must be a string".to_string(),
            };
        }
    };
    let params = obj.remove("params").unwrap_or(Value::Null);
    ParsedFrame::Request(RpcRequest { id, method, params })
}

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

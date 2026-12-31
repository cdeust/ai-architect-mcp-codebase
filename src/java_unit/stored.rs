//! The bytes of a [`Unit`] in the graph.
use super::Unit;

/// The bytes that the graph keeps. JSON, because the crate already reads and writes it, and because a field that a later
/// release adds makes an old row unreadable, never misread; compressed, because the names of a file repeat.
/// source: the fastest level of zstd that is not a negative one: a row is written once for each file of an index.
const LEVEL: i32 = 1;

pub(crate) fn pack(unit: &Unit) -> Result<Vec<u8>, String> {
    let text = serde_json::to_vec(unit).map_err(|e| format!("java unit: {e}"))?;
    zstd::encode_all(text.as_slice(), LEVEL).map_err(|e| format!("java unit: {e}"))
}

/// None for a row that another release wrote in another form: its file then proves nothing.
pub(crate) fn unpack(bytes: &[u8]) -> Option<Unit> {
    let text = zstd::decode_all(bytes).ok()?;
    serde_json::from_slice(&text).ok()
}

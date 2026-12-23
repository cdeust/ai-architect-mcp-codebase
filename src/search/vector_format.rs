// search::vector_format — the sparse binary on-disk format for the TF-IDF
// index.
//
// Split from `search/vector.rs`, which was over the §4.1 cap. Reading and
// writing the format is a concern of its own: the two halves must agree field
// for field, and keeping them adjacent is what makes a mismatch visible.

use super::vector::{VectorDoc, VectorIndex, VECTOR_MAGIC, VECTOR_VERSION};
use std::io::{BufReader, Read, Take, Write};
use std::mem::size_of;
use std::path::Path;

// ---------------------------------------------------------------------------
// Persistence — sparse binary format
// ---------------------------------------------------------------------------

pub(super) fn save_index(index: &VectorIndex, dir: &Path) -> Result<(), String> {
    let path = dir.join("vector_index.bin");
    let mut w = Vec::new();

    write_u32(&mut w, VECTOR_MAGIC)?;
    write_u32(&mut w, VECTOR_VERSION)?;
    write_u32(&mut w, index.vocabulary.len() as u32)?;
    write_u32(&mut w, index.docs.len() as u32)?;

    for term in &index.vocabulary {
        write_string(&mut w, term)?;
    }
    for doc in &index.docs {
        write_doc(&mut w, doc)?;
    }
    crate::atomic_file::atomic_write(&path, &w).map_err(|e| format!("write vector index: {e}"))?;
    Ok(())
}

fn write_doc<W: Write>(w: &mut W, doc: &VectorDoc) -> Result<(), String> {
    write_string(w, &doc.qualified_name)?;
    write_string(w, &doc.name)?;
    write_string(w, &doc.label)?;
    write_string(w, &doc.file_path)?;
    write_u32(w, doc.terms.len() as u32)?;
    for (id, weight) in &doc.terms {
        write_u32(w, *id)?;
        write_f32(w, *weight)?;
    }
    Ok(())
}

/// The rest of the index file. A length prefix that asks for more than `limit()` bytes is forged, so the file
/// itself bounds every count and every allocation (`SEC-CB-009`).
type Source = Take<BufReader<std::fs::File>>;

/// Refuses `count` items of at least `each` bytes when the file cannot hold them.
fn fits(r: &Source, count: usize, each: u64, what: &str) -> Result<(), String> {
    let left = r.limit();
    if (count as u64).saturating_mul(each) > left {
        return Err(format!(
            "vector index {what} {count} exceeds the {left} bytes left in the file"
        ));
    }
    Ok(())
}

/// The bytes of a `u32`, which is also those of an empty string: its length alone.
const U32_BYTES: u64 = size_of::<u32>() as u64;
/// The bytes of the smallest document: four strings and a term count.
const DOC_BYTES: u64 = 5 * U32_BYTES;
/// The bytes of a term id and its weight.
const TERM_BYTES: u64 = 2 * U32_BYTES;

pub(super) fn load_index(dir: &Path) -> Result<VectorIndex, String> {
    let path = dir.join("vector_index.bin");
    let meta = std::fs::symlink_metadata(&path).map_err(|e| format!("stat vector index: {e}"))?;
    if !meta.file_type().is_file() {
        return Err("vector index is not a regular file".to_string());
    }
    let file = std::fs::File::open(&path).map_err(|e| format!("open vector index: {e}"))?;
    let mut r = BufReader::new(file).take(meta.len());

    let magic = read_u32(&mut r)?;
    if magic != VECTOR_MAGIC {
        return Err(format!("bad vector index magic: 0x{magic:08x}"));
    }
    let version = read_u32(&mut r)?;
    if version != VECTOR_VERSION {
        return Err(format!("unsupported vector index version: {version}"));
    }
    let vocab_size = read_u32(&mut r)? as usize;
    let doc_count = read_u32(&mut r)? as usize;

    fits(&r, vocab_size, U32_BYTES, "vocab_size")?;
    let mut vocabulary = Vec::new();
    for _ in 0..vocab_size {
        vocabulary.push(read_string(&mut r)?);
    }
    fits(&r, doc_count, DOC_BYTES, "doc_count")?;
    let mut docs = Vec::new();
    for _ in 0..doc_count {
        docs.push(read_doc(&mut r, vocab_size)?);
    }
    Ok(VectorIndex { docs, vocabulary })
}

fn read_doc(r: &mut Source, vocab_size: usize) -> Result<VectorDoc, String> {
    let qualified_name = read_string(r)?;
    let name = read_string(r)?;
    let label = read_string(r)?;
    let file_path = read_string(r)?;
    let nnz = read_u32(r)? as usize;
    fits(r, nnz, TERM_BYTES, "doc terms")?;
    let mut terms = Vec::with_capacity(nnz);
    for _ in 0..nnz {
        let id = read_u32(r)?;
        if id as usize >= vocab_size {
            return Err(format!("vector index term {id} is not in the vocabulary"));
        }
        terms.push((id, read_f32(r)?));
    }
    Ok(VectorDoc {
        qualified_name,
        name,
        label,
        file_path,
        terms,
    })
}

// ---------------------------------------------------------------------------
// Little-endian IO primitives (no external crate needed).
// ---------------------------------------------------------------------------

fn write_u32<W: Write>(w: &mut W, v: u32) -> Result<(), String> {
    w.write_all(&v.to_le_bytes())
        .map_err(|e| format!("write u32: {e}"))
}

fn write_f32<W: Write>(w: &mut W, v: f32) -> Result<(), String> {
    w.write_all(&v.to_le_bytes())
        .map_err(|e| format!("write f32: {e}"))
}

fn write_string<W: Write>(w: &mut W, s: &str) -> Result<(), String> {
    let bytes = s.as_bytes();
    write_u32(w, bytes.len() as u32)?;
    w.write_all(bytes).map_err(|e| format!("write string: {e}"))
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| format!("read u32: {e}"))?;
    Ok(u32::from_le_bytes(b))
}

fn read_f32<R: Read>(r: &mut R) -> Result<f32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| format!("read f32: {e}"))?;
    Ok(f32::from_le_bytes(b))
}

fn read_string(r: &mut Source) -> Result<String, String> {
    let len = read_u32(r)? as usize;
    fits(r, len, 1, "string length")?;
    let mut buf = vec![0; len];
    r.read_exact(&mut buf)
        .map_err(|e| format!("read string: {e}"))?;
    String::from_utf8(buf).map_err(|e| format!("utf8 string: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_index_rejects_forged_huge_lengths_without_oom() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("vector_index.bin");

        // Case 1: forged vocab_size = u32::MAX in a 16-byte file.
        let mut forged_vocab = Vec::new();
        forged_vocab.extend_from_slice(&VECTOR_MAGIC.to_le_bytes());
        forged_vocab.extend_from_slice(&VECTOR_VERSION.to_le_bytes());
        forged_vocab.extend_from_slice(&u32::MAX.to_le_bytes());
        forged_vocab.extend_from_slice(&0u32.to_le_bytes());
        std::fs::write(&path, &forged_vocab).unwrap();
        let err = load_index(tmp.path())
            .err()
            .expect("must reject huge vocab");
        assert!(err.contains("vocab_size"), "got: {err}");

        // Case 2: forged string length = u32::MAX in a 20-byte file.
        let mut forged_str = Vec::new();
        forged_str.extend_from_slice(&VECTOR_MAGIC.to_le_bytes());
        forged_str.extend_from_slice(&VECTOR_VERSION.to_le_bytes());
        forged_str.extend_from_slice(&1u32.to_le_bytes());
        forged_str.extend_from_slice(&0u32.to_le_bytes());
        forged_str.extend_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&path, &forged_str).unwrap();
        let err = load_index(tmp.path())
            .err()
            .expect("must reject huge string");
        assert!(err.contains("string length"), "got: {err}");

        // Case 3: forged doc nnz = u32::MAX.
        let mut forged_nnz = Vec::new();
        forged_nnz.extend_from_slice(&VECTOR_MAGIC.to_le_bytes());
        forged_nnz.extend_from_slice(&VECTOR_VERSION.to_le_bytes());
        forged_nnz.extend_from_slice(&0u32.to_le_bytes()); // vocab_size
        forged_nnz.extend_from_slice(&1u32.to_le_bytes()); // doc_count
        for _ in 0..4 {
            forged_nnz.extend_from_slice(&0u32.to_le_bytes()); // 4 empty strings
        }
        forged_nnz.extend_from_slice(&u32::MAX.to_le_bytes()); // nnz
        std::fs::write(&path, &forged_nnz).unwrap();
        let err = load_index(tmp.path()).err().expect("must reject huge nnz");
        assert!(err.contains("doc terms"), "got: {err}");
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

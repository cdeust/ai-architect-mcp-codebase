//! Comparison (b): what a file-exploring agent would read to answer the same questions.

use crate::measure::Measured;
use std::path::Path;

/// Scripted grep/read transcript char count (comparison b). For each question a
/// file-exploring agent would: run grep for the keyword (transcript = matching
/// `path:lineno:line` lines) AND open the files that contain the answer (full
/// contents). We sum both across the 5 questions. This is a SIMULATION of the
/// consumed context, not a live agent — stated honestly in the MANIFEST.
pub(crate) fn simulate_grep_read(repo: &Path, measured: &[Measured]) -> usize {
    let mut total = 0usize;
    let mut read_files: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for m in measured {
        // grep output: every matching line across the fixture, as an agent's
        // `rg keyword` would print `path:lineno:line`.
        total += grep_output_chars(repo, &m.grep_keyword);
        // read: the files the answer lives in (deduped across questions — an
        // agent would not re-read a file it already has in context).
        for f in &m.grep_files {
            read_files.insert(f.clone());
        }
    }
    for rel in &read_files {
        if let Ok(bytes) = std::fs::read_to_string(repo.join(rel)) {
            total += bytes.len();
        }
    }
    total
}

/// Chars of a `rg <keyword>`-style transcript over the fixture.
fn grep_output_chars(repo: &Path, keyword: &str) -> usize {
    let mut chars = 0usize;
    visit_files(repo, &mut |rel, content| {
        for (i, line) in content.lines().enumerate() {
            if line.contains(keyword) {
                chars += format!("{rel}:{}:{line}\n", i + 1).len();
            }
        }
    });
    chars
}

fn visit_files(root: &Path, f: &mut impl FnMut(&str, &str)) {
    fn walk(base: &Path, dir: &Path, f: &mut impl FnMut(&str, &str)) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(base, &path, f);
                } else if let Ok(content) = std::fs::read_to_string(&path) {
                    let rel = path.strip_prefix(base).unwrap_or(&path).to_string_lossy();
                    f(&rel, &content);
                }
            }
        }
    }
    walk(root, root, f);
}

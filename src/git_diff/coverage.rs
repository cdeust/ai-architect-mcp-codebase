// git_diff::coverage — why an answer is a lower bound: the changes of a file that no symbol holds, and what the text of
// the diff leaves out of its hunks (issue #446).

use super::parse::{has_diff_structure, one_sided_entries, FileHunk};
use super::symbols;

/// Why `hunk`'s changes are not fully represented by symbols (issue #446), in
/// this order: part of its diff could not be read; it is binary; the graph has
/// no File at that path (an unsupported language, a file outside the indexed
/// root, a deleted file); it is added or deleted and holds no symbol; or some
/// changed lines or pure removals of a modified or added file lie in no symbol
/// (blank-only ones excepted; a deleted file's lines are exempt).
pub(super) fn coverage_gap(
    hunk: &FileHunk,
    attribution: &symbols::FileAttribution,
) -> Option<String> {
    let path = &hunk.file_path;
    if hunk.malformed {
        return Some(format!(
            "{path}: part of this file's diff could not be read (an unreadable, \
             truncated or overrun hunk, a missing or out-of-place file header, \
             several commits, or sections that disagree on the change type, as \
             a file<->symlink change does); some of its changes may be missing"
        ));
    }
    if hunk.renamed {
        return Some(format!(
            "{path}: renamed or copied with no content hunk; its symbols moved \
             path and are not attributed"
        ));
    }
    if hunk.binary {
        return Some(format!(
            "{path}: binary content; its changes are not attributed to any symbol"
        ));
    }
    if !attribution.file_known {
        return Some(format!(
            "{path}: no indexed File at this path (unsupported language, outside the \
             indexed root, or deleted); its changes are not attributed to any symbol"
        ));
    }
    if (hunk.is_new || hunk.is_deleted) && attribution.candidates.is_empty() {
        return Some(format!("{path}: the file holds no indexed symbol"));
    }
    if attribution.budget_exceeded {
        return Some(format!(
            "{path}: too many (changed line, symbol) pairs to attribute within the \
             work budget; later lines are not attributed"
        ));
    }
    match attribution.unattributed_lines {
        0 => None,
        // A deleted file's hunk (`+0,0`) carries no line of the indexed file.
        _ if hunk.is_deleted => None,
        n => Some(format!(
            "{path}: {n} changed line(s) lie in no indexed symbol (top-level code, \
             imports, a removal between symbols, or a declaration the graph does \
             not index)"
        )),
    }
}

/// What the text of the diff leaves out of its hunks.
pub(super) fn unread_text(diff_text: &str, no_hunk: bool) -> Vec<String> {
    let one_sided = one_sided_entries(diff_text);
    // `diff -r` without `-N` (`Only in`) or with `-q` (`Files … differ`) names
    // a file with no hunk: its symbols are not in the diff.
    if one_sided > 0 {
        return vec![format!(
            "{one_sided} `Only in` or `Files … differ` line(s): a file present on \
             one side only, or whose lines are not shown, is not in the diff \
             (run `diff -ruN`, or `git diff`)"
        )];
    }
    // A non-empty diff with no readable section at all (a colored paste, a
    // reformatted diff) is not an empty change.
    if no_hunk && !diff_text.trim().is_empty() && !has_diff_structure(diff_text) {
        return vec![
            "the diff text holds no readable file section (colored or reformatted \
                 output?); its changes are not attributed"
                .to_string(),
        ];
    }
    Vec::new()
}

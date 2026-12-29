// git_diff::merge — one hunk for each file, whatever the number of sections that name it.

use std::collections::HashMap;

use super::parse::FileHunk;

/// One `FileHunk` per path: a diff that names a path several times (a crafted
/// `diff_text`, or `git diff` for a file<->symlink type change) is attributed
/// once, so it cannot
/// duplicate symbols, skew the risk averages or multiply the output.
pub(super) fn merge_by_path(hunks: Vec<FileHunk>) -> Vec<FileHunk> {
    let mut merged: Vec<FileHunk> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for h in hunks {
        let Some(&i) = index.get(&h.file_path) else {
            index.insert(h.file_path.clone(), merged.len());
            merged.push(h);
            continue;
        };
        let m = &mut merged[i];
        m.changed_lines.extend(h.changed_lines);
        m.added_lines.extend(h.added_lines);
        m.removal_gaps.extend(h.removal_gaps);
        m.nonblank_lines.extend(h.nonblank_lines);
        m.nonblank_gaps.extend(h.nonblank_gaps);
        // Sections that disagree on the change type (one modified, another
        // added or deleted) cannot all be right.
        m.malformed |= h.malformed || m.is_new != h.is_new || m.is_deleted != h.is_deleted;
        m.binary |= h.binary;
        m.renamed |= h.renamed;
        m.is_new |= h.is_new;
        m.is_deleted |= h.is_deleted;
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_diff::parse::parse_unified_diff;

    /// Claude review of PR #482: a path named twice is attributed once.
    #[test]
    fn a_path_named_twice_is_one_file() {
        let section = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1,1 +1,1 @@\n-a\n+b\n";
        let hunks = merge_by_path(parse_unified_diff(&section.repeat(3)).unwrap());
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].added_lines, vec![1, 1, 1]);
    }
}

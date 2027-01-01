use super::*;
use crate::git_diff::merge::merge_by_path;

/// Codex review of PR #482: `@@ -2 +1,0 @@` removes old line 2, which sat
/// before new line 2, not before new line 1.
#[test]
fn a_pure_removal_with_an_empty_new_range_sits_after_its_start() {
    let diff = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n\
                    @@ -2 +1,0 @@\n-    let x = 1;\n";
    let hunks = parse_unified_diff(diff).unwrap();
    assert_eq!(hunks[0].removal_gaps, vec![2]);
    // The history module's coordinates are unchanged.
    assert_eq!(hunks[0].changed_lines, vec![1]);
    let with_context = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n\
                            @@ -1,3 +1,2 @@\n fn f() {\n-    let x = 1;\n }\n";
    assert_eq!(
        parse_unified_diff(with_context).unwrap()[0].removal_gaps,
        vec![2]
    );
}

fn one_file(body: &str) -> FileHunk {
    let diff = format!("diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n{body}");
    parse_unified_diff(&diff).unwrap().remove(0)
}

/// Claude review of PR #482: how `added_lines` and `removal_gaps` record
/// each hunk shape.
#[test]
fn added_lines_and_removal_gaps_per_hunk_shape() {
    // (hunk body, added_lines, removal_gaps)
    let cases: [(&str, &[u64], &[u64]); 10] = [
        // removing a blank line: a gap, marked blank (see below)
        ("@@ -1,3 +1,2 @@\n a\n-\n b\n", &[], &[2]),
        // Codex review of PR #482: a statement replaced by a blank line
        // is still a change at that line
        ("@@ -1,3 +1,3 @@\n f() {\n-    do_work();\n+\n }\n", &[2], &[]),
        // an added `++i;` is the hunk line `+++i;`, not a header
        ("@@ -1,2 +1,3 @@\n a\n+++i;\n b\n", &[2], &[]),
        // a removed `-- note` is the hunk line `--- note`: a removal
        ("@@ -1,3 +1,2 @@\n a\n--- note\n b\n", &[], &[2]),
        // a replacement is not a gap
        ("@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n", &[2], &[]),
        // a run partly replaced: the `+` cancels the gap
        ("@@ -1,4 +1,3 @@\n a\n-b\n-c\n+C\n d\n", &[2], &[]),
        // `-x +y -z`: the second `-` opens a gap after `y`
        ("@@ -1,4 +1,3 @@\n a\n-x\n+y\n-z\n d\n", &[2], &[3]),
        // a gap closed by the next `@@` header (no context line after it)
        ("@@ -1,2 +1,1 @@\n a\n-b\n@@ -9,1 +8,1 @@\n-y\n+Y\n", &[8], &[2]),
        // blank added lines are recorded (and marked blank, see below)
        ("@@ -1,2 +1,4 @@\n a\n+\n+  \n b\n", &[2, 3], &[]),
        // "\ No newline at end of file" is no line of either file
        (
            "@@ -1,3 +1,3 @@\n f() {\n     1\n-}\n\\ No newline at end of file\n+} // x\n\\ No newline at end of file\n",
            &[3],
            &[],
        ),
    ];
    for (body, added, gaps) in cases {
        let hunk = one_file(body);
        assert!(!hunk.malformed, "miscounted fixture {body:?}");
        assert_eq!(hunk.added_lines, added, "{body:?}");
        assert_eq!(hunk.removal_gaps, gaps, "{body:?}");
    }
}

/// Only changes beyond blank lines are marked non-blank, so attribution
/// can skip blank-only ones outside every symbol; a blank line replacing
/// code is not blank-only.
#[test]
fn non_blank_changes_are_marked() {
    let h = one_file("@@ -1,4 +1,4 @@\n a\n+\n-\n b\n-x\n+\n");
    assert_eq!(h.added_lines, vec![2, 4]);
    assert_eq!(h.nonblank_lines, vec![4]);
    assert_eq!(h.removal_gaps, vec![3]);
    assert!(h.nonblank_gaps.is_empty());
}

/// Claude review of PR #482: real `diff -u` headers (no prefix, a tab and
/// a timestamp), the `diff --git` path when no header names the file, and
/// binary sections.
#[test]
fn headers_without_git_prefixes_still_name_the_file() {
    let plain = "--- old.rs\t2026-11-09 10:00:00.000000000 +0100\n\
                     +++ new.rs\t2026-11-09 10:01:00.000000000 +0100\n@@ -1,1 +1,1 @@\n-a\n+b\n";
    assert_eq!(parse_unified_diff(plain).unwrap()[0].file_path, "new.rs");
    let binary = "diff --git a/img.png b/img.png\nindex 1..2 100644\n\
                      Binary files a/img.png and b/img.png differ\n";
    let hunks = parse_unified_diff(binary).unwrap();
    assert_eq!(hunks[0].file_path, "img.png");
    assert!(hunks[0].binary);
    let headless = "@@ -1,1 +1,1 @@\n-a\n+b\n";
    let hunks = parse_unified_diff(headless).unwrap();
    assert!(hunks[0].malformed, "a hunk with no file path is reported");
    // Neither an unreadable headless hunk nor a binary section whose quoted
    // `diff --git` paths cannot be read disappears.
    let unreadable = parse_unified_diff("@@ -5,x +5,1 @@\n-old\n+new\n").unwrap();
    assert!(unreadable[0].malformed);
    let quoted = "diff --git \"a/x\\ty.png\" \"b/x\\ty.png\"\n\
                      Binary files \"a/x\\ty.png\" and \"b/x\\ty.png\" differ\n";
    let hunks = parse_unified_diff(quoted).unwrap();
    assert!(hunks[0].binary && hunks[0].malformed);
}

/// Claude review of PR #482: a hunk ends where its header's counts say,
/// so header-like body lines stay in the file and a `git format-patch`
/// trailer after the last hunk is no removal.
#[test]
fn a_hunk_ends_at_its_counts() {
    let h = one_file("@@ -1,3 +1,3 @@\n a\n--- a/x.rs\n+++ b/evil.rs\n c\n");
    assert_eq!(h.file_path, "m.rs");
    assert_eq!(h.added_lines, vec![2]);
    let h = one_file("@@ -1,2 +1,2 @@\n a\n-b\n+B\n-- \n2.43.0\n");
    assert!(h.removal_gaps.is_empty());
}

/// Claude review of PR #482: parser edge cases that must not yield a
/// silent `no-known-gap`.
#[test]
fn parser_edge_cases_from_review() {
    // An empty `+++ ` path is no `/dev/null`: the section is unreadable,
    // not a deleted file.
    let h = &parse_unified_diff("--- a/m.rs\n+++ \n@@ -1,1 +1,1 @@\n-a\n+b\n").unwrap()[0];
    assert!(h.malformed && !h.is_deleted);
    // A path holding ` b/` (git does not quote spaces).
    let bin = "diff --git a/docs/a b/c.png b/docs/a b/c.png\nBinary files differ\n";
    assert_eq!(
        parse_unified_diff(bin).unwrap()[0].file_path,
        "docs/a b/c.png"
    );
    // A one-byte `diff --git a/x` path must not underflow the split.
    assert!(parse_unified_diff("diff --git a/x\n").unwrap().is_empty());
    // Several commits (`git log -p`) are reported: their line numbers
    // belong to different revisions.
    let log = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1,1 +1,1 @@\n-a\n+b\n\
                   commit 0123456789abcdef0123456789abcdef01234567\n\n    Fix bug\n";
    assert!(parse_unified_diff(log).unwrap()[0].malformed);
    // A hunk past one side's count while the other still owes lines is
    // caught by `take_count`, not by `stray_line`.
    let over = "--- a/m.rs\n+++ b/m.rs\n@@ -1,1 +1,2 @@\n-a\n-b\n+c\n+d\n";
    assert!(parse_unified_diff(over).unwrap()[0].malformed);
    // `git diff -D`: a deleted file with no hunk is unreadable; an empty
    // file deleted (empty-blob pre-image) changes no line.
    let d =
        "diff --git a/src/old.rs b/src/old.rs\ndeleted file mode 100644\nindex 3b18e51..0000000\n";
    let h = &parse_unified_diff(d).unwrap()[0];
    assert!(h.malformed && h.file_path == "src/old.rs");
    let empty = "diff --git a/e.rs b/e.rs\ndeleted file mode 100644\nindex e69de29..0000000\n";
    assert!(parse_unified_diff(empty).unwrap().is_empty());
    // `git log -p --oneline`: a `<sha> <subject>` line after a hunk is a
    // commit boundary.
    let oneline = "3c8718b second\ndiff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n\
                       @@ -10 +10 @@\n-a\n+b\n4b0bcba first\ndiff --git a/m.rs b/m.rs\n\
                       --- a/m.rs\n+++ b/m.rs\n@@ -40 +40 @@\n-c\n+d\n";
    assert!(merge_by_path(parse_unified_diff(oneline).unwrap())[0].malformed);
    // `git log -p` of a commit with no message body: `commit ` alone.
    let bare = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1 +1 @@\n-a\n+b\n\
                    commit 0123456789abcdef0123456789abcdef01234567\nAuthor: A <a@b>\n";
    assert!(parse_unified_diff(bare).unwrap()[0].malformed);
    // What diff tools print between files stays readable: `diff -ru`
    // command lines, `\ No newline`, blank lines, `svn diff` headers.
    let ru = "diff -ru old/a.rs new/a.rs\n--- old/a.rs\t2026-01-01\n+++ new/a.rs\t2026-01-02\n\
                  @@ -1 +1 @@\n-x\n+y\n\\ No newline at end of file\n\n\
                  diff -ru old/b.rs new/b.rs\n--- old/b.rs\t2026-01-01\n+++ new/b.rs\t2026-01-02\n\
                  @@ -1 +1 @@\n-x\n+y\nIndex: c.rs\n=====\n--- c.rs\t(revision 1)\n\
                  +++ c.rs\t(working copy)\n@@ -1 +1 @@\n-x\n+y\n";
    let hs = parse_unified_diff(ru).unwrap();
    assert_eq!(hs.len(), 3);
    assert!(
        hs.iter().all(|h| !h.malformed),
        "{:?}",
        hs.iter().map(|h| &h.file_path).collect::<Vec<_>>()
    );
    // A signed `format-patch` whose last section has no hunk (chmod).
    let chmod = "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n-- \n2.43.0\n";
    assert!(parse_unified_diff(chmod).unwrap().is_empty());
    // A series whose first patch ends with a hunk-less section (chmod):
    // the next `From ` falls in that section's trailer.
    let chmod_end = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1 +1 @@\n-a\n+A\n\
                         diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n-- \n2.43.0\n\n\
                         From 2222 Mon Sep 17 00:00:00 2001\nSubject: [PATCH 2/2] b\n---\n m.rs | 2 +-\n\n\
                         diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -40 +40 @@\n-b\n+B\n";
    let merged = merge_by_path(parse_unified_diff(chmod_end).unwrap());
    assert!(
        merged.iter().any(|h| h.malformed),
        "{:?}",
        merged.iter().map(|h| &h.file_path).collect::<Vec<_>>()
    );
    // The same with `git log -p --oneline`.
    let oneline_chmod = "a1 one\ndiff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1 +1 @@\n-a\n+A\n\
                             diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\nb2 two\n\
                             diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -40 +40 @@\n-b\n+B\n";
    let merged = merge_by_path(parse_unified_diff(oneline_chmod).unwrap());
    assert!(merged.iter().any(|h| h.malformed));
    // The same with a quoted (non-ASCII) path in the hunk-less section.
    let quoted = "a1 one\ndiff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1 +1 @@\n-a\n+A\n\
                      diff --git \"a/caf\\303\\251.sh\" \"b/caf\\303\\251.sh\"\nold mode 100644\n\
                      new mode 100755\nb2 two\ndiff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n\
                      @@ -40 +40 @@\n-b\n+B\n";
    let merged = merge_by_path(parse_unified_diff(quoted).unwrap());
    let flagged: Vec<_> = merged
        .iter()
        .filter(|h| h.malformed)
        .map(|h| h.file_path.as_str())
        .collect();
    assert_eq!(flagged, ["(diff section with no file path)"]);
    // Control: a quoted mode-only section after a hunk stays readable.
    let clean = quoted.replace("b2 two\n", "");
    assert!(merge_by_path(parse_unified_diff(&clean).unwrap())
        .iter()
        .all(|h| !h.malformed));
    // A git diff with several hunk-less sections after a hunk stays readable.
    let modes = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1 +1 @@\n-a\n+A\n\
                     diff --git a/a.sh b/a.sh\nold mode 100644\nnew mode 100755\n\
                     diff --git a/e.rs b/e.rs\nnew file mode 100644\nindex 0000000..e69de29\n\
                     diff --git a/o.rs b/n.rs\nsimilarity index 100%\nrename from o.rs\nrename to n.rs\n\
                     diff --git a/i.png b/i.png\nindex 1..2 100644\nGIT binary patch\nliteral 3\nzcmV\n\nliteral 0\nKcmV+b0RR6000031\n\n";
    let hs = parse_unified_diff(modes).unwrap();
    assert!(
        hs.iter().all(|h| !h.malformed),
        "{:?}",
        hs.iter()
            .map(|h| (&h.file_path, h.malformed))
            .collect::<Vec<_>>()
    );
    // `diff -q` hides a changed file; `diff -rs` notices and
    // `format-patch --base` lines change nothing.
    let brief = "--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-a\n+b\nFiles a/y.rs and b/y.rs differ\n\
                     Files a/z.rs and b/z.rs are identical\nCommon subdirectories: a/d and b/d\n\
                     Only in b: w.rs\n\nbase-commit: 0123abcd\nprerequisite-patch-id: 4567ef\n-- \n2.43.0\n";
    assert!(!parse_unified_diff(brief).unwrap()[0].malformed);
    assert_eq!(one_sided_entries(brief), 2);
    // A normal `git diff` deletion (mode line, index line, hunk) is readable.
    let del = "diff --git a/d.rs b/d.rs\ndeleted file mode 100644\nindex 3b18e51..0000000\n\
                   --- a/d.rs\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n";
    let h = &parse_unified_diff(del).unwrap()[0];
    assert!(h.is_deleted && !h.malformed);
    // `hg diff` and `svn diff` binary notices are binary.
    let hg = "diff -r 0123abcd img.png\nBinary file img.png has changed\n";
    assert!(parse_unified_diff(hg).unwrap()[0].binary);
    let svn = "Index: img.png\n=====\nCannot display: file marked as a binary type.\n";
    assert!(parse_unified_diff(svn).unwrap()[0].binary);
    // A default `git format-patch --stdout` series: each patch ends with
    // the `-- ` signature, and the next `From ` line falls in it.
    let series = "From 1111 Mon Sep 17 00:00:00 2001\nSubject: [PATCH 1/2] a\n---\n\
                      diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1,1 +1,1 @@\n-a\n+A\n\
                      -- \n2.43.0\n\nFrom 2222 Mon Sep 17 00:00:00 2001\nSubject: [PATCH 2/2] b\n---\n\
                      diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -40,1 +40,1 @@\n-b\n+B\n";
    let merged = merge_by_path(parse_unified_diff(series).unwrap());
    assert!(merged[0].malformed);
    // One signed patch alone stays readable.
    let one = series.split("\nFrom 2222").next().unwrap();
    assert!(!parse_unified_diff(one).unwrap()[0].malformed);
    // File headers with no hunk: the `@@` lines were cut off.
    let cut = "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n";
    assert!(parse_unified_diff(cut).unwrap()[0].malformed);
    // A file header after a hunk with no `+++` before it.
    let late = "diff --git a/real.rs b/real.rs\n--- a/real.rs\n@@ -10,1 +10,1 @@\n-a\n+b\n+++ b/other.rs\n";
    let h = &parse_unified_diff(late).unwrap()[0];
    assert!(h.malformed);
    assert_eq!(h.file_path, "real.rs");
    // A pasted pure rename is kept and reported, not dropped.
    let rename = "diff --git a/old.rs b/new.rs\nsimilarity index 100%\n\
                      rename from old.rs\nrename to new.rs\n";
    let h = &parse_unified_diff(rename).unwrap()[0];
    assert!(h.renamed && h.file_path == "new.rs");
    // `--word-diff` output: a hunk with no `+`/`-` line.
    let word =
        "diff --git a/m.rs b/m.rs\n--- a/m.rs\n+++ b/m.rs\n@@ -1,1 +1,1 @@\n    [-a-]{+b+}\n";
    assert!(parse_unified_diff(word).unwrap()[0].malformed);
    // A header one line too long swallows the next file of a plain diff.
    let swallow = "--- a/x.rs\n+++ b/x.rs\n@@ -1,3 +1,3 @@\n fn a() {\n-    1\n+    2\n\
                       --- a/y.rs\n+++ b/y.rs\n@@ -10,1 +10,1 @@\n-old\n+new\n";
    assert!(parse_unified_diff(swallow).unwrap()[0].malformed);
    // A file<->symlink type change: a deleted then a new section of one path.
    let typechange = "diff --git a/l b/l\n--- a/l\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n\
                          diff --git a/l b/l\n--- /dev/null\n+++ b/l\n@@ -0,0 +1 @@\n+y\n";
    let merged = merge_by_path(parse_unified_diff(typechange).unwrap());
    assert!(merged[0].malformed);
    // A malformed first hunk does not hide the next file of a plain diff.
    let plain = "--- a/x.rs\n+++ b/x.rs\n@@ -1,x +1 @@\n-a\n+A\n\
                     --- a/y.rs\n+++ b/y.rs\n@@ -1,1 +1,1 @@\n-b\n+B\n";
    let paths: Vec<String> = parse_unified_diff(plain)
        .unwrap()
        .into_iter()
        .map(|h| h.file_path)
        .collect();
    assert_eq!(paths, vec!["x.rs", "y.rs"]);
    // A hunk-less section (mode change, empty new file) adds no file.
    let chmod = "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
    assert!(parse_unified_diff(chmod).unwrap().is_empty());
}

/// Claude review of PR #482: a hunk that cannot be read is flagged, not
/// dropped silently; the format-patch signature is not.
#[test]
fn unreadable_hunks_are_flagged() {
    for body in [
        "@@ -5,x +5,1 @@\n-old\n+new\n",
        "@@ -1 +1 @@\n-a\n+A\n+B\n",
        "@@@ -1,2 -1,2 +1,3 @@@\n  a\n++b\n",
        // truncated: the header owes 4 new lines, the input ends first
        "@@ -10,3 +10,4 @@\n x\n",
        // a `+` line before any `@@`, after the file header
        "+fn evil() {}\n",
        // a second `+++` would rename the file
        "@@ -1,1 +1,1 @@\n-a\n+b\n+++ b/other.rs\n",
    ] {
        assert!(one_file(body).malformed, "{body:?}");
    }
    let signed = one_file("@@ -1,1 +1,1 @@\n-a\n+A\n-- \n2.43.0\n");
    assert!(!signed.malformed);
    // The second `+++` does not rename the file.
    assert_eq!(
        one_file("@@ -1,1 +1,1 @@\n-a\n+b\n+++ b/other.rs\n").file_path,
        "m.rs"
    );
}

/// Plain `diff -u` output has no `diff --git` lines: each `---` header
/// after a file's `+++` starts the next file.
#[test]
fn plain_unified_diffs_split_at_each_file_header() {
    let diff = "--- a/x.rs\n+++ b/x.rs\n@@ -1,1 +1,1 @@\n-a\n+A\n\
                    --- a/y.rs\n+++ b/y.rs\n@@ -1,1 +1,1 @@\n-b\n+B\n";
    let hunks = parse_unified_diff(diff).unwrap();
    let paths: Vec<&str> = hunks.iter().map(|h| h.file_path.as_str()).collect();
    assert_eq!(paths, vec!["x.rs", "y.rs"]);
}

#[test]
fn a_removal_on_the_last_line_closes_before_the_next_file() {
    let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,1 @@\n a\n-b\n\
                    diff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1,1 +1,1 @@\n-x\n+y\n";
    let hunks = parse_unified_diff(diff).unwrap();
    assert_eq!(hunks[0].removal_gaps, vec![2]);
    assert!(hunks[1].removal_gaps.is_empty());
}

#[test]
fn test_parse_unified_diff_single_file() {
    let diff = "\
diff --git a/src/main.rs b/src/main.rs
--- a/src/main.rs
+++ b/src/main.rs
@@ -10,2 +10,3 @@ fn main() {
     let x = 1;
+    let y = 2;
     let z = 3;
";
    let hunks = parse_unified_diff(diff).unwrap();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].file_path, "src/main.rs");
    assert!(!hunks[0].changed_lines.is_empty());
    assert!(!hunks[0].is_new);
    assert!(!hunks[0].is_deleted);
}

#[test]
fn test_parse_unified_diff_new_file() {
    let diff = "\
diff --git a/src/new.rs b/src/new.rs
--- /dev/null
+++ b/src/new.rs
@@ -0,0 +1,3 @@
+fn hello() {
+    println!(\"hello\");
+}
";
    let hunks = parse_unified_diff(diff).unwrap();
    assert_eq!(hunks.len(), 1);
    assert!(!hunks[0].malformed);
    assert_eq!(hunks[0].file_path, "src/new.rs");
    assert!(hunks[0].is_new);
}

#[test]
fn test_parse_unified_diff_deleted_file() {
    let diff = "\
diff --git a/src/old.rs b/src/old.rs
--- a/src/old.rs
+++ /dev/null
@@ -1,3 +0,0 @@
-fn old() {
-    // gone
-}
";
    let hunks = parse_unified_diff(diff).unwrap();
    assert_eq!(hunks.len(), 1);
    assert!(hunks[0].is_deleted);
}

#[test]
fn test_parse_unified_diff_multiple_files() {
    let diff = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,1 +1,2 @@
 fn a() {}
+fn a2() {}
diff --git a/src/b.rs b/src/b.rs
--- a/src/b.rs
+++ b/src/b.rs
@@ -5,1 +5,2 @@
 fn b() {}
+fn b2() {}
";
    let hunks = parse_unified_diff(diff).unwrap();
    assert_eq!(hunks.len(), 2);
    assert_eq!(hunks[0].file_path, "src/a.rs");
    assert_eq!(hunks[1].file_path, "src/b.rs");
}

#[test]
fn test_diff_too_large_overflow_guard() {
    // source: M3 fix — parse_unified_diff must return diff_too_large
    // rather than overflowing current_line: a normal diff still parses,
    // and a hunk header at the cap is rejected (below).
    let diff = "\
diff --git a/x b/x
--- a/x
+++ b/x
@@ -1 +1,2 @@
 keep
+add
";
    let hunks = parse_unified_diff(diff).expect("small diff must parse");
    assert_eq!(hunks.len(), 1);
    // A header at the cap is rejected instead of overflowing later.
    let huge = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +9223372036854775807 @@\n+a\n";
    let err = parse_unified_diff(huge).err().expect("header past the cap");
    assert!(err.starts_with("diff_too_large"), "{err}");
}

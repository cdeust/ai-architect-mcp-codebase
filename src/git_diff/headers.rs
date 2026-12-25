// git_diff::headers — the lines of a unified diff that say where a change is: `@@`, `---`, `+++`
// and `diff --git`.

/// The four numbers of `@@ -old_start[,old_count] +new_start[,new_count] @@`.
pub(super) struct HunkHeader {
    pub(super) old_count: u64,
    pub(super) new_start: u64,
    pub(super) new_count: u64,
}

impl HunkHeader {
    pub(super) fn parse(line: &str) -> Option<Self> {
        let mut ranges = line.strip_prefix("@@ ")?.split(' ');
        let old = ranges.next()?.strip_prefix('-')?;
        let new = ranges.next()?.strip_prefix('+')?;
        let (_, old_count) = range(old)?;
        let (new_start, new_count) = range(new)?;
        Some(HunkHeader {
            old_count,
            new_start,
            new_count,
        })
    }
}

/// `start[,count]`, with a missing count meaning 1.
fn range(text: &str) -> Option<(u64, u64)> {
    match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

/// The new-file start of a hunk header, or `None` when it is malformed.
#[cfg(test)]
fn parse_hunk_header(line: &str) -> Option<u64> {
    HunkHeader::parse(line).map(|h| h.new_start)
}

/// What a `---`/`+++` header names.
pub(super) enum HeaderPath {
    /// `/dev/null`: no file on that side.
    DevNull,
    /// Nothing usable: the section cannot be attributed.
    Empty,
    Path(String),
}

/// The path of a `---`/`+++` header: cut at the tab that `diff -u` puts
/// before its timestamp, `prefix` (`a/` or `b/`) removed when present.
pub(super) fn header_path(text: &str, prefix: &str) -> HeaderPath {
    let path = text.split('\t').next().unwrap_or(text).trim_end();
    match path {
        "/dev/null" => HeaderPath::DevNull,
        "" => HeaderPath::Empty,
        _ => HeaderPath::Path(path.strip_prefix(prefix).unwrap_or(path).to_string()),
    }
}

/// The `b/` path of `diff --git a/X b/Y`. Git does not quote spaces, so a
/// path holding ` b/` is ambiguous; when both halves are the same path (no
/// rename), the midpoint split is exact.
pub(super) fn git_header_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("diff --git a/")?;
    if rest.len() >= 3 && rest.len() % 2 == 1 {
        let half = (rest.len() - 3) / 2;
        if rest.get(half..half + 3) == Some(" b/") && rest.get(..half) == rest.get(half + 3..) {
            return Some(rest[half + 3..].to_string());
        }
    }
    let (_, new) = rest.rsplit_once(" b/")?;
    Some(new.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hunk_header() {
        assert_eq!(parse_hunk_header("@@ -10,5 +20,7 @@ fn foo"), Some(20));
        assert_eq!(parse_hunk_header("@@ -1 +1,3 @@"), Some(1));
        assert_eq!(parse_hunk_header("@@ -0,0 +1 @@"), Some(1));
    }
}

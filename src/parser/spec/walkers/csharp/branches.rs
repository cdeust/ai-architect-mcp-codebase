//! The branches of `#if` that the grammar does not read (ADR-0069). tree-sitter-c-sharp 0.25.2 reads the first branch of
//! a conditional group and puts every `#elif` and `#else` in one opaque node, without an error: what they declare and
//! call would be missing in silence. Each of the other branches is read again from a text of the same length, in which
//! it alone is kept, so that each node keeps the position the file gives it.

use std::ops::Range;

/// What a preprocessor line does to the group it stands in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Directive {
    If,
    Else,
    EndIf,
}

/// One line of the file, and its directive.
struct Line {
    bytes: Range<usize>,
    directive: Option<Directive>,
    /// The branch the line stands in: an index of [`Groups::branches`].
    branch: Option<usize>,
}

/// One branch of a conditional group.
struct Branch {
    group: usize,
    /// The branch that holds the group.
    outer: Option<usize>,
    is_read: bool,
}

/// The conditional groups of a file, in the order of their `#if`, so that a group comes after the one that holds it.
#[derive(Default)]
struct Groups {
    /// The branches of each group.
    members: Vec<Vec<usize>>,
    branches: Vec<Branch>,
}

/// The most texts read for one file besides the file itself. A chain of more branches is generated code, and each
/// reading costs a parse.
// source: ADR-0069, a bound on the work for one file; the branches past it are said unread.
const MOST_READINGS: usize = 16;

/// What there is to read besides the file itself.
#[derive(Default)]
pub(super) struct Readings {
    pub(super) texts: Vec<String>,
    /// The lines (1-based, inclusive) of the branches past [`MOST_READINGS`].
    pub(super) unread: Vec<(u32, u32)>,
}

/// The texts that together hold each branch of `source` that the grammar does not read, each branch with the ones that
/// hold it. Empty for a file without `#elif` and `#else`.
pub(super) fn other_readings(source: &str) -> Readings {
    if !source.contains('#') {
        return Readings::default();
    }
    let (lines, mut groups) = grouped(source);
    let mut found = Readings::default();
    // The file itself: the first branch of each group.
    groups.take(|members, _| members.first().copied());
    while groups.branches.iter().any(|it| !it.is_read) && found.texts.len() < MOST_READINGS {
        let kept = groups.take(|members, pending| {
            let first = members.iter().find(|it| pending[**it]);
            first.or(members.last()).copied()
        });
        found.texts.push(reading(source, &lines, &kept));
    }
    for (at, line) in lines.iter().enumerate() {
        if line.branch.is_some_and(|it| !groups.branches[it].is_read) {
            let number = u32::try_from(at + 1).unwrap_or(u32::MAX);
            match found.unread.last_mut() {
                Some(last) if last.1 + 1 == number => last.1 = number,
                _ => found.unread.push((number, number)),
            }
        }
    }
    found
}

/// `source` with the lines of the branches that are not `kept`, and each directive, blanked.
fn reading(source: &str, lines: &[Line], kept: &[bool]) -> String {
    let mut text = String::with_capacity(source.len());
    for line in lines {
        let written = &source[line.bytes.clone()];
        if line.directive.is_none() && line.branch.is_none_or(|it| kept[it]) {
            text.push_str(written);
            continue;
        }
        let blanked = written.bytes().map(|byte| match byte {
            b'\n' | b'\r' => char::from(byte),
            _ => ' ',
        });
        text.extend(blanked);
    }
    text
}

impl Groups {
    /// Chooses one branch of each group with `choose(branches of the group, what is still to read)`, marks as read the
    /// ones that every branch around them lets through, and says which they are.
    fn take(&mut self, choose: impl Fn(&[usize], &[bool]) -> Option<usize>) -> Vec<bool> {
        let mut pending: Vec<bool> = self.branches.iter().map(|it| !it.is_read).collect();
        for at in (0..self.branches.len()).rev() {
            if let (true, Some(outer)) = (pending[at], self.branches[at].outer) {
                pending[outer] = true;
            }
        }
        let mut kept = vec![false; self.branches.len()];
        for members in &self.members {
            let Some(chosen) = choose(members, &pending) else {
                continue;
            };
            kept[chosen] = self.branches[chosen].outer.is_none_or(|it| kept[it]);
            self.branches[chosen].is_read |= kept[chosen];
        }
        kept
    }

    fn open(&mut self, outer: Option<usize>) -> usize {
        self.members.push(Vec::new());
        self.add(self.members.len() - 1, outer)
    }

    fn add(&mut self, group: usize, outer: Option<usize>) -> usize {
        self.branches.push(Branch {
            group,
            outer,
            is_read: false,
        });
        self.members[group].push(self.branches.len() - 1);
        self.branches.len() - 1
    }
}

/// The lines of `source` and its groups. A lone `#else` or `#endif` belongs to none.
fn grouped(source: &str) -> (Vec<Line>, Groups) {
    let (mut lines, mut groups) = (Vec::new(), Groups::default());
    let mut open: Vec<usize> = Vec::new();
    let mut start = 0;
    for text in source.split_inclusive('\n') {
        let bytes = start..start + text.len();
        start = bytes.end;
        let directive = directive_of(text);
        match directive {
            Some(Directive::If) => open.push(groups.open(open.last().copied())),
            Some(Directive::Else) => {
                if let Some(last) = open.last_mut() {
                    let Branch { group, outer, .. } = groups.branches[*last];
                    *last = groups.add(group, outer);
                }
            }
            Some(Directive::EndIf) => {
                open.pop();
            }
            None => {}
        }
        lines.push(Line {
            bytes,
            directive,
            branch: open.last().copied(),
        });
    }
    (lines, groups)
}

/// `# if X`, `#else`: a `#` that begins the line, then the word.
fn directive_of(line: &str) -> Option<Directive> {
    let rest = line.trim_start().strip_prefix('#')?.trim_start();
    let end = rest.find(|c: char| !c.is_ascii_alphabetic());
    match &rest[..end.unwrap_or(rest.len())] {
        "if" => Some(Directive::If),
        "elif" | "else" => Some(Directive::Else),
        "endif" => Some(Directive::EndIf),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{other_readings, MOST_READINGS};

    fn kept(source: &str) -> Vec<Vec<String>> {
        let readings = other_readings(source).texts;
        let words = |text: &String| {
            assert_eq!(text.len(), source.len(), "positions must not move");
            text.split_whitespace().map(ToString::to_string).collect()
        };
        readings.iter().map(words).collect()
    }

    #[test]
    fn a_file_without_another_branch_is_read_once() {
        assert!(kept("class A { }\n#if X\nint a;\n#endif\n").is_empty());
        assert!(kept("#region else\n#endregion\n").is_empty());
    }

    #[test]
    fn each_branch_is_kept_once_with_the_text_around_it() {
        let source = "a\n#if X\nb\n#elif Y\nc\n#else\nd\n#endif\ne\n";
        assert_eq!(kept(source), [vec!["a", "c", "e"], vec!["a", "d", "e"]]);
    }

    #[test]
    fn a_group_with_fewer_branches_keeps_its_last_one() {
        let source = "#if X\na\n#else\nb\n#endif\n#if Y\nc\n#elif Z\nd\n#else\ne\n#endif\n#if W\nf\n#endif\n";
        assert_eq!(kept(source), [vec!["b", "d", "f"], vec!["b", "e", "f"]]);
    }

    #[test]
    fn a_nested_branch_is_read_with_the_one_that_holds_it() {
        let source = "#if X\n#if Y\na\n#else\nb\n#endif\n#else\nc\n#  if Z\nd\n#  else\né\n#  endif\n#endif\n";
        assert_eq!(kept(source), [vec!["b"], vec!["c", "d"], vec!["c", "é"]]);
    }

    #[test]
    fn a_chain_past_the_limit_is_said_to_be_unread() {
        let branches = MOST_READINGS + 3;
        let chain: String = (0..branches)
            .map(|it| format!("#elif X{it}\nb{it}\n"))
            .collect();
        let found = other_readings(&format!("#if X\na\n{chain}#endif\n"));
        assert_eq!(found.texts.len(), MOST_READINGS);
        let first = u32::try_from(3 + 2 * MOST_READINGS).expect("a line");
        assert_eq!(found.unread, [(first, first + 5)]);
    }

    #[test]
    fn an_unclosed_group_and_a_lone_end_are_no_panic() {
        assert_eq!(kept("#endif\n#else\n#if A\na\n#else\nb"), [vec!["b"]]);
    }
}

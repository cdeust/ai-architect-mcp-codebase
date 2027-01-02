//! Which modules a line of a script of Gradle speaks of: the block around it says so.
//! source: docs.gradle.org, "Multi-Project Build Basics" and the API of `Project`: `allprojects` configures the project and
//! each below it, `subprojects` those alone, `configure(..)` and `project(path, ..)` the ones that they are given.
use super::gradle_release::{end_of_quoted, head, ALL, BELOW};
use serde::{Deserialize, Serialize};

/// The modules for which a dependency is written.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Reach {
    /// That of the script; whether a block of another name also serves a module below is not read.
    #[default]
    Unclear,
    /// That of the script alone.
    Own,
    /// That of the script and those below.
    All,
    /// Those below alone.
    Below,
    /// Some module, or none: the block names others, or stands under a condition.
    Open,
}

/// The heads of blocks that only say when what is in them runs, for the module of the script.
const WHEN: [&str; 4] = [
    "afterEvaluate",
    "project.afterEvaluate",
    "plugins.withId(",
    "pluginManager.withPlugin(",
];
/// How the head of a block starts that chooses modules, or runs under a condition.
const CHOOSES: [&str; 11] = [
    "configure(",
    "project(",
    "rootProject",
    "if(",
    "else",
    "when(",
    "switch(",
    "for(",
    "while(",
    // The end of a list that was not read: `configure([..]) {`.
    ")",
    "]",
];

#[derive(Debug, Clone, Copy)]
struct Block {
    reach: Reach,
    /// Every block around it only says when it runs.
    is_plain: bool,
}

const TOP: Block = Block {
    reach: Reach::Unclear,
    is_plain: true,
};

impl Block {
    fn of(head: &str, around: Block) -> Block {
        let named = head.strip_prefix("project.").unwrap_or(head);
        let named = named
            .strip_prefix("configure(")
            .and_then(|it| it.strip_suffix(')'))
            .filter(|it| [ALL, BELOW].contains(it))
            .unwrap_or(named);
        let of_several = named.starts_with(ALL) || named.starts_with(BELOW);
        let reach = match around.reach {
            Reach::Open => Reach::Open,
            Reach::Unclear if named == ALL => Reach::All,
            Reach::Unclear if named == BELOW => Reach::Below,
            _ if of_several || CHOOSES.iter().any(|it| named.starts_with(it)) => Reach::Open,
            Reach::Unclear if named == "dependencies" && around.is_plain => Reach::Own,
            it => it,
        };
        let is_plain = around.is_plain && WHEN.iter().any(|it| head.starts_with(it));
        Block { reach, is_plain }
    }
}

/// The reach of each place of a script without comments, asked from its start to its end.
pub(super) struct Reaches {
    /// Where each block starts or ends, and the reach from there on.
    changes: std::vec::IntoIter<(usize, Reach)>,
    next: Option<(usize, Reach)>,
    now: Reach,
}

impl Reaches {
    pub(super) fn of(code: &str) -> Self {
        let mut blocks: Vec<Block> = Vec::new();
        let mut changes = Vec::new();
        let (mut at, mut start) = (0, 0);
        while let Some(found) = code[at..].find(['{', '}', ';', '\n', '"', '\'']) {
            at += found;
            let sign = code.as_bytes()[at];
            if matches!(sign, b'"' | b'\'') {
                at += end_of_quoted(&code[at..]);
                continue;
            }
            if sign == b'{' {
                let around = blocks.last().copied().unwrap_or(TOP);
                blocks.push(Block::of(&head(&code[start..at]), around));
            } else if sign == b'}' {
                blocks.pop();
            }
            at += 1;
            start = at;
            if matches!(sign, b'{' | b'}') {
                changes.push((at, blocks.last().unwrap_or(&TOP).reach));
            }
        }
        let mut changes = changes.into_iter();
        Reaches {
            next: changes.next(),
            changes,
            now: TOP.reach,
        }
    }

    /// That of the place `at`, which is never before the one asked for earlier.
    pub(super) fn at(&mut self, at: usize) -> Reach {
        while let Some((_, reach)) = self.next.filter(|it| it.0 <= at) {
            self.now = reach;
            self.next = self.changes.next();
        }
        self.now
    }
}

//! Copies of the same shape of code in the files of a change.
//!
//! A node of a syntax tree has the digest of its kind and of its children's
//! digests, so that two pieces of code with the same shape have the same one.
//! Which nodes count, whether two spans meet, whether one lies in another and
//! what becomes of a group are read from `src/decisions/cloned.tsv`.
//!
//! The spans of one shape are read in the order of the source, and each is
//! compared with the last one kept: `rattle/cloned` proves that those kept have
//! no code in common (`kept_are_apart`). The groups are read from the largest
//! shape to the smallest. The nodes of a tree lie in each other or apart, so the
//! spans that hold a group's code are kept apart too, and only the nearest one
//! before a span can hold it (`only_the_nearest_can_have_it`). The time is that
//! of the sorts.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};
use tree_sitter::Node;

use crate::decisions::cloned::{
    Candidacy, Copies, Ends, Limits, Meeting, Nesting, Node as Shape, Report,
};
use crate::decisions::{over_limit, select, Selection};

use super::ast_kinds::{is_clone_candidate_kind, is_comment_kind, normalized_kind};
use super::schema::{CloneGroup, CloneOccurrence};
use super::touched::ParsedFile;

type Fingerprint = [u8; 32];

/// A piece of code: its file, by its place in the list of files, and its bytes.
/// The order is that of the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Span {
    file: usize,
    start: usize,
    end: usize,
    start_line: u32,
    end_line: u32,
}

/// The pieces of code with one shape, and the number of its nodes.
struct Copied {
    fingerprint: Fingerprint,
    node_count: usize,
    spans: Vec<Span>,
}

/// Reports the largest shapes of at least `min_nodes` named nodes that the files
/// have more than once.
pub(super) fn detect_structural_clones(
    files: &[ParsedFile],
    min_nodes: usize,
) -> Result<Selection<CloneGroup>, String> {
    let mut shapes = Shapes {
        min_nodes,
        found: BTreeMap::new(),
    };
    for (file, parsed) in files.iter().enumerate() {
        shapes.read(parsed.tree.root_node(), file)?;
    }
    let mut ranked = Vec::with_capacity(shapes.found.len());
    for (fingerprint, (node_count, spans)) in shapes.found {
        ranked.push(Copied {
            fingerprint,
            node_count,
            spans: keep_apart(spans)?,
        });
    }
    ranked.sort_by(|a, b| (b.node_count, a.fingerprint).cmp(&(a.node_count, b.fingerprint)));
    let mut reported = Reported::default();
    let mut judged = Vec::with_capacity(ranked.len());
    for copied in ranked {
        judged.push((reported.judge(&copied.spans)?, copied));
    }
    let groups = select(0, judged, |(report, _)| Ok(*report == Report::Reported))?;
    Ok(Selection {
        rows: groups
            .rows
            .into_iter()
            .map(|(_, copied)| copied.into_group(files))
            .collect(),
        is_over_limit: groups.is_over_limit,
    })
}

/// The shapes of the files read so far.
struct Shapes {
    min_nodes: usize,
    found: BTreeMap<Fingerprint, (usize, Vec<Span>)>,
}

impl Shapes {
    /// The digest and the number of named nodes of `node`. It calls itself no
    /// deeper than `MAX_TREE_DEPTH`, which the parser checks.
    fn read(&mut self, node: Node<'_>, file: usize) -> Result<(Fingerprint, usize), String> {
        let mut hasher = Sha256::new();
        hasher.update(normalized_kind(node.kind()).as_bytes());
        hasher.update(b":");
        let mut count = 1usize;
        for child in node.named_children(&mut node.walk()) {
            if is_comment_kind(child.kind()) {
                continue;
            }
            let (fingerprint, below) = self.read(child, file)?;
            hasher.update(fingerprint);
            count = count.saturating_add(below);
        }
        let fingerprint: Fingerprint = hasher.finalize().into();
        let shape = Shape {
            large_enough: count >= self.min_nodes,
            whole_kind: is_clone_candidate_kind(node.kind()),
        };
        if shape.decide()? == Candidacy::Compared {
            let (_, spans) = self
                .found
                .entry(fingerprint)
                .or_insert_with(|| (count, Vec::new()));
            spans.push(Span {
                file,
                start: node.start_byte(),
                end: node.end_byte(),
                start_line: node.start_position().row as u32 + 1,
                end_line: node.end_position().row as u32 + 1,
            });
        }
        Ok((fingerprint, count))
    }
}

/// Leaves out each span that has code in common with one kept before it.
fn keep_apart(mut spans: Vec<Span>) -> Result<Vec<Span>, String> {
    spans.sort_unstable();
    let mut kept: Vec<Span> = Vec::new();
    for span in spans {
        let meets_last = match kept.last() {
            Some(last) => last.meets(&span)?,
            None => false,
        };
        if !meets_last {
            kept.push(span);
        }
    }
    Ok(kept)
}

impl Span {
    fn meets(&self, next: &Self) -> Result<bool, String> {
        let ends = Ends {
            same_file: self.file == next.file,
            first_begins_before_end: self.start < next.end,
            second_begins_before_end: next.start < self.end,
        };
        Ok(ends.decide()? == Meeting::Shared)
    }

    fn is_in(&self, other: &Self) -> Result<bool, String> {
        let limits = Limits {
            same_file: self.file == other.file,
            begins_too_early: self.start < other.start,
            ends_too_late: self.end > other.end,
        };
        Ok(limits.decide()? == Nesting::Inside)
    }
}

/// The code of the groups that are reported so far: the spans that no other of
/// them holds, by the file and the byte where each begins.
#[derive(Default)]
struct Reported {
    spans: BTreeMap<(usize, usize), Span>,
}

impl Reported {
    /// What becomes of a group whose copies are `spans`.
    fn judge(&mut self, spans: &[Span]) -> Result<Report, String> {
        let mut outside = Vec::new();
        let mut is_outside = Vec::with_capacity(spans.len());
        for &span in spans {
            let is_held = self.holds(&span)?;
            is_outside.push(!is_held);
            if !is_held {
                outside.push(span);
            }
        }
        let copies = Copies {
            several: spans.len() > 1,
            some_outside: over_limit(0, &is_outside),
        };
        let report = copies.decide()?;
        if report == Report::Reported {
            self.spans
                .extend(outside.into_iter().map(|it| ((it.file, it.start), it)));
        }
        Ok(report)
    }

    fn holds(&self, span: &Span) -> Result<bool, String> {
        let nearest = self.spans.range(..=(span.file, span.start)).next_back();
        match nearest {
            Some((_, other)) => span.is_in(other),
            None => Ok(false),
        }
    }
}

impl Copied {
    fn into_group(self, files: &[ParsedFile]) -> CloneGroup {
        let mut occurrences: Vec<CloneOccurrence> = self
            .spans
            .into_iter()
            .map(|span| CloneOccurrence {
                file: files[span.file].path.clone(),
                start_line: span.start_line,
                end_line: span.end_line,
            })
            .collect();
        occurrences.sort_by(|a, b| {
            (&a.file, a.start_line, a.end_line).cmp(&(&b.file, b.start_line, b.end_line))
        });
        CloneGroup {
            fingerprint: super::hex_lower(&self.fingerprint[..8]),
            node_count: self.node_count,
            occurrences,
        }
    }
}

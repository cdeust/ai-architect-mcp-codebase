//! The measures of one function, taken from its syntax tree in any of the 11
//! supported languages.
//!
//! Uses `parser::grammar_for`, `parser::parse_with_timeout`, `MAX_PARSE_BYTES`,
//! and `MAX_TREE_DEPTH` so untrusted source files obey the exact same resource
//! bounds as the indexer.
//!
//! What a node adds, which nodes belong to the function and when a function is
//! over its thresholds are read from `src/decisions/complexity.tsv`. The sums
//! over the nodes are the proved text of `decisions::complexity::measures`. What
//! is read here is the node: its kind, from the lists of `ast_kinds`, and its
//! place.

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::{Node, Parser, Tree};

use crate::decisions::complexity::measures::{compare, measure, Counts, Visit};
use crate::decisions::complexity::{Child, Descent, Node as Kind, Size, Step};
use crate::parser::{
    grammar_for, parse_tree_too_deep, parse_with_timeout, Language, MAX_PARSE_BYTES, MAX_TREE_DEPTH,
};

use super::ast_kinds::{
    is_callable_definition, is_flat_branch, is_logical_binary, is_lone_branch, is_nested_callable,
    is_nesting_branch, is_standalone_function_item, is_word,
};
use super::schema::SimplificationThresholds;

/// Parses `source` with the crate's canonical grammar and resource bounds.
pub(super) fn parse_source_tree(
    source: &str,
    file_path: &str,
    lang: Language,
) -> Result<Tree, String> {
    if source.len() as u64 > MAX_PARSE_BYTES {
        return Err(format!(
            "oversized: {} bytes > MAX_PARSE_BYTES {}",
            source.len(),
            MAX_PARSE_BYTES
        ));
    }
    let grammar = grammar_for(lang, file_path)
        .ok_or_else(|| format!("no grammar registered for {lang:?}"))?;
    let mut parser = Parser::new();
    parser
        .set_language(&grammar)
        .map_err(|e| format!("set_language failed for {lang:?}: {e}"))?;
    let tree = parse_with_timeout(&mut parser, source)?;
    if parse_tree_too_deep(tree.root_node(), MAX_TREE_DEPTH) {
        return Err(format!(
            "parse tree exceeds MAX_TREE_DEPTH ({MAX_TREE_DEPTH})"
        ));
    }
    Ok(tree)
}

/// The first and the last line of a function, from 1.
pub(super) type Lines = (u32, u32);

/// Measures cyclomatic complexity, Sonar-style cognitive complexity, maximum
/// control-flow nesting depth, and line count of the function `target`, which
/// is on these lines. Without a node only the lines count.
pub(super) fn measure_symbol_complexity(
    target: Option<Node<'_>>,
    source: &str,
    (start_line, end_line): Lines,
) -> Result<Counts, String> {
    let visits = match target {
        Some(function) => walk(function, source)?,
        None => Vec::new(),
    };
    let lines = end_line.saturating_sub(start_line).saturating_add(1);
    Ok(measure(&visits, lines as usize))
}

/// What is left of a walk: a node with the kind of the one above it, which the
/// function that is measured has not, or the end of the nodes below one.
enum Next<'a> {
    Open(Node<'a>, Option<&'a str>),
    Close(Step),
}

/// What a node is for the measures. A word has no node below it, so it opens no
/// level.
fn kind_of(node: Node<'_>, above: Option<&str>, source: &str) -> Kind {
    let kind = node.kind();
    let above_word = above.filter(|above| is_word(node, above));
    Kind {
        is_function: above.is_none(),
        nesting_branch: above_word.is_none() && is_nesting_branch(kind),
        flat_branch: match above_word {
            Some(above) => is_lone_branch(kind, above),
            None => is_flat_branch(kind),
        },
        logical_operator: is_logical_binary(kind, node, source),
        nested_function: above_word.is_none() && is_nested_callable(kind),
    }
}

/// The nodes that count with `function`, each before the nodes below it, and
/// closed after them. What is left to visit is kept on the heap.
fn walk(function: Node<'_>, source: &str) -> Result<Vec<Visit>, String> {
    let mut visits = Vec::new();
    let mut left = vec![Next::Open(function, None)];
    while let Some(next) = left.pop() {
        let (node, above) = match next {
            Next::Open(node, above) => (node, above),
            Next::Close(step) => {
                visits.push(Visit::Close(step));
                continue;
            }
        };
        let step = kind_of(node, above, source).decide()?;
        visits.push(Visit::Open(step));
        left.push(Next::Close(step));
        let below = left.len();
        for child in node.children(&mut node.walk()) {
            let place = Child {
                below_function: above.is_none(),
                standalone_function: is_standalone_function_item(child.kind()),
            };
            if place.decide()? == Descent::Follow {
                left.push(Next::Open(child, Some(node.kind())));
            }
        }
        left[below..].reverse();
    }
    Ok(visits)
}

/// Whether a function is over a threshold, and the measures that are, sorted by
/// name.
pub(super) fn judge(
    counts: Counts,
    thresholds: &SimplificationThresholds,
) -> Result<(Size, Vec<String>), String> {
    let allowed = Counts {
        cyclomatic: thresholds.max_cyclomatic as usize,
        cognitive: thresholds.max_cognitive as usize,
        nesting: thresholds.max_nesting_depth as usize,
        lines: thresholds.max_function_lines as usize,
    };
    let over = compare(counts, allowed);
    let breached = [
        (
            "cognitive",
            over.cognitive_over,
            counts.cognitive,
            allowed.cognitive,
        ),
        (
            "cyclomatic",
            over.cyclomatic_over,
            counts.cyclomatic,
            allowed.cyclomatic,
        ),
        (
            "function_lines",
            over.lines_over,
            counts.lines,
            allowed.lines,
        ),
        (
            "nesting_depth",
            over.nesting_over,
            counts.nesting,
            allowed.nesting,
        ),
    ]
    .into_iter()
    .filter(|(_, is_over, ..)| *is_over)
    .map(|(name, _, measure, limit)| format!("{name}({measure}>{limit})"))
    .collect();
    Ok((over.decide()?, breached))
}

/// The first and the last line of a node, from 1.
fn lines_of(node: Node<'_>) -> (usize, usize) {
    (node.start_position().row + 1, node.end_position().row + 1)
}

/// The smallest node found so far that holds a function's lines.
#[derive(Clone, Copy, Default)]
struct Smallest<'a> {
    callable: Option<(usize, Node<'a>)>,
    other: Option<(usize, Node<'a>)>,
}

impl<'a> Smallest<'a> {
    fn offer(&mut self, node: Node<'a>) {
        let (first, last) = lines_of(node);
        let height = last - first;
        let kept = match is_callable_definition(node.kind()) {
            true => &mut self.callable,
            false => &mut self.other,
        };
        // Use strict `<` so outermost callable/enclosing node wins on a
        // single-line function where every descendant has the same height.
        if kept.is_none_or(|(smallest, _)| height < smallest) {
            *kept = Some((height, node));
        }
    }
}

/// The node of each of these functions of a file: the smallest definition that
/// holds its lines, or else the smallest node that does. The tree is walked
/// once for all of them.
pub(super) fn find_functions<'a>(
    root: Node<'a>,
    lines: &BTreeSet<Lines>,
) -> BTreeMap<Lines, Node<'a>> {
    let mut smallest: BTreeMap<Lines, Smallest<'a>> = BTreeMap::new();
    let mut stack = vec![(root, lines.iter().copied().collect::<Vec<Lines>>())];
    while let Some((node, mut held)) = stack.pop() {
        let (first, last) = lines_of(node);
        held.retain(|(start, end)| first <= *start as usize && *end as usize <= last);
        if held.is_empty() {
            continue;
        }
        for lines in &held {
            smallest.entry(*lines).or_default().offer(node);
        }
        let below = stack.len();
        for child in node.named_children(&mut node.walk()) {
            let (first, last) = lines_of(child);
            let from = held.partition_point(|(start, _)| (*start as usize) < first);
            let to = held.partition_point(|(start, _)| *start as usize <= last);
            if from < to {
                stack.push((child, held[from..to].to_vec()));
            }
        }
        stack[below..].reverse();
    }
    let nodes = smallest.into_iter();
    nodes
        .filter_map(|(lines, it)| Some((lines, it.callable.or(it.other)?.1)))
        .collect()
}

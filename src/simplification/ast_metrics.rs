//! Deterministic tree-sitter AST complexity metrics and normalized structural
//! clone detection across all 11 supported languages.
//!
//! Uses `parser::grammar_for`, `parser::parse_with_timeout`, `MAX_PARSE_BYTES`,
//! and `MAX_TREE_DEPTH` so untrusted source files obey the exact same resource
//! bounds as the indexer.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};
use tree_sitter::{Node, Parser, Tree};

use crate::parser::{
    grammar_for, parse_tree_too_deep, parse_with_timeout, Language, MAX_PARSE_BYTES, MAX_TREE_DEPTH,
};

use super::schema::{CloneGroup, CloneOccurrence};

/// Structural metrics for one function or method span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionMetrics {
    pub cyclomatic: u32,
    pub cognitive: u32,
    pub max_nesting: u32,
    pub line_count: u32,
}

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

/// Measures cyclomatic complexity, Sonar-style cognitive complexity, maximum
/// control-flow nesting depth, and line count for the AST node spanning
/// 1-based `[start_line, end_line]`.
pub(super) fn measure_symbol_complexity(
    tree: &Tree,
    source: &str,
    start_line: u32,
    end_line: u32,
) -> FunctionMetrics {
    let line_count = end_line.saturating_sub(start_line).saturating_add(1);
    let Some(target) = find_node_for_span(tree.root_node(), start_line, end_line) else {
        return FunctionMetrics {
            cyclomatic: 1,
            cognitive: 0,
            max_nesting: 0,
            line_count,
        };
    };

    let mut cyclomatic: u32 = 1;
    let mut cognitive: u32 = 0;
    let mut max_nesting: u32 = 0;

    // Explicit heap stack: (node, current_nesting_depth, is_root_fn).
    let mut stack = vec![(target, 0u32, true)];
    while let Some((node, nesting, is_root)) = stack.pop() {
        let kind = node.kind();
        let next_nesting = if is_root {
            0
        } else if is_nesting_branch(kind) {
            cyclomatic = cyclomatic.saturating_add(1);
            cognitive = cognitive.saturating_add(1 + nesting);
            let child_depth = nesting.saturating_add(1);
            if child_depth > max_nesting {
                max_nesting = child_depth;
            }
            child_depth
        } else if is_flat_branch(kind) || is_logical_binary(kind, node, source) {
            cyclomatic = cyclomatic.saturating_add(1);
            cognitive = cognitive.saturating_add(1);
            nesting
        } else if is_nested_callable(kind) {
            let child_depth = nesting.saturating_add(1);
            if child_depth > max_nesting {
                max_nesting = child_depth;
            }
            child_depth
        } else {
            nesting
        };

        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        for child in children.into_iter().rev() {
            // Do not fold nested standalone function/method definitions into
            // the enclosing function's complexity.
            if !is_root && is_standalone_function_item(child.kind()) {
                continue;
            }
            stack.push((child, next_nesting, false));
        }
    }

    FunctionMetrics {
        cyclomatic,
        cognitive,
        max_nesting,
        line_count,
    }
}

/// Detects maximal structural AST clones across `parsed_files` (pairs of
/// `(rel_path, tree)`) whose normalized subtree contains at least `min_nodes`
/// named AST nodes and appears at least twice at non-overlapping spans.
pub(super) fn detect_structural_clones(
    parsed_files: &[(String, Tree)],
    min_nodes: usize,
) -> Vec<CloneGroup> {
    let min_nodes = min_nodes.max(10);
    // hash -> (node_count, Vec<(file_idx, start_byte, end_byte, start_line, end_line)>)
    let mut buckets: BTreeMap<[u8; 32], (usize, Vec<CandidateSpan>)> = BTreeMap::new();

    for (file_idx, (file, tree)) in parsed_files.iter().enumerate() {
        let _ = collect_subtree_hashes(tree.root_node(), file_idx, file, min_nodes, &mut buckets);
    }

    // Keep only fingerprints with >= 2 non-overlapping occurrences, sorted
    // largest subtree first so we can suppress strictly nested sub-clones.
    let mut ranked: Vec<([u8; 32], usize, Vec<CandidateSpan>)> = buckets
        .into_iter()
        .filter_map(|(hash, (count, mut spans))| {
            spans.sort_by(|a, b| {
                a.file_idx
                    .cmp(&b.file_idx)
                    .then(a.start_byte.cmp(&b.start_byte))
                    .then(a.end_byte.cmp(&b.end_byte))
            });
            let non_overlapping = dedup_overlapping(spans);
            if non_overlapping.len() >= 2 {
                Some((hash, count, non_overlapping))
            } else {
                None
            }
        })
        .collect();

    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let mut claimed: Vec<CandidateSpan> = Vec::new();
    let mut groups: Vec<CloneGroup> = Vec::new();

    for (hash, node_count, spans) in ranked {
        // Suppress a smaller clone if every one of its occurrences sits inside
        // an already-reported larger clone span.
        let all_subsumed = spans.iter().all(|s| {
            claimed.iter().any(|c| {
                c.file_idx == s.file_idx && c.start_byte <= s.start_byte && c.end_byte >= s.end_byte
            })
        });
        if all_subsumed {
            continue;
        }
        claimed.extend(spans.iter().cloned());
        let mut occurrences: Vec<CloneOccurrence> = spans
            .into_iter()
            .map(|s| CloneOccurrence {
                file: s.file,
                start_line: s.start_line,
                end_line: s.end_line,
            })
            .collect();
        occurrences.sort_by(|a, b| {
            a.file
                .cmp(&b.file)
                .then(a.start_line.cmp(&b.start_line))
                .then(a.end_line.cmp(&b.end_line))
        });
        groups.push(CloneGroup {
            fingerprint: short_hex(&hash),
            node_count,
            occurrences,
        });
    }

    groups
}

#[derive(Clone)]
struct CandidateSpan {
    file_idx: usize,
    file: String,
    start_byte: usize,
    end_byte: usize,
    start_line: u32,
    end_line: u32,
}

fn dedup_overlapping(spans: Vec<CandidateSpan>) -> Vec<CandidateSpan> {
    let mut out: Vec<CandidateSpan> = Vec::new();
    for span in spans {
        let overlaps = out.iter().any(|prev| {
            prev.file_idx == span.file_idx
                && prev.start_byte < span.end_byte
                && span.start_byte < prev.end_byte
        });
        if !overlaps {
            out.push(span);
        }
    }
    out
}

/// Bottom-up normalized Merkle hash of named AST subtrees (explicit recursion
/// bounded by `MAX_TREE_DEPTH = 512`, verified before entry).
fn collect_subtree_hashes(
    node: Node,
    file_idx: usize,
    file: &str,
    min_nodes: usize,
    buckets: &mut BTreeMap<[u8; 32], (usize, Vec<CandidateSpan>)>,
) -> ([u8; 32], usize) {
    let kind = normalized_kind(node.kind());
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    hasher.update(b":");

    let mut count = 1usize;
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if is_comment_kind(child.kind()) {
            continue;
        }
        let (child_hash, child_count) =
            collect_subtree_hashes(child, file_idx, file, min_nodes, buckets);
        hasher.update(child_hash);
        count = count.saturating_add(child_count);
    }

    let hash: [u8; 32] = hasher.finalize().into();
    if count >= min_nodes && is_clone_candidate_kind(node.kind()) {
        let start_line = node.start_position().row as u32 + 1;
        let end_line = node.end_position().row as u32 + 1;
        let entry = buckets.entry(hash).or_insert_with(|| (count, Vec::new()));
        entry.1.push(CandidateSpan {
            file_idx,
            file: file.to_string(),
            start_byte: node.start_byte(),
            end_byte: node.end_byte(),
            start_line,
            end_line,
        });
    }
    (hash, count)
}

fn find_node_for_span<'a>(root: Node<'a>, start_line: u32, end_line: u32) -> Option<Node<'a>> {
    let target_start = start_line.saturating_sub(1) as usize;
    let target_end = end_line.saturating_sub(1) as usize;
    let mut best: Option<(usize, Node<'a>)> = None;
    let mut stack = vec![root];

    while let Some(node) = stack.pop() {
        let ns = node.start_position().row;
        let ne = node.end_position().row;
        if ns > target_start || ne < target_end {
            continue;
        }
        let span = ne.saturating_sub(ns);
        if best.is_none_or(|(best_span, _)| span <= best_span) {
            best = Some((span, node));
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            stack.push(child);
        }
    }
    best.map(|(_, n)| n)
}

fn is_nesting_branch(kind: &str) -> bool {
    matches!(
        kind,
        "if_expression"
            | "if_statement"
            | "for_expression"
            | "for_statement"
            | "for_in_statement"
            | "enhanced_for_statement"
            | "while_expression"
            | "while_statement"
            | "do_statement"
            | "loop_expression"
            | "match_expression"
            | "switch_expression"
            | "switch_statement"
            | "try_statement"
            | "catch_clause"
            | "except_clause"
            | "conditional_expression"
            | "ternary_expression"
    )
}

fn is_flat_branch(kind: &str) -> bool {
    matches!(
        kind,
        "else_clause"
            | "elif_clause"
            | "match_arm"
            | "switch_case"
            | "case_statement"
            | "case_clause"
            | "communication_case"
            | "when_entry"
            | "rescue"
    )
}

fn is_logical_binary(kind: &str, node: Node, source: &str) -> bool {
    if !matches!(
        kind,
        "binary_expression" | "boolean_operator" | "logical_expression"
    ) {
        return false;
    }
    if let Some(op) = node.child_by_field_name("operator") {
        let text = source.get(op.byte_range()).unwrap_or("");
        return matches!(text, "&&" | "||" | "and" | "or");
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if !child.is_named() {
            let text = source.get(child.byte_range()).unwrap_or("");
            if matches!(text, "&&" | "||" | "and" | "or") {
                return true;
            }
        }
    }
    false
}

fn is_nested_callable(kind: &str) -> bool {
    matches!(
        kind,
        "closure_expression"
            | "arrow_function"
            | "lambda"
            | "lambda_expression"
            | "function_expression"
    )
}

fn is_standalone_function_item(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "function_definition"
            | "function_declaration"
            | "method_declaration"
            | "method_definition"
    )
}

fn is_comment_kind(kind: &str) -> bool {
    kind.contains("comment")
}

fn is_clone_candidate_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "function_definition"
            | "function_declaration"
            | "method_declaration"
            | "method_definition"
            | "block"
            | "statement_block"
            | "compound_statement"
            | "if_expression"
            | "if_statement"
            | "match_expression"
            | "for_expression"
            | "for_statement"
            | "while_expression"
            | "while_statement"
    )
}

fn normalized_kind(kind: &str) -> &str {
    if kind.contains("identifier") || kind == "field_identifier" || kind == "type_identifier" {
        "ID"
    } else if kind.contains("literal") || kind == "string" || kind == "integer" || kind == "float" {
        "LIT"
    } else {
        kind
    }
}

fn short_hex(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(16);
    for b in &bytes[..8] {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Helper to deduplicate and sort breached metric names cleanly.
pub(super) fn breached_list(
    metrics: FunctionMetrics,
    max_cyclomatic: u32,
    max_cognitive: u32,
    max_nesting_depth: u32,
    max_function_lines: u32,
) -> Vec<String> {
    let mut breached = BTreeSet::new();
    if metrics.cyclomatic > max_cyclomatic {
        breached.insert(format!(
            "cyclomatic({}>{max_cyclomatic})",
            metrics.cyclomatic
        ));
    }
    if metrics.cognitive > max_cognitive {
        breached.insert(format!("cognitive({}>{max_cognitive})", metrics.cognitive));
    }
    if metrics.max_nesting > max_nesting_depth {
        breached.insert(format!(
            "nesting_depth({}>{max_nesting_depth})",
            metrics.max_nesting
        ));
    }
    if metrics.line_count > max_function_lines {
        breached.insert(format!(
            "function_lines({}>{max_function_lines})",
            metrics.line_count
        ));
    }
    breached.into_iter().collect()
}

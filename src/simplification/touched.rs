//! Source-file loading and AST analysis over touched files/symbols.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::graph_store::{cypher_str, GraphStore, NODE_FUNCTION, NODE_METHOD};
use crate::indexer::manifest::read_regular_capped;
use crate::language_provider::extract_file_prefix;
use crate::parser::{Language, MAX_PARSE_BYTES};

use super::ast_metrics;
use super::schema::{CloneGroup, ComplexityFinding, SimplificationThresholds};

pub(super) struct TouchedAstReport {
    pub complexity_findings: Vec<ComplexityFinding>,
    pub clone_groups: Vec<CloneGroup>,
    pub files_skipped: Vec<String>,
}

/// Parses every supported touched file under `codebase_path` (with traversal
/// and size bounds) and measures per-symbol complexity plus structural clones.
pub(super) fn analyze_touched_ast(
    after_store: &GraphStore,
    codebase_path: &Path,
    changed_files: &[String],
    changed_symbols: &[String],
    thresholds: &SimplificationThresholds,
) -> Result<TouchedAstReport, String> {
    let canonical_root = fs::canonicalize(codebase_path).map_err(|e| {
        format!(
            "codebase_path could not be canonicalized ({}): {e}",
            codebase_path.display()
        )
    })?;

    let mut parsed_files: Vec<(String, tree_sitter::Tree)> = Vec::new();
    let mut parsed_sources: BTreeMap<String, String> = BTreeMap::new();
    let mut skipped: Vec<String> = Vec::new();

    for rel in changed_files {
        let Some(ext) = Path::new(rel).extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let Some(lang) = Language::from_extension(ext) else {
            continue;
        };
        let abs = match resolve_regular_under(&canonical_root, rel) {
            ResolveFile::Ok(path) => path,
            ResolveFile::Deleted => continue,
            ResolveFile::Skipped(reason) => {
                skipped.push(format!("{rel}: {reason}"));
                continue;
            }
        };
        let Some((bytes, _meta)) = read_regular_capped(&abs, MAX_PARSE_BYTES) else {
            skipped.push(format!(
                "{rel}: non-regular, unreadable, or exceeds MAX_PARSE_BYTES"
            ));
            continue;
        };
        let Ok(source) = String::from_utf8(bytes) else {
            skipped.push(format!("{rel}: non-UTF-8"));
            continue;
        };
        match ast_metrics::parse_source_tree(&source, rel, lang) {
            Ok(tree) => {
                parsed_sources.insert(rel.clone(), source);
                parsed_files.push((rel.clone(), tree));
            }
            Err(reason) => skipped.push(format!("{rel}: {reason}")),
        }
    }

    let tree_index: BTreeMap<&str, usize> = parsed_files
        .iter()
        .enumerate()
        .map(|(i, (f, _))| (f.as_str(), i))
        .collect();

    let mut complexity_findings = Vec::new();
    for qn in changed_symbols {
        for (name, file, start_line, end_line) in lookup_callable_spans(after_store, qn)? {
            let Some(&idx) = tree_index.get(file.as_str()) else {
                continue;
            };
            let Some(source) = parsed_sources.get(&file) else {
                continue;
            };
            let metrics = ast_metrics::measure_symbol_complexity(
                &parsed_files[idx].1,
                source,
                start_line,
                end_line,
            );
            let breached = ast_metrics::breached_list(
                metrics,
                thresholds.max_cyclomatic,
                thresholds.max_cognitive,
                thresholds.max_nesting_depth,
                thresholds.max_function_lines,
            );
            if !breached.is_empty() {
                complexity_findings.push(ComplexityFinding {
                    qualified_name: qn.clone(),
                    name,
                    file,
                    start_line,
                    end_line,
                    cyclomatic: metrics.cyclomatic,
                    cognitive: metrics.cognitive,
                    max_nesting: metrics.max_nesting,
                    line_count: metrics.line_count,
                    breached_metrics: breached,
                });
            }
        }
    }

    complexity_findings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.start_line.cmp(&b.start_line))
            .then(a.qualified_name.cmp(&b.qualified_name))
    });

    let clone_groups =
        ast_metrics::detect_structural_clones(&parsed_files, thresholds.min_clone_nodes);
    skipped.sort();
    Ok(TouchedAstReport {
        complexity_findings,
        clone_groups,
        files_skipped: skipped,
    })
}

fn lookup_callable_spans(
    store: &GraphStore,
    qn: &str,
) -> Result<Vec<(String, String, u32, u32)>, String> {
    let Some(file) = extract_file_prefix(qn) else {
        return Ok(Vec::new());
    };
    let mut spans = Vec::new();
    for label in [NODE_FUNCTION, NODE_METHOD] {
        let cypher = format!(
            "MATCH (n:{label}) WHERE n.qualified_name = {} \
             RETURN n.name, n.start_line, n.end_line",
            cypher_str(qn)
        );
        let qr = store
            .execute_query(&cypher)
            .map_err(|e| format!("simplification: lookup span: {e}"))?;
        for row in &qr.rows {
            if row.len() >= 3 {
                let start = row[1].trim().parse::<u32>().unwrap_or(0);
                let end = row[2].trim().parse::<u32>().unwrap_or(0);
                if start > 0 && end >= start {
                    spans.push((row[0].trim().to_string(), file.clone(), start, end));
                }
            }
        }
    }
    spans.sort();
    spans.dedup();
    Ok(spans)
}

enum ResolveFile {
    Ok(PathBuf),
    Deleted,
    Skipped(&'static str),
}

fn resolve_regular_under(canonical_root: &Path, rel: &str) -> ResolveFile {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() || rel.is_empty() {
        return ResolveFile::Skipped("path outside codebase_path");
    }
    for comp in rel_path.components() {
        if !matches!(comp, Component::Normal(_)) {
            return ResolveFile::Skipped("path outside codebase_path");
        }
    }
    let joined = canonical_root.join(rel_path);
    match fs::symlink_metadata(&joined) {
        Err(e) if e.kind() == ErrorKind::NotFound => return ResolveFile::Deleted,
        Err(_) => return ResolveFile::Skipped("unreadable metadata"),
        Ok(meta) if !meta.file_type().is_file() => {
            return ResolveFile::Skipped("non-regular or symlink");
        }
        Ok(_) => {}
    }
    match fs::canonicalize(&joined) {
        Ok(canon) if canon.starts_with(canonical_root) => ResolveFile::Ok(canon),
        Ok(_) => ResolveFile::Skipped("path outside codebase_path"),
        Err(e) if e.kind() == ErrorKind::NotFound => ResolveFile::Deleted,
        Err(_) => ResolveFile::Skipped("path outside codebase_path"),
    }
}

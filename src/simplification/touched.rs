//! Source-file loading and AST analysis over touched files/symbols.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::decisions::complexity::Size;
use crate::decisions::{select, Selection};
use crate::graph_store::{GraphStore, NODE_FUNCTION, NODE_METHOD};
use crate::indexer::manifest::read_regular_capped;
use crate::language_provider::extract_file_prefix;
use crate::parser::{Language, MAX_PARSE_BYTES};

use super::ast_metrics::{self, Lines};
use super::clones;
use super::schema::{CloneGroup, ComplexityFinding, SimplificationThresholds};
use super::scope::Touched;

pub(super) struct TouchedAstReport {
    pub complexity_findings: Selection<ComplexityFinding>,
    pub clone_groups: Selection<CloneGroup>,
    pub files_skipped: Vec<String>,
}

pub(super) struct ParsedFile {
    /// Relative to the root of the codebase.
    pub path: String,
    pub source: String,
    pub tree: tree_sitter::Tree,
}

/// Parses every supported touched file under `codebase_path` (with traversal
/// and size bounds) and measures per-symbol complexity plus structural clones.
pub(super) fn analyze_touched_ast(
    after_store: &GraphStore,
    codebase_path: &Path,
    touched: &Touched,
    thresholds: &SimplificationThresholds,
) -> Result<TouchedAstReport, String> {
    let canonical_root = fs::canonicalize(codebase_path).map_err(|e| {
        format!(
            "codebase_path could not be canonicalized ({}): {e}",
            codebase_path.display()
        )
    })?;
    let mut parsed: Vec<ParsedFile> = Vec::new();
    let mut files_skipped: Vec<String> = Vec::new();
    for rel in &touched.files {
        match parse_touched_file(&canonical_root, rel) {
            Ok(file) => parsed.extend(file),
            Err(reason) => files_skipped.push(format!("{rel}: {reason}")),
        }
    }
    files_skipped.sort();
    Ok(TouchedAstReport {
        complexity_findings: measure_symbols(after_store, &parsed, touched, thresholds)?,
        clone_groups: clones::detect_structural_clones(&parsed, thresholds.min_clone_nodes)?,
        files_skipped,
    })
}

/// `None` for a file that the change deletes, or in no supported language. The
/// error says why a file is skipped.
fn parse_touched_file(canonical_root: &Path, rel: &str) -> Result<Option<ParsedFile>, String> {
    let extension = Path::new(rel).extension().and_then(|e| e.to_str());
    let Some(lang) = extension.and_then(Language::from_extension) else {
        return Ok(None);
    };
    let abs = match resolve_regular_under(canonical_root, rel) {
        ResolveFile::Ok(path) => path,
        ResolveFile::Deleted => return Ok(None),
        ResolveFile::Skipped(reason) => return Err(reason.to_string()),
    };
    let (bytes, _meta) = read_regular_capped(&abs, MAX_PARSE_BYTES)
        .ok_or("non-regular, unreadable, or exceeds MAX_PARSE_BYTES")?;
    let source = String::from_utf8(bytes).map_err(|_| "non-UTF-8")?;
    let tree = ast_metrics::parse_source_tree(&source, rel, lang)?;
    Ok(Some(ParsedFile {
        path: rel.to_string(),
        source,
        tree,
    }))
}

/// Measures each function of the change, and reports those that are over a
/// threshold.
fn measure_symbols(
    after_store: &GraphStore,
    parsed: &[ParsedFile],
    touched: &Touched,
    thresholds: &SimplificationThresholds,
) -> Result<Selection<ComplexityFinding>, String> {
    let functions = lookup_functions(after_store, &touched.symbols)?;
    let mut measured = Vec::new();
    for file in parsed {
        let Some(functions) = functions.get(&file.path) else {
            continue;
        };
        let lines = functions.iter().map(|it| it.lines).collect();
        let nodes = ast_metrics::find_functions(file.tree.root_node(), &lines);
        for function in functions {
            let node = nodes.get(&function.lines).copied();
            let counts =
                ast_metrics::measure_symbol_complexity(node, &file.source, function.lines)?;
            let (size, breached_metrics) = ast_metrics::judge(counts, thresholds)?;
            measured.push((
                size,
                ComplexityFinding {
                    qualified_name: function.qualified_name.clone(),
                    name: function.name.clone(),
                    file: file.path.clone(),
                    start_line: function.lines.0,
                    end_line: function.lines.1,
                    cyclomatic: counts.cyclomatic,
                    cognitive: counts.cognitive,
                    max_nesting: counts.nesting,
                    line_count: counts.lines,
                    breached_metrics,
                },
            ));
        }
    }
    let over = select(0, measured, |(size, _)| Ok(*size == Size::Over))?;
    let mut rows: Vec<ComplexityFinding> = over.rows.into_iter().map(|(_, it)| it).collect();
    rows.sort_by(|a, b| {
        (&a.file, a.start_line, &a.qualified_name).cmp(&(&b.file, b.start_line, &b.qualified_name))
    });
    Ok(Selection {
        rows,
        is_over_limit: over.is_over_limit,
    })
}

/// A function or a method of the change.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Function {
    qualified_name: String,
    name: String,
    lines: Lines,
}

/// The functions and methods of these qualified names by file, each table read
/// once. A name that begins with no file is absent.
fn lookup_functions(
    store: &GraphStore,
    names: &BTreeSet<String>,
) -> Result<BTreeMap<String, BTreeSet<Function>>, String> {
    let mut functions: BTreeMap<String, BTreeSet<Function>> = BTreeMap::new();
    for label in [NODE_FUNCTION, NODE_METHOD] {
        let reading = format!(
            "(n:{label}) WHERE n.qualified_name = name RETURN name, n.name, n.start_line, n.end_line"
        );
        let rows = store
            .read_by_name(names, &reading)
            .map_err(|e| format!("simplification: lookup span: {e}"))?;
        for row in rows {
            let [qualified_name, name, start, end] = <[String; 4]>::try_from(row)
                .map_err(|row| format!("simplification: not a span: {row:?}"))?;
            let start = start.trim().parse::<u32>().unwrap_or(0);
            let end = end.trim().parse::<u32>().unwrap_or(0);
            let Some(file) = extract_file_prefix(&qualified_name) else {
                continue;
            };
            if start > 0 && end >= start {
                functions.entry(file).or_default().insert(Function {
                    qualified_name,
                    name: name.trim().to_string(),
                    lines: (start, end),
                });
            }
        }
    }
    Ok(functions)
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

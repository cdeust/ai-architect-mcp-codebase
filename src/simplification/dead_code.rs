//! Graph-grounded detection of newly introduced dead / unreferenced symbols,
//! guarded by entrypoints, visibility, trait dispatch, and unresolved call sites.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::decisions::dead_symbol::{Access, Declaration, Life, Symbol};
use crate::decisions::{over_limit, select, Selection};
use crate::graph_store::callsite_reasons::OPEN_SITE;
use crate::graph_store::{
    label_declares_column, GraphStore, NODE_CALL_SITE, NODE_FUNCTION, NODE_METHOD, REL_TABLES,
};
use crate::language_provider::extract_file_prefix;
use crate::parser::Language;

use super::schema::DeadSymbolFinding;

/// Outcome of dead-symbol analysis on newly added functions/methods.
pub(super) struct DeadCodeAnalysis {
    pub findings: Selection<DeadSymbolFinding>,
    pub suppressed_due_to_unresolved: usize,
}

/// A symbol: its label and its qualified name.
type Key = (String, String);

/// The labels whose nodes can be called.
const CALLABLE: [&str; 2] = [NODE_FUNCTION, NODE_METHOD];

/// Asks of each added symbol what is known of its use. Each table is read once,
/// whatever their number.
pub(super) fn find_new_dead_symbols(
    after_store: &GraphStore,
    added_symbols: &[Key],
    limit: usize,
) -> Result<DeadCodeAnalysis, String> {
    let lives = judge_symbols(after_store, added_symbols)?;
    let suppressed_due_to_unresolved = lives
        .iter()
        .filter(|(life, _)| *life == Life::Suppressed)
        .count();
    let dead = select(limit, lives, |(life, _)| Ok(*life == Life::Dead))?;
    let mut findings: Vec<DeadSymbolFinding> =
        dead.rows.into_iter().filter_map(|(_, it)| it).collect();
    findings.sort_by(|a, b| {
        (&a.file, a.start_line, &a.qualified_name).cmp(&(&b.file, b.start_line, &b.qualified_name))
    });
    Ok(DeadCodeAnalysis {
        findings: Selection {
            rows: findings,
            is_over_limit: dead.is_over_limit,
        },
        suppressed_due_to_unresolved,
    })
}

/// What is known of the use of each symbol, and what a finding would say of it.
fn judge_symbols(
    store: &GraphStore,
    added_symbols: &[Key],
) -> Result<Vec<(Life, Option<DeadSymbolFinding>)>, String> {
    let declarations = load_declarations(store, added_symbols)?;
    let mut symbols = Vec::with_capacity(added_symbols.len());
    // A reference or an open call changes the answer only for a symbol that
    // would be dead without one (`unread_uses_matter_only_to_the_dead`), so the
    // graph is asked for them there alone.
    let mut unused = BTreeSet::new();
    for key in added_symbols {
        let twins = declarations.get(key).map_or(&[][..], Vec::as_slice);
        let symbol = read_symbol(key, twins)?;
        if symbol.decide()? == Life::Dead {
            unused.insert(key.clone());
        }
        symbols.push((key, twins, symbol));
    }
    let referenced = load_referenced(store, &unused)?;
    let open_callee_names = match unused.is_empty() {
        true => BTreeSet::new(),
        false => load_open_callee_names(store)?,
    };
    let mut lives = Vec::with_capacity(symbols.len());
    for (key, twins, mut symbol) in symbols {
        symbol.referenced = referenced.contains(key);
        symbol.name_unresolved = twins.iter().any(|it| open_callee_names.contains(&it.name));
        let finding = twins.first().map(|primary| finding(key, primary));
        lives.push((symbol.decide()?, finding));
    }
    Ok(lives)
}

/// What the declarations of a symbol say of it, before its uses are read.
fn read_symbol((label, _): &Key, twins: &[SymbolMeta]) -> Result<Symbol, String> {
    let mut reachable = Vec::with_capacity(twins.len());
    for twin in twins {
        reachable.push(twin.declaration().decide()? == Access::Reachable);
    }
    Ok(Symbol {
        callable: CALLABLE.contains(&label.as_str()),
        declared: !twins.is_empty(),
        reachable: over_limit(0, &reachable),
        ..Symbol::default()
    })
}

fn finding((label, name): &Key, primary: &SymbolMeta) -> DeadSymbolFinding {
    DeadSymbolFinding {
        qualified_name: name.clone(),
        name: primary.name.clone(),
        kind: label.clone(),
        file: extract_file_prefix(name).unwrap_or_default(),
        start_line: primary.start_line,
        reason: "newly added private symbol has zero incoming call/import edges and zero open matching call sites".to_string(),
    }
}

/// The names of `symbols` that have this label.
fn names_of<'a>(symbols: impl IntoIterator<Item = &'a Key>, label: &str) -> BTreeSet<String> {
    let of_label = |(its, name): &'a Key| (its == label).then(|| name.clone());
    symbols.into_iter().filter_map(of_label).collect()
}

struct SymbolMeta {
    name: String,
    visibility: String,
    language: String,
    entry_kind: String,
    code_context: String,
    trait_name: String,
    start_line: Option<u32>,
}

impl SymbolMeta {
    /// The qualified name of a row, and what it says of the declaration.
    fn of_row(row: Vec<String>) -> Result<(String, Self), String> {
        let [qualified_name, name, visibility, language, entry_kind, code_context, trait_name, line] =
            <[String; 8]>::try_from(row)
                .map_err(|row| format!("simplification: not a declaration: {row:?}"))?;
        let mut language = language.trim().to_ascii_lowercase();
        if language.is_empty() {
            language = language_of_file(&qualified_name);
        }
        let declaration = Self {
            name: name.trim().to_string(),
            visibility: visibility.trim().to_ascii_lowercase(),
            language,
            entry_kind: entry_kind.trim().to_string(),
            code_context: code_context.trim().to_ascii_lowercase(),
            trait_name: trait_name.trim().to_string(),
            start_line: line.trim().parse::<u32>().ok().filter(|&l| l > 0),
        };
        Ok((qualified_name, declaration))
    }

    /// What the graph's words for this declaration mean.
    fn declaration(&self) -> Declaration {
        Declaration {
            // The virtual machine runs `<init>` and `<clinit>`, names that no source can write (JVMS §2.9).
            entry_point: !self.entry_kind.is_empty() || self.name.starts_with('<'),
            test_code: matches!(
                self.code_context.as_str(),
                "test" | "bench" | "example" | "proof"
            ),
            public_word: matches!(
                self.visibility.as_str(),
                "pub" | "public" | "export" | "open" | "exported" | "protected"
            ),
            // A private C# member can be used where the graph records no call (a property, an operator, a page):
            // its visibility proves nothing (ADR-0069).
            visibility_recorded: !self.visibility.is_empty() && self.language != "csharp",
            // The parsers of these record nothing on an item that is private to
            // its module. Python records nothing on a public name, and Ruby
            // nothing at all.
            silence_is_private: matches!(
                self.language.as_str(),
                "rust" | "typescript" | "javascript"
            ),
            trait_method: !self.trait_name.is_empty(),
            // The convention of languages whose code context isn't recorded.
            runner_name: self.name.starts_with("test_")
                || self.name == "main"
                || self.name == "init",
        }
    }
}

/// The declarations of each function and method, one or several: `#[cfg]` twins
/// can share a name. A symbol that the graph lacks is absent.
fn load_declarations(
    store: &GraphStore,
    symbols: &[Key],
) -> Result<BTreeMap<Key, Vec<SymbolMeta>>, String> {
    let mut declarations: BTreeMap<Key, Vec<SymbolMeta>> = BTreeMap::new();
    for label in CALLABLE {
        let column = |name: &str| match label_declares_column(label, name) {
            true => format!("n.{name}"),
            false => "''".to_string(),
        };
        let reading = format!(
            "(n:{label}) WHERE n.qualified_name = name \
             RETURN name, n.name, n.visibility, {}, {}, {}, {}, n.start_line",
            column("language"),
            column("entry_kind"),
            column("code_context"),
            column("trait_name"),
        );
        let rows = store
            .read_by_name(&names_of(symbols, label), &reading)
            .map_err(|e| format!("simplification: read symbol metadata: {e}"))?;
        for row in rows {
            let (name, twin) = SymbolMeta::of_row(row)?;
            let twins = declarations.entry((label.to_string(), name)).or_default();
            twins.push(twin);
        }
    }
    for twins in declarations.values_mut() {
        twins.sort_by(|a, b| a.start_line.cmp(&b.start_line).then(a.name.cmp(&b.name)));
    }
    Ok(declarations)
}

/// The language that a name's file extension says, for a node that records none.
fn language_of_file(qualified_name: &str) -> String {
    let file = extract_file_prefix(qualified_name).unwrap_or_default();
    let extension = Path::new(&file).extension().and_then(|it| it.to_str());
    let language = extension.and_then(Language::from_extension);
    language.map_or_else(String::new, |it| it.as_str().to_string())
}

/// Those of `symbols` that a call or an import of the graph reaches.
fn load_referenced(store: &GraphStore, symbols: &BTreeSet<Key>) -> Result<BTreeSet<Key>, String> {
    let mut referenced = BTreeSet::new();
    for label in CALLABLE {
        let names = names_of(symbols, label);
        for &(rel, from_label, to_label) in REL_TABLES {
            let is_use = ["Calls_", "OBSERVED_CALLS_", "Imports_"]
                .iter()
                .any(|kind| rel.starts_with(kind));
            if to_label != label || !is_use {
                continue;
            }
            let reading = format!(
                "(:{from_label})-[:{rel}]->(t:{label}) WHERE t.qualified_name = name \
                 RETURN DISTINCT name"
            );
            let rows = store
                .read_by_name(&names, &reading)
                .map_err(|e| format!("simplification: check incoming references: {e}"))?;
            let used = rows.into_iter().flatten();
            referenced.extend(used.map(|name| (label.to_string(), name)));
        }
    }
    Ok(referenced)
}

fn load_open_callee_names(store: &GraphStore) -> Result<BTreeSet<String>, String> {
    let qr = store
        .held_rows(
            &format!(
                "MATCH (cs:{NODE_CALL_SITE}) WHERE {OPEN_SITE} \
             RETURN DISTINCT cs.callee_name"
            ),
            Vec::new(),
        )
        .map_err(|e| format!("simplification: read open call sites: {e}"))?;
    let mut names = BTreeSet::new();
    for row in &qr {
        if let Some(raw) = row.first() {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                // Record both raw spelling and bare tail after `::` or `.`.
                names.insert(trimmed.to_string());
                if let Some(tail) = trimmed.rsplit("::").next().filter(|t| !t.is_empty()) {
                    names.insert(tail.to_string());
                }
                if let Some(tail) = trimmed.rsplit('.').next().filter(|t| !t.is_empty()) {
                    names.insert(tail.to_string());
                }
            }
        }
    }
    Ok(names)
}

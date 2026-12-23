//! What the claims of a call ask of the graph, each table read once whatever
//! their number.
//!
//! The evidence of a claim still holds the query that answers it alone, for
//! `query_graph` to replay. A table that cannot be read leaves the claims that
//! need it open, with the error, and no other.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::json;

use super::symbols::{file_qualified, Candidate, Lookup, ANY_SYMBOL};
use super::{graph_evidence, Claim};
use crate::graph_store::{cypher_str, strip_cfg_gates, GraphStore};
use crate::prd_validator::unverifiable_reasons;
use crate::search::{resolve_qualified_names, SymbolNotFound};

/// A read of the graph, or why it failed.
type Read<T> = Result<T, String>;

/// A function that a harness runs: its id and its line.
pub(super) type Entry = (String, u64);

/// The kinds that count entry points, with the `Function.entry_kind` of theirs.
const COUNTED_ENTRIES: [(&str, &str); 2] = [("test_count", "test"), ("proof_count", "proof")];

/// How the graph says that a file is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileNode {
    pub(super) target_context: String,
    pub(super) cfg_gate: String,
}

/// Why a subject has no node.
pub(super) struct Absence {
    /// Set if its file is outside the indexed graph.
    pub(super) uncovered: Option<String>,
    pub(super) resolved: Result<String, SymbolNotFound>,
}

/// The nodes of one label that have the name of a subject.
struct Table {
    /// What a query returns of a node.
    columns: String,
    by_name: Read<HashMap<String, Vec<Candidate>>>,
}

pub(super) struct Graph {
    symbols: HashMap<&'static str, Table>,
    absences: HashMap<String, Absence>,
    /// The ids of the files that each path is the id or the path of.
    files: Read<HashMap<String, BTreeSet<String>>>,
    /// By entry kind, sorted by id.
    entries: HashMap<&'static str, Read<Vec<Entry>>>,
    /// The column that the graph's files lack, if it was written before both.
    pub(super) missing_file_column: Option<&'static str>,
    file_nodes: HashMap<String, FileNode>,
    /// By the id of the enum, sorted by name.
    variants: Read<HashMap<String, Vec<String>>>,
}

/// The labels in which a claim of this kind looks its subject up.
pub(super) fn labels_of(kind: &str) -> &'static [&'static str] {
    match kind {
        "symbol_exists" | "is_public" => ANY_SYMBOL,
        "module_exists" => &["Module"],
        "enum_variant_count" => &["Enum"],
        _ => &[],
    }
}

fn leaf(subject: &str) -> &str {
    subject.rsplit("::").next().unwrap_or(subject)
}

impl Graph {
    pub(super) fn load(store: &GraphStore, claims: &[Claim]) -> Result<Self, String> {
        let symbols = load_symbols(store, claims);
        let entries: HashMap<_, _> = COUNTED_ENTRIES
            .iter()
            .filter(|(kind, _)| claims.iter().any(|it| it.kind == *kind))
            .map(|(_, entry_kind)| (*entry_kind, load_entries(store, entry_kind)))
            .collect();
        let mut graph = Self {
            symbols,
            absences: HashMap::new(),
            files: load_files(store, claims),
            missing_file_column: None,
            file_nodes: HashMap::new(),
            variants: Ok(HashMap::new()),
            entries,
        };
        graph.load_file_nodes(store);
        graph.load_variants(store);
        graph.load_absences(store, claims)?;
        Ok(graph)
    }

    /// The nodes that `subject` names among `labels`, those of a claim's kind.
    pub(super) fn lookup(&self, subject: &str, labels: &[&'static str]) -> Read<Lookup> {
        let exact = file_qualified(subject);
        let suffix = format!("::{subject}");
        let is_named = |it: &&Candidate| {
            it.plain == subject || it.id == subject || (!exact && it.plain.ends_with(&suffix))
        };
        let mut candidates = Vec::new();
        let mut evidence = Vec::new();
        for label in labels {
            let table = self.symbols.get(label).ok_or("no claim asked for this")?;
            let by_name = table.by_name.as_ref().map_err(Clone::clone)?;
            let nodes = by_name.get(leaf(subject)).into_iter().flatten();
            let found: Vec<Candidate> = nodes.filter(is_named).cloned().collect();
            if !found.is_empty() {
                let query = format!(
                    "MATCH (n:{label}) WHERE n.name = {} RETURN {} ORDER BY n.id",
                    cypher_str(leaf(subject)),
                    table.columns,
                );
                let matched: Vec<&String> = found.iter().map(|it| &it.id).collect();
                let kept = "rows whose qualified name, #cfg(..) suffixes removed, equals the \
                            subject or ends with ::subject";
                let result = json!({ "kept": kept, "matches": matched });
                evidence.push(graph_evidence(&query, result));
            }
            candidates.extend(found);
        }
        candidates.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Lookup {
            candidates,
            evidence,
        })
    }

    /// Why the graph has no node for a subject that no lookup found.
    pub(super) fn absence(&self, subject: &str) -> Result<&Absence, String> {
        let absence = self.absences.get(subject);
        absence.ok_or_else(|| format!("doc_claims: '{subject}' was not looked up"))
    }

    pub(super) fn files_at(&self, path: &str) -> Read<Vec<&String>> {
        let files = self.files.as_ref().map_err(Clone::clone)?;
        Ok(files.get(path).into_iter().flatten().collect())
    }

    /// The functions of this entry kind whose id begins with `prefix`.
    pub(super) fn entries(&self, entry_kind: &str, prefix: &str) -> Read<&[Entry]> {
        let all = self
            .entries
            .get(entry_kind)
            .ok_or("no claim asked for this")?;
        let all = all.as_ref().map_err(Clone::clone)?;
        let first = all.partition_point(|(id, _)| id.as_str() < prefix);
        let count = all[first..].partition_point(|(id, _)| id.starts_with(prefix));
        Ok(&all[first..first + count])
    }

    pub(super) fn file_node(&self, path: &str) -> Option<&FileNode> {
        self.file_nodes.get(path)
    }

    pub(super) fn variants(&self, enum_id: &str) -> Read<&[String]> {
        let variants = self.variants.as_ref().map_err(Clone::clone)?;
        Ok(variants.get(enum_id).map_or(&[], Vec::as_slice))
    }

    /// Reads the files of the entry points.
    fn load_file_nodes(&mut self, store: &GraphStore) {
        let entries = self.entries.values().flatten().flatten();
        let paths: BTreeSet<String> = entries.map(|(id, _)| file_of(id).to_string()).collect();
        if paths.is_empty() {
            return;
        }
        let is_missing = |column: &&str| !store.node_column_exists("File", column).unwrap_or(false);
        self.missing_file_column = ["target_context", "cfg_gate"].into_iter().find(is_missing);
        if self.missing_file_column.is_some() {
            return;
        }
        let reading = "(f:File) WHERE f.id = name RETURN name, f.target_context, f.cfg_gate";
        // A file whose node cannot be read counts for no claim, like one that
        // the graph lacks.
        for row in store.read_by_name(&paths, reading).unwrap_or_default() {
            if let Ok([path, target_context, cfg_gate]) = <[String; 3]>::try_from(row) {
                let node = FileNode {
                    target_context,
                    cfg_gate,
                };
                self.file_nodes.insert(path, node);
            }
        }
    }

    /// Reads the variants of the enums that a claim could name.
    fn load_variants(&mut self, store: &GraphStore) {
        let enums = self.symbols.get("Enum").map(|it| &it.by_name);
        let enums = enums.and_then(|it| it.as_ref().ok()).into_iter();
        let ids = enums.flat_map(HashMap::values).flatten();
        let ids = ids.map(|it| it.id.clone()).collect();
        let reading = "(e:Enum)-[:HasVariant_Enum_Variant]->(v:Variant) WHERE e.id = name \
                       RETURN name, v.name ORDER BY v.name";
        self.variants = store.read_by_name(&ids, reading).map(group);
    }

    /// Reads why the subjects that no lookup finds are absent.
    fn load_absences(&mut self, store: &GraphStore, claims: &[Claim]) -> Result<(), String> {
        let is_absent = |claim: &&Claim| {
            let labels = labels_of(&claim.kind);
            let found = self.lookup(&claim.subject, labels);
            !labels.is_empty() && found.is_ok_and(|it| it.candidates.is_empty())
        };
        let subjects = claims.iter().filter(is_absent).map(|it| it.subject.clone());
        let subjects: Vec<String> = subjects.collect::<BTreeSet<_>>().into_iter().collect();
        if subjects.is_empty() {
            return Ok(());
        }
        let names: Vec<&str> = subjects.iter().map(String::as_str).collect();
        let uncovered = unverifiable_reasons(store, &names)?.into_iter();
        let resolved = resolve_qualified_names(store, &subjects).into_iter();
        let absences = uncovered
            .zip(resolved)
            .map(|(uncovered, resolved)| Absence {
                uncovered,
                resolved,
            });
        let mut absences: HashMap<String, Absence> = subjects.into_iter().zip(absences).collect();
        for (subject, absence) in &mut absences {
            // A name without a file says nothing of one.
            absence.uncovered.take_if(|_| !file_qualified(subject));
        }
        self.absences = absences;
        Ok(())
    }
}

/// The file that the id of a node begins with.
pub(super) fn file_of(id: &str) -> &str {
    id.split("::").next().unwrap_or("")
}

/// The second cells of rows of two, by the first and in their order.
fn group(rows: Vec<Vec<String>>) -> HashMap<String, Vec<String>> {
    let mut grouped: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        if let Ok([key, value]) = <[String; 2]>::try_from(row) {
            grouped.entry(key).or_default().push(value);
        }
    }
    grouped
}

fn load_symbols(store: &GraphStore, claims: &[Claim]) -> HashMap<&'static str, Table> {
    let mut names: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();
    for claim in claims {
        for label in labels_of(&claim.kind) {
            let names = names.entry(label).or_default();
            names.insert(leaf(&claim.subject).to_string());
        }
    }
    let tables = names.into_iter();
    let load = |(label, names)| (label, Table::load(store, label, &names));
    tables.map(load).collect()
}

impl Table {
    fn load(store: &GraphStore, label: &'static str, names: &BTreeSet<String>) -> Self {
        let columns = format!(
            "n.id, coalesce(n.qualified_name, n.id), {}, {}, {}, {}",
            column(store, label, "visibility", "''"),
            column(store, label, "language", "''"),
            column(store, label, "trait_name", "''"),
            column(store, label, "start_line", "0"),
        );
        let reading =
            format!("(n:{label}) WHERE n.name = name RETURN name, {columns} ORDER BY n.id");
        let by_name = store.read_by_name(names, &reading).map(|rows| {
            let mut by_name: HashMap<String, Vec<Candidate>> = HashMap::new();
            for (name, node) in rows.into_iter().filter_map(|row| candidate(row, label)) {
                by_name.entry(name).or_default().push(node);
            }
            by_name
        });
        Self { columns, by_name }
    }
}

/// A column of `label` as a RETURN expression: coalesced when the graph has
/// it, the neutral literal when a graph written before it lacks it.
fn column(store: &GraphStore, label: &str, name: &str, neutral: &str) -> String {
    if store.node_column_exists(label, name).unwrap_or(false) {
        format!("coalesce(n.{name}, {neutral})")
    } else {
        neutral.to_string()
    }
}

/// A row `[name, id, qualified_name, visibility, language, trait, start_line]`
/// as the name and a candidate, its qualified name stripped of `#cfg(..)`
/// suffixes.
fn candidate(row: Vec<String>, label: &'static str) -> Option<(String, Candidate)> {
    let [name, id, qualified, visibility, language, trait_name, start_line]: [String; 7] =
        row.try_into().ok()?;
    let candidate = Candidate {
        plain: strip_cfg_gates(&qualified),
        id,
        label,
        visibility: visibility.trim().to_string(),
        language,
        trait_name,
        start_line: start_line.parse().unwrap_or(0),
    };
    Some((name, candidate))
}

fn load_files(store: &GraphStore, claims: &[Claim]) -> Read<HashMap<String, BTreeSet<String>>> {
    let claims = claims.iter().filter(|it| it.kind == "file_exists");
    let paths = claims.map(|it| it.subject.clone()).collect();
    let mut files: HashMap<String, BTreeSet<String>> = HashMap::new();
    for key in ["id", "path"] {
        let reading = format!("(f:File) WHERE f.{key} = name RETURN name, f.id");
        for (path, ids) in group(store.read_by_name(&paths, &reading)?) {
            files.entry(path).or_default().extend(ids);
        }
    }
    Ok(files)
}

fn load_entries(store: &GraphStore, entry_kind: &str) -> Read<Vec<Entry>> {
    let query = format!(
        "MATCH (f:Function) WHERE f.entry_kind = {} RETURN f.id, coalesce(f.start_line, 0)",
        cypher_str(entry_kind)
    );
    let rows = store.execute_query(&query)?.rows.into_iter();
    let entry = |row: Vec<String>| {
        let [id, line] = <[String; 2]>::try_from(row).ok()?;
        Some((id, line.parse().unwrap_or(0)))
    };
    let mut entries: Vec<Entry> = rows.filter_map(entry).collect();
    entries.sort_unstable();
    Ok(entries)
}

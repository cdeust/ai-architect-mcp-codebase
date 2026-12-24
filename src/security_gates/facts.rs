//! What the gates read from the graph, each table once for all the symbols of
//! a call. A query that fails is an error: a fact that could not be read is not
//! a fact that is false.

use std::collections::{BTreeSet, HashMap};

use crate::clustering::SYMBOL_LABELS;
use crate::graph_store::{extended_names, first_segment, GraphStore, NODE_FUNCTION, NODE_METHOD};

use super::AUTH_CRITICAL_PATTERNS;

/// The labels that record a declared visibility.
const LABELS_WITH_VISIBILITY: [&str; 5] = ["Function", "Method", "Struct", "Enum", "Trait"];

/// The labels that a file defines itself, and not through a type.
const LABELS_OF_A_FILE: [&str; 6] = [
    "Function",
    "Struct",
    "Enum",
    "Trait",
    "Constant",
    "TypeAlias",
];

/// The facts of the changed symbols, by qualified name. A symbol that a map
/// lacks has none.
#[derive(Default)]
pub(super) struct Facts {
    /// The communities that have a symbol whose name is one of authentication.
    pub(super) auth_communities: BTreeSet<String>,
    /// Read only if a community is one of authentication.
    pub(super) communities: HashMap<String, String>,
    pub(super) languages: HashMap<String, String>,
    /// Whether the graph has the column that marks unsafe code. One written
    /// before the marks doesn't.
    pub(super) records_unsafe: bool,
    /// The marks of each function and method of the name, which `#[cfg]` twins
    /// can share.
    pub(super) unsafe_marks: HashMap<String, Vec<bool>>,
    pub(super) visibilities: HashMap<String, String>,
    pub(super) defining_files: HashMap<String, String>,
    /// How many processes that begin at a test go through the symbol.
    pub(super) test_processes: HashMap<String, u64>,
    /// The file whose imports the symbol uses, one of a module's functions too.
    pub(super) import_files: HashMap<String, String>,
    /// Whether the graph has the column that says which imports are resolved.
    pub(super) records_imports: bool,
    /// By file. Empty when the graph doesn't say which they are.
    pub(super) unresolved_imports: HashMap<String, u64>,
}

impl Facts {
    pub(super) fn load(store: &GraphStore, symbols: &BTreeSet<String>) -> Result<Self, String> {
        if symbols.is_empty() {
            return Ok(Self::default());
        }
        let reader = Reader { store, symbols };
        let auth_communities = reader.auth_communities()?;
        let communities = match auth_communities.is_empty() {
            true => HashMap::new(),
            false => reader.communities()?,
        };
        let records_unsafe = reader.records_unsafe()?;
        let unsafe_marks = match records_unsafe {
            true => reader.unsafe_marks()?,
            false => HashMap::new(),
        };
        let import_files = import_files(store, symbols)?;
        let records_imports = store.records_resolved_imports()?;
        let unresolved_imports = match records_imports {
            true => unresolved_imports(store, &import_files.values().cloned().collect())?,
            false => HashMap::new(),
        };
        Ok(Self {
            auth_communities,
            communities,
            languages: reader.languages()?,
            records_unsafe,
            unsafe_marks,
            visibilities: reader.visibilities()?,
            defining_files: reader.defining_files()?,
            test_processes: reader.test_processes()?,
            records_imports,
            unresolved_imports,
            import_files,
        })
    }
}

struct Reader<'a> {
    store: &'a GraphStore,
    symbols: &'a BTreeSet<String>,
}

impl Reader<'_> {
    /// Calls `keep` with each symbol and the value that `reading` returns for
    /// it, in the order of `reading`.
    fn each(&self, reading: &str, mut keep: impl FnMut(String, String)) -> Result<(), String> {
        let rows = self
            .store
            .read_by_name(self.symbols, reading)
            .map_err(|error| format!("checking security gates: {error}"))?;
        for row in rows {
            let [name, value] = <[String; 2]>::try_from(row).map_err(|row| {
                format!("checking security gates: not a name and a value: {row:?}")
            })?;
            keep(name, value);
        }
        Ok(())
    }

    /// The first value of each symbol that is not blank, in the order of the
    /// readings and then of their rows.
    fn first_values(
        &self,
        readings: impl Iterator<Item = String>,
    ) -> Result<HashMap<String, String>, String> {
        let mut first = HashMap::new();
        for reading in readings {
            self.each(&reading, |name, value| {
                let value = value.trim();
                if !value.is_empty() {
                    first.entry(name).or_insert_with(|| value.to_string());
                }
            })?;
        }
        Ok(first)
    }

    fn auth_communities(&self) -> Result<BTreeSet<String>, String> {
        let mut communities = BTreeSet::new();
        for label in SYMBOL_LABELS {
            let query = format!(
                "MATCH (s:{label})-[:MemberOf_{label}_Community]->(c:Community) RETURN s.name, c.id"
            );
            let rows = self
                .store
                .held_rows(&query, Vec::new())
                .map_err(|error| format!("checking auth-critical communities: {error}"))?;
            for row in rows {
                // The patterns are in lower case (stages/stage-8.md §4 S1).
                let name = row[0].to_ascii_lowercase();
                let is_auth = AUTH_CRITICAL_PATTERNS.iter().any(|it| name.contains(it));
                if is_auth && !row[1].is_empty() {
                    communities.insert(row[1].clone());
                }
            }
        }
        Ok(communities)
    }

    /// An empty id identifies no community, and the lowest one decides, as in
    /// `graph_store::membership`. The first label that has one decides between
    /// symbols of a name.
    fn communities(&self) -> Result<HashMap<String, String>, String> {
        self.first_values(SYMBOL_LABELS.iter().map(|label| {
            format!(
                "(n:{label})-[:MemberOf_{label}_Community]->(c:Community) \
                 WHERE n.qualified_name = name RETURN name, c.id ORDER BY c.id"
            )
        }))
    }

    fn languages(&self) -> Result<HashMap<String, String>, String> {
        let mut readings = Vec::new();
        for label in SYMBOL_LABELS {
            if self.store.node_column_exists(label, "language")? {
                readings.push(format!(
                    "(n:{label}) WHERE n.qualified_name = name \
                     RETURN name, n.language ORDER BY n.id"
                ));
            }
        }
        self.first_values(readings.into_iter())
    }

    fn records_unsafe(&self) -> Result<bool, String> {
        Ok(self.store.node_column_exists(NODE_FUNCTION, "is_unsafe")?
            && self.store.node_column_exists(NODE_METHOD, "is_unsafe")?)
    }

    fn unsafe_marks(&self) -> Result<HashMap<String, Vec<bool>>, String> {
        let mut marks: HashMap<String, Vec<bool>> = HashMap::new();
        for label in [NODE_FUNCTION, NODE_METHOD] {
            let reading =
                format!("(n:{label}) WHERE n.qualified_name = name RETURN name, n.is_unsafe");
            self.each(&reading, |name, mark| {
                let is_unsafe = mark.trim().eq_ignore_ascii_case("true");
                marks.entry(name).or_default().push(is_unsafe);
            })?;
        }
        Ok(marks)
    }

    fn visibilities(&self) -> Result<HashMap<String, String>, String> {
        self.first_values(LABELS_WITH_VISIBILITY.iter().map(|label| {
            format!(
                "(n:{label}) WHERE n.qualified_name = name \
                 RETURN name, n.visibility ORDER BY n.id"
            )
        }))
    }

    fn defining_files(&self) -> Result<HashMap<String, String>, String> {
        self.first_values(LABELS_OF_A_FILE.iter().map(|label| {
            format!(
                "(f:File)-[:Defines_File_{label}]->(n:{label}) WHERE n.qualified_name = name \
                 RETURN name, f.path ORDER BY f.path"
            )
        }))
    }

    fn test_processes(&self) -> Result<HashMap<String, u64>, String> {
        let mut reached = HashMap::new();
        for label in [NODE_FUNCTION, NODE_METHOD] {
            let reading = format!(
                "(n:{label})-[:ParticipatesIn_{label}_Process]->(p:Process) \
                 WHERE n.qualified_name = name AND p.entry_kind = 'test' RETURN name, p.id"
            );
            self.each(&reading, |name, _| *reached.entry(name).or_default() += 1)?;
        }
        Ok(reached)
    }
}

/// Which of the graph's files each name begins with. A filename can itself
/// contain `::` on POSIX, so that the longest one owns the name.
/// Source: security_import_contract::delimiter_in_filename_does_not_cross_count_imports.
fn owning_files<'a>(
    store: &GraphStore,
    names: impl Iterator<Item = &'a str> + Clone,
) -> Result<HashMap<&'a str, &'a str>, String> {
    let candidates = names
        .clone()
        .flat_map(extended_names)
        .map(String::from)
        .collect();
    let files: BTreeSet<String> = store
        .read_by_name(&candidates, "(f:File) WHERE f.path = name RETURN f.path")
        .map_err(|error| format!("checking unresolved imports: locating source files: {error}"))?
        .into_iter()
        .flatten()
        .collect();
    let owner = |name: &'a str| extended_names(name).rfind(|it| files.contains(*it));
    Ok(names.filter_map(|it| Some((it, owner(it)?))).collect())
}

/// The file that each symbol's name begins with, and not only the file that
/// defines it: methods and functions inside modules inherit its imports too.
fn import_files(
    store: &GraphStore,
    symbols: &BTreeSet<String>,
) -> Result<HashMap<String, String>, String> {
    let owners = owning_files(store, symbols.iter().map(String::as_str))?;
    let owned = |(name, file): (&str, &str)| (name.to_string(), file.to_string());
    Ok(owners.into_iter().map(owned).collect())
}

/// How many imports of each file no resolution answered; a file without any is
/// absent.
fn unresolved_imports(
    store: &GraphStore,
    files: &BTreeSet<String>,
) -> Result<HashMap<String, u64>, String> {
    // Import IDs preserve the whole repository-relative file prefix, including
    // nested module/method owners. Resolution retains nodes and flips the flag.
    // Source: resolver/imports.rs + security_import_contract indexed fixtures.
    // The engine compares what the ids of a file begin with, and then the
    // longest file decides.
    let ids: Vec<String> = store
        .read_by_name(
            &files
                .iter()
                .map(|it| first_segment(it).to_string())
                .collect(),
            "(i:Import) WHERE split_part(i.id, '::', 1) = name \
             AND (i.is_resolved = false OR i.is_resolved IS NULL) RETURN i.id",
        )
        .map_err(|error| format!("checking unresolved imports: {error}"))?
        .into_iter()
        .flatten()
        .collect();
    let owners = owning_files(store, ids.iter().map(String::as_str))?;
    let mut counts = HashMap::new();
    for file in owners.into_values().filter(|it| files.contains(*it)) {
        *counts.entry(file.to_string()).or_default() += 1;
    }
    Ok(counts)
}

#[cfg(test)]
#[path = "facts_tests.rs"]
mod tests;

//! The file that each `COPY` names (ADR-0070). The compiler looks for it in directories that no source says, so the
//! name alone is known, or the end of a path.

use std::collections::HashMap;

use super::{count, Count, LANGUAGE};
use crate::ambiguity_policy::{confidence_for, resolution_label, Evidence};
use crate::graph_store::{cypher_str, GraphStore};
use crate::language_provider::extract_file_prefix_or_self;
use crate::parser::cobol::NameRules;
use crate::resolver::{EdgeBuffer, EXTERNAL_UNRESOLVED_REASON};

/// A `COPY`, and the file it was found to name.
pub(super) struct Copy {
    /// The id of the place that holds the statement.
    pub(super) place: String,
    pub(super) path: String,
    pub(super) rules: NameRules,
    pub(super) file: Option<String>,
}

/// The extensions of a file that is only ever copied, the most usual first.
const COPIED: [&str; 7] = ["cpy", "copy", "cpybk", "cpb", "inc", "dcl", "dclgen"];
/// Those of a program, which `COPY` can name as well.
const PROGRAMS: [&str; 3] = ["cbl", "cob", "cobol"];

/// What the names of the copied files of IBM start with: CICS, MQ, the SQL areas and Language Environment.
/// source: CICS TS for z/OS 6.1 Application Programming Reference (`DFHAID`, `DFHBMSCA`, `DFHRESP`); IBM MQ 9.3
/// Developing Applications Reference, "Copy files" (`CMQ*`); Db2 for z/OS SQL Reference, "INCLUDE" (`SQLCA`, `SQLDA`);
/// Language Environment Programming Guide (`CEEIGZCT`).
const OF_THE_SYSTEM: [&str; 5] = ["DFH", "CMQ", "SQLCA", "SQLDA", "CEE"];

/// The files of the graph by their name without its extension, in upper case.
struct Files(HashMap<String, Vec<String>>);

pub(super) fn resolve(
    store: &GraphStore,
    buf: &mut EdgeBuffer,
) -> Result<(Vec<Copy>, Count), String> {
    let query = format!(
        "MATCH (i:Import) WHERE i.language = {} RETURN i.id, i.path, i.alias ORDER BY i.id",
        cypher_str(LANGUAGE)
    );
    let rows = store.held_rows(&query, Vec::new())?;
    let files = match rows.is_empty() {
        true => Files(HashMap::new()),
        false => Files::load(store)?,
    };
    let mut counted = Count::default();
    let (mut copies, mut resolved) = (Vec::with_capacity(rows.len()), Vec::new());
    for row in &rows {
        let (id, path) = (row[0].as_str(), row[1].as_str());
        let place = id.split_once("::import:").map_or(id, |(place, _)| place);
        let from = extract_file_prefix_or_self(id);
        let found = files.named(path, &from);
        let outcome = match &found {
            Ok((file, evidence)) => {
                let (confidence, method) = (confidence_for(*evidence), resolution_label(*evidence));
                buf.add("Imports_File_File", &from, file, confidence, method);
                resolved.push(id);
                Ok(())
            }
            Err(reason) => Err((*reason).to_string()),
        };
        count(&mut counted, ("Imports", id, path), outcome);
        copies.push(Copy {
            place: place.to_string(),
            path: path.to_string(),
            rules: NameRules::read(&row[2]),
            file: found.ok().map(|(file, _)| file.to_string()),
        });
    }
    store.mark_nodes_resolved("Import", &resolved)?;
    Ok((copies, counted))
}

impl Files {
    fn load(store: &GraphStore) -> Result<Self, String> {
        let mut by_stem: HashMap<String, Vec<String>> = HashMap::new();
        let ids = store.held_rows("MATCH (f:File) RETURN f.id ORDER BY f.id", Vec::new())?;
        for id in ids.into_iter().flatten() {
            let (stem, extension) = stem_of(&id);
            if rank(extension.as_deref()).is_some() {
                by_stem.entry(stem).or_default().push(id);
            }
        }
        Ok(Self(by_stem))
    }

    /// The file that `COPY path` names in the file `from`: the one of that path; else the one of that name, a file that
    /// is only copied before a program, and the nearest to `from` when several stay.
    fn named(&self, path: &str, from: &str) -> Result<(&str, Evidence), &'static str> {
        let (stem, extension) = stem_of(path);
        let is_known = OF_THE_SYSTEM.iter().any(|start| stem.starts_with(start));
        let absent = if is_known {
            EXTERNAL_UNRESOLVED_REASON
        } else {
            "no target found in graph"
        };
        let all = self.0.get(&stem).into_iter().flatten().map(String::as_str);
        let mut found: Vec<&str> = all.filter(|file| *file != from).collect();
        let written = path.trim_start_matches("./").to_uppercase();
        if written.contains('/') || extension.is_some() {
            keep(&mut found, |file| {
                let file = file.to_uppercase();
                let before = file.strip_suffix(&written);
                before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
            });
        }
        let best = found
            .iter()
            .filter_map(|file| rank(stem_of(file).1.as_deref()))
            .min();
        keep(&mut found, |file| rank(stem_of(file).1.as_deref()) == best);
        if let [only] = found.as_slice() {
            return Ok((only, Evidence::ImportMatch));
        }
        let nearest = found
            .iter()
            .map(|file| shared_directories(file, from))
            .max();
        keep(&mut found, |file| {
            Some(shared_directories(file, from)) == nearest
        });
        match found.as_slice() {
            [] => Err(absent),
            [only] => Ok((only, Evidence::PackageProximity)),
            _ => Err("several files have this name"),
        }
    }
}

/// Keeps the files that `holds` says, unless it says none.
fn keep(files: &mut Vec<&str>, holds: impl Fn(&str) -> bool) {
    if files.iter().any(|file| holds(file)) {
        files.retain(|file| holds(file));
    }
}

/// The name of a file without its directory and its extension, in upper case, and the extension in lower case.
fn stem_of(path: &str) -> (String, Option<String>) {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, extension)) => (stem.to_uppercase(), Some(extension.to_lowercase())),
        None => (name.to_uppercase(), None),
    }
}

/// Lower for the extension that a copied file more likely has; `None` for one that is no COBOL text.
fn rank(extension: Option<&str>) -> Option<usize> {
    let Some(extension) = extension else {
        return Some(COPIED.len());
    };
    if COPIED.contains(&extension) {
        return Some(0);
    }
    PROGRAMS.contains(&extension).then_some(COPIED.len() + 1)
}

/// How many directories two files have in common, from the root.
fn shared_directories(one: &str, other: &str) -> usize {
    let directories = |file: &str| {
        file.rsplit_once('/')
            .map_or(String::new(), |(d, _)| d.to_string())
    };
    let (one, other) = (directories(one), directories(other));
    let pairs = one.split('/').zip(other.split('/'));
    pairs.take_while(|(a, b)| a == b && !a.is_empty()).count()
}

//! What the graph says of each reference of a text (#646, #14).
//!
//! The graph is read once for all the references: one query per label for the declarations, one for the owners
//! of the calls. The decision on each reference then reads what they brought, so a thousand references cost
//! the reads of one.
use super::matching::{MatchMode, Reason, Unresolved};
use super::paths::{CitedPaths, FileScope};
use super::references::{Distinct, References, Request};
use crate::graph_store::{strings, GraphStore, Memberships};
use crate::search::{SearchResult, SEARCHABLE_LABELS};
use std::collections::{HashMap, HashSet};

/// A declaration or a file for each proven reference, and a named reason for each other.
#[derive(Default)]
pub(super) struct Resolution {
    pub hits: Vec<(SearchResult, MatchMode)>,
    pub paths: Vec<String>,
    pub unresolved: Vec<Unresolved>,
}

#[derive(Clone)]
struct Declaration {
    id: String,
    qn: String,
    name: String,
    label: &'static str,
}

/// Every name the text cites ends in `hits` or in `unresolved`, and every path in `paths` or in `unresolved`:
/// an empty answer never hides one.
pub(super) fn resolve(refs: &References, store: &GraphStore) -> Result<Resolution, String> {
    let cited = CitedPaths::look_up(store, refs.paths.values())?;
    let graph = Evidence::read(store, refs, &cited)?;
    let mut out = Resolution {
        paths: cited.matched(),
        unresolved: cited.unresolved().collect(),
        ..Resolution::default()
    };
    for token in refs.unread.values() {
        out.unresolved
            .push(Unresolved::new(token, Reason::NotAName));
    }
    let mut proven = Vec::new();
    for request in &refs.requests {
        match graph.decide(request, &place(request, refs, &cited)) {
            Ok(found) => proven.push(found),
            Err(reason) => out.unresolved.push(Unresolved::new(&request.token, reason)),
        }
    }
    out.hits = as_hits(store, proven);
    Ok(out)
}

/// Where the text says that a name is.
enum Place {
    Qualified,
    Files(FileScope),
    /// The text cites several files and does not say which one holds the name.
    Unsaid,
}

fn place(request: &Request, refs: &References, cited: &CitedPaths) -> Place {
    if request.qualified().is_some() {
        return Place::Qualified;
    }
    let (own, all) = (request.paths.values(), refs.paths.values());
    if request.ambiguous_scope || (own.is_empty() && all.len() > 1) {
        return Place::Unsaid;
    }
    Place::Files(cited.scope(if own.is_empty() { all } else { own }))
}

/// The declarations and the call owners that the references of one text can designate.
struct Evidence {
    /// By name.
    declarations: HashMap<String, Vec<Declaration>>,
    /// The declaration that holds each call of a name, by that name. A call that no declaration holds has an
    /// owner without `::`.
    callers: HashMap<String, Vec<String>>,
    /// The constants that own a call, by qualified name.
    constants: HashMap<String, Vec<Declaration>>,
}

impl Evidence {
    fn read(store: &GraphStore, refs: &References, cited: &CitedPaths) -> Result<Self, String> {
        let (mut names, mut calls) = (Distinct::default(), Distinct::default());
        for request in &refs.requests {
            match place(request, refs, cited) {
                Place::Unsaid => continue,
                Place::Files(files) if request.is_call() && !files.is_anywhere() => {
                    calls.add(request.name());
                }
                _ => {}
            }
            names.add(request.name());
        }
        let mut declarations: HashMap<String, Vec<Declaration>> = HashMap::new();
        for &label in SEARCHABLE_LABELS {
            for found in declared(store, label, "name", names.values())? {
                let same = declarations.entry(found.name.clone()).or_default();
                same.push(found);
            }
        }
        let callers = callers(store, calls.values())?;
        let owners: HashSet<&String> = callers.values().flatten().collect();
        let owners: Vec<String> = owners.into_iter().cloned().collect();
        let mut constants: HashMap<String, Vec<Declaration>> = HashMap::new();
        for found in declared(store, "Constant", "qualified_name", &owners)? {
            constants.entry(found.qn.clone()).or_default().push(found);
        }
        Ok(Self {
            declarations,
            callers,
            constants,
        })
    }

    fn decide(&self, request: &Request, place: &Place) -> Result<(Declaration, MatchMode), Reason> {
        let same_name = self.declarations.get(request.name());
        let mut fitting = same_name.into_iter().flatten().filter(|d| match place {
            Place::Qualified => request.qualified() == Some(d.qn.as_str()),
            Place::Files(files) => files.holds(&d.qn),
            Place::Unsaid => false,
        });
        let found = match (place, fitting.next(), fitting.next()) {
            (Place::Unsaid, ..) => return Err(Reason::SeveralFiles),
            (_, _, Some(_)) => return Err(Reason::SeveralDeclarations),
            (_, found, None) => found,
        };
        if let Place::Files(files) = place {
            if request.is_call() && !files.is_anywhere() {
                match (self.call_owner(request.name(), files), found) {
                    (CallOwner::Absent, _) => {}
                    (CallOwner::Unique(owner), None) => {
                        return Ok((owner.clone(), MatchMode::ExactName));
                    }
                    // More than one owner or a competing declaration must
                    // never be interpreted as absence of call evidence.
                    _ => return Err(Reason::SeveralDeclarations),
                }
            }
        }
        found
            .map(|d| (d.clone(), request.mode))
            .ok_or(Reason::NoDeclaration)
    }

    /// A cited call can identify a local constant containing it. Verify the
    /// TypeScript call-site owner (TsConventions::call_entry) against an actual
    /// declaration. This asserts neither a local API nor a resolved call edge.
    fn call_owner(&self, name: &str, files: &FileScope) -> CallOwner<'_> {
        let callers = self.callers.get(name).into_iter().flatten();
        let mut owners = callers.filter(|owner| files.holds(owner));
        let owner = match (owners.next(), owners.next()) {
            (None, _) => return CallOwner::Absent,
            (Some(owner), None) => owner,
            _ => return CallOwner::Ambiguous,
        };
        match self.constants.get(owner).map(Vec::as_slice) {
            Some([constant]) if owner.ends_with(&format!("::{}", constant.name)) => {
                CallOwner::Unique(constant)
            }
            _ => CallOwner::Ambiguous,
        }
    }
}

enum CallOwner<'a> {
    Absent,
    Unique(&'a Declaration),
    Ambiguous,
}

/// Every node of `label` whose `column` is one of `values`. Nothing here is ranked or cut: a second declaration
/// that is out of sight would make an ambiguous name look unique.
fn declared(
    store: &GraphStore,
    label: &'static str,
    column: &str,
    values: &[String],
) -> Result<Vec<Declaration>, String> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let query = format!(
        "MATCH (n:{label}) WHERE n.{column} IN $values RETURN n.id, n.qualified_name, n.name"
    );
    let rows = store.query_prepared_params(&query, vec![("values", strings(values))])?;
    let declaration = |row: Vec<String>| {
        let [id, qn, name]: [String; 3] = row.try_into().ok()?;
        Some(Declaration {
            id,
            qn,
            name,
            label,
        })
    };
    Ok(rows.rows.into_iter().filter_map(declaration).collect())
}

fn callers(store: &GraphStore, names: &[String]) -> Result<HashMap<String, Vec<String>>, String> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    if names.is_empty() {
        return Ok(out);
    }
    let query = "MATCH (c:CallSite) WHERE c.language = 'typescript' AND c.callee_name IN $names \
                 RETURN DISTINCT c.callee_name, split_part(c.id, '::call@', 1)";
    let rows = store.query_prepared_params(query, vec![("names", strings(names))])?;
    for row in rows.rows {
        if let [name, owner] = row.as_slice() {
            out.entry(name.clone()).or_default().push(owner.clone());
        }
    }
    Ok(out)
}

/// The proven declarations in the order of the text, each with its community and its processes.
fn as_hits(
    store: &GraphStore,
    proven: Vec<(Declaration, MatchMode)>,
) -> Vec<(SearchResult, MatchMode)> {
    let mut ids: HashMap<&str, Vec<String>> = HashMap::new();
    for (d, _) in &proven {
        ids.entry(d.label).or_default().push(d.id.clone());
    }
    let memberships: HashMap<&str, Memberships> = ids
        .into_iter()
        .map(|(label, ids)| (label, Memberships::load(store, label, Some(&ids))))
        .collect();
    let hit = |d: Declaration| SearchResult {
        file_path: d.qn.split("::").next().unwrap_or_default().into(),
        community_id: memberships[d.label].community(&d.id),
        process_names: memberships[d.label].processes(&d.id),
        qualified_name: d.qn,
        name: d.name,
        label: d.label.into(),
        // Same exact equality as search::substring::term_score.
        score: 1.0,
        start_line: None,
        end_line: None,
    };
    proven.into_iter().map(|(d, mode)| (hit(d), mode)).collect()
}

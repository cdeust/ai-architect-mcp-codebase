//! What the graph says of each reference of a text (#646, #14).
//!
//! The graph is read once for all the references: one query per label for the declarations, one for the owners
//! of the calls. The decision on each reference then reads what they brought, so a thousand references cost
//! the reads of one.
use super::matching::{MatchMode, Reason, Unresolved};
use super::paths::{CitedPaths, FileScope};
use super::references::{Distinct, References, Request};
use crate::decisions::prd_reference::{self, Calls, Citation, Finding, Owner};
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
        match graph.decide(request, &place(request, refs, &cited)?)? {
            Ok(found) => proven.push(found),
            Err(reason) => out.unresolved.push(Unresolved::new(&request.token, reason)),
        }
    }
    out.hits = as_hits(store, proven)?;
    Ok(out)
}

/// Where the text says that a name is.
enum Place {
    Qualified,
    Files(FileScope),
    /// The text cites several files and does not say which one holds the name.
    Unsaid,
}

fn place(request: &Request, refs: &References, cited: &CitedPaths) -> Result<Place, String> {
    let (own, all) = (request.paths.values(), refs.paths.values());
    let citation = Citation {
        is_qualified: request.qualified().is_some(),
        has_several_own_files: request.ambiguous_scope,
        has_an_own_file: !own.is_empty(),
        text_has_several_files: all.len() > 1,
    };
    Ok(match citation.decide()? {
        prd_reference::Place::Qualified => Place::Qualified,
        prd_reference::Place::OwnFiles => Place::Files(cited.scope(own)?),
        prd_reference::Place::AllFiles => Place::Files(cited.scope(all)?),
        prd_reference::Place::Unsaid => Place::Unsaid,
    })
}

impl Place {
    fn holds(&self, request: &Request, declaration: &Declaration) -> bool {
        match self {
            Place::Qualified => request.qualified() == Some(declaration.qn.as_str()),
            Place::Files(files) => files.holds(&declaration.qn),
            Place::Unsaid => false,
        }
    }

    /// The files whose calls of the name are read: those that the text cites for a call.
    fn called_in(&self, request: &Request) -> Option<&FileScope> {
        match self {
            Place::Files(files) => (request.is_call() && !files.is_anywhere()).then_some(files),
            _ => None,
        }
    }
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
            let place = place(request, refs, cited)?;
            if matches!(place, Place::Unsaid) {
                continue;
            }
            names.add(request.name());
            if place.called_in(request).is_some() {
                calls.add(request.name());
            }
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

    fn decide(&self, request: &Request, place: &Place) -> Result<Decided, String> {
        let same_name = self.declarations.get(request.name());
        let same_name = same_name.into_iter().flatten();
        let mut fitting = same_name.filter(|d| place.holds(request, d));
        let (first, second) = (fitting.next(), fitting.next());
        let files = place.called_in(request);
        let (owner, constant) = match files {
            Some(files) => self.call_owner(request.name(), files)?,
            None => (Owner::Absent, None),
        };
        let evidence = prd_reference::Evidence {
            unsaid: matches!(place, Place::Unsaid),
            some_fits: first.is_some(),
            several_fit: second.is_some(),
            asks_for_owner: files.is_some(),
            has_no_owner: owner == Owner::Absent,
            has_one_owner: owner == Owner::Unique,
        };
        let (found, mode) = match evidence.decide()? {
            Finding::Declaration => (first, request.mode),
            Finding::Constant => (constant, MatchMode::ExactName),
            Finding::NoDeclaration => return Ok(Err(Reason::NoDeclaration)),
            Finding::SeveralDeclarations => return Ok(Err(Reason::SeveralDeclarations)),
            Finding::SeveralFiles => return Ok(Err(Reason::SeveralFiles)),
        };
        let found = found.ok_or_else(|| format!("nothing designates {}", request.token))?;
        Ok(Ok((found.clone(), mode)))
    }

    /// A cited call can identify a local constant containing it. Verify the
    /// TypeScript call-site owner (TsConventions::call_entry) against an actual
    /// declaration. This asserts neither a local API nor a resolved call edge.
    fn call_owner(
        &self,
        name: &str,
        files: &FileScope,
    ) -> Result<(Owner, Option<&Declaration>), String> {
        let callers = self.callers.get(name).into_iter().flatten();
        let mut owners = callers.filter(|owner| files.holds(owner));
        let (first, second) = (owners.next(), owners.next());
        let constants = first.and_then(|owner| self.constants.get(owner));
        let constants = constants.map_or(&[][..], Vec::as_slice);
        let named = first.zip(constants.first());
        let calls = Calls {
            some_owner: first.is_some(),
            several_owners: second.is_some(),
            one_constant: constants.len() == 1,
            ends_with_its_name: named
                .is_some_and(|(owner, constant)| owner.ends_with(&format!("::{}", constant.name))),
        };
        Ok((calls.decide()?, constants.first()))
    }
}

/// What a name designates and how it was found, or why it designates nothing.
type Decided = Result<(Declaration, MatchMode), Reason>;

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
) -> Result<Vec<(SearchResult, MatchMode)>, String> {
    let mut ids: HashMap<&str, Vec<String>> = HashMap::new();
    for (d, _) in &proven {
        ids.entry(d.label).or_default().push(d.id.clone());
    }
    let memberships: HashMap<&str, Memberships> = ids
        .into_iter()
        .map(|(label, ids)| Ok((label, Memberships::load(store, label, Some(&ids))?)))
        .collect::<Result<_, String>>()?;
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
    Ok(proven.into_iter().map(|(d, mode)| (hit(d), mode)).collect())
}

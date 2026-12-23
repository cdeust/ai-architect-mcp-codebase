// doc_claims::symbols: existence and declared-visibility claims.
//
// A subject is either file-qualified (`src/lib.rs::TaskSet::new`, the graph's
// own qualified-name form) and must match exactly, or written the way a README
// writes it (`TaskSet::new`, `response_of`) and matches every symbol whose
// qualified name ends in `::<subject>`. `#[cfg]` twins (issue #353) match
// through their plain name. The lookup never falls back to a fuzzy match: a
// symbol of another file is not evidence about this one.

use serde_json::{json, Value};

use super::graph::Graph;
use super::repo_files::RepoFiles;
use super::{graph_evidence, repo_evidence, Outcome, Verdict};
use crate::decisions::doc_claims::{
    Access, Declaration, Declarations, Existence, Name, Ruling, Subject, Trace,
};
use crate::decisions::over_limit;
use crate::graph_store::cypher_str;
use crate::search::SEARCHABLE_LABELS;

/// Every label a symbol claim can name.
pub(super) const ANY_SYMBOL: &[&str] = SEARCHABLE_LABELS;

/// The labels whose nodes carry a declared `visibility` (graph_store::ddl).
const VISIBILITY_LABELS: [&str; 5] = ["Function", "Method", "Struct", "Enum", "Trait"];

/// A graph node the subject names.
#[derive(Debug, Clone)]
pub(super) struct Candidate {
    pub id: String,
    /// The qualified name with every `#cfg(..)` twin suffix removed.
    pub plain: String,
    pub label: &'static str,
    pub visibility: String,
    pub language: String,
    pub trait_name: String,
    pub start_line: u64,
}

/// The nodes a subject names, with the queries that found them.
pub(super) struct Lookup {
    pub candidates: Vec<Candidate>,
    pub evidence: Vec<Value>,
}

impl Lookup {
    /// The distinct plain qualified names: twins of one item count once.
    pub(super) fn distinct_items(&self) -> Vec<&str> {
        let mut plains: Vec<&str> = self.candidates.iter().map(|c| c.plain.as_str()).collect();
        plains.sort_unstable();
        plains.dedup();
        plains
    }
}

/// `src/lib.rs::x` names its file; `Type::x` and `x` do not.
pub(super) fn file_qualified(subject: &str) -> bool {
    subject
        .find("::")
        .is_some_and(|i| subject[..i].contains('.'))
}

/// What `subject` names, if `matches` things have its name.
pub(super) fn name_of(subject: &str, matches: usize) -> Result<Subject, String> {
    let name = Name {
        given: !subject.trim().is_empty(),
        some_match: matches > 0,
        several_match: matches > 1,
    };
    name.decide()
}

pub(super) fn unnamed() -> Outcome {
    Outcome::not_verifiable("subject_empty", Vec::new())
}

pub(super) fn query_failed(error: &str, evidence: Vec<Value>) -> Outcome {
    Outcome::not_verifiable(format!("graph_query_failed: {error}"), evidence)
}

/// The outcome for a subject no node matches: `not_verifiable` when its file
/// is outside the indexed graph, else `not_found`, never `contradicted`.
pub(super) fn absent(
    graph: &Graph,
    subject: &str,
    mut evidence: Vec<Value>,
) -> Result<Outcome, String> {
    let absence = graph.absence(subject)?;
    let trace = Trace {
        undecidable: absence.uncovered.is_some(),
        ..Trace::default()
    };
    if trace.decide()? == Existence::Undecided {
        let uncovered = absence.uncovered.clone();
        return Ok(Outcome::new(Verdict::NotVerifiable, uncovered, evidence));
    }
    let (did_you_mean, total) = match &absence.resolved {
        Ok(qn) => (vec![qn.clone()], 1),
        Err(miss) => (miss.did_you_mean.clone(), miss.candidates_total),
    };
    evidence.push(json!({
        "source": "graph", "did_you_mean": did_you_mean, "did_you_mean_total": total,
    }));
    Ok(Outcome::new(
        Verdict::NotFound,
        Some(
            "absent_from_graph: no node has this name; absence from the graph is not proof of \
             absence from the code (macro output and unsupported languages are not indexed)"
                .into(),
        ),
        evidence,
    ))
}

pub(super) fn symbol_exists(
    graph: &Graph,
    subject: &str,
    labels: &[&'static str],
) -> Result<Outcome, String> {
    if name_of(subject, 0)? == Subject::Unnamed {
        return Ok(unnamed());
    }
    let found = match graph.lookup(subject, labels) {
        Ok(found) => found,
        Err(e) => return Ok(query_failed(&e, Vec::new())),
    };
    let trace = Trace {
        in_graph: !found.candidates.is_empty(),
        ..Trace::default()
    };
    match trace.decide()? {
        Existence::Exists => Ok(Outcome::new(Verdict::Supported, None, found.evidence)),
        Existence::NotFound | Existence::Undecided => absent(graph, subject, found.evidence),
    }
}

pub(super) fn file_exists(
    graph: &Graph,
    files: &RepoFiles,
    subject: &str,
) -> Result<Outcome, String> {
    if name_of(subject, 0)? == Subject::Unnamed {
        return Ok(unnamed());
    }
    let s = cypher_str(subject);
    let query =
        format!("MATCH (f:File) WHERE f.id = {s} OR f.path = {s} RETURN f.id ORDER BY f.id");
    let ids = match graph.files_at(subject) {
        Ok(ids) => ids,
        Err(e) => return Ok(query_failed(&e, Vec::new())),
    };
    let mut evidence = vec![graph_evidence(&query, json!({ "files": ids }))];
    let mut trace = Trace {
        in_graph: !ids.is_empty(),
        ..Trace::default()
    };
    // The graph's word is enough, so the disk is asked only without it.
    let mut refused = String::new();
    if !trace.in_graph {
        match files.exists(subject) {
            Ok(is_there) => trace.in_repository = is_there,
            Err(e) => {
                trace.undecidable = true;
                refused = format!("subject_path_refused: {}", e.0);
            }
        }
    }
    if trace.in_repository {
        let note = "a regular file under repo_root; not in the graph (a language it does not \
                    parse, or excluded from indexing)";
        evidence.push(repo_evidence(subject, json!(note)));
    }
    Ok(match trace.decide()? {
        Existence::Exists => Outcome::new(Verdict::Supported, None, evidence),
        Existence::NotFound => Outcome::new(
            Verdict::NotFound,
            Some("absent: neither the graph nor repo_root holds this file".into()),
            evidence,
        ),
        Existence::Undecided => Outcome::not_verifiable(refused, evidence),
    })
}

/// What one candidate's declaration says about `pub`, and the reason if it isn't
/// public.
fn declared(c: &Candidate) -> Result<(Access, String), String> {
    let word = c.visibility.as_str();
    let declaration = Declaration {
        kind_has_access: VISIBILITY_LABELS.contains(&c.label),
        language_read: c.language == "rust",
        bare_pub: word == "pub",
        restricted_pub: word.starts_with("pub("),
        no_word: word.is_empty(),
        method: c.label == "Method",
        of_trait: !c.trait_name.is_empty(),
    };
    let access = declaration.decide()?;
    let reason = match access {
        Access::Public => String::new(),
        Access::Restricted => format!("declared `{word}`"),
        Access::Private => "declared without `pub`: private to its module".into(),
        Access::KindSilent => format!(
            "no_visibility_recorded: the graph records no visibility for a {}",
            c.label
        ),
        Access::LanguageUnread => format!(
            "visibility_not_checked_for_language: '{}'; this version reads Rust declarations only",
            c.language
        ),
        Access::OfTrait => format!(
            "trait_method: a method of `impl {} for ..` has the trait's visibility",
            c.trait_name
        ),
        Access::EitherWay => "method_without_modifier: private in an inherent impl, public in a \
                              trait declaration; the graph does not tell the two apart"
            .into(),
        Access::WordUnknown => format!("unrecognised_visibility: '{word}'"),
    };
    Ok((access, reason))
}

fn visibility_evidence(c: &Candidate) -> Value {
    graph_evidence(
        &format!(
            "MATCH (n:{}) WHERE n.id = {} RETURN n.visibility",
            c.label,
            cypher_str(&c.id)
        ),
        json!({ "id": c.id, "visibility": c.visibility, "language": c.language }),
    )
}

/// What the declarations of one item say together, and why.
fn rule_on_access(candidates: &[Candidate]) -> Result<(Ruling, Option<String>), String> {
    let twins: Vec<(Access, String)> = candidates.iter().map(declared).collect::<Result<_, _>>()?;
    let is_public = |it: Access| it == Access::Public;
    let is_not_public = |it: Access| matches!(it, Access::Restricted | Access::Private);
    let is_unknown = |it: Access| !is_public(it) && !is_not_public(it);
    let some = |says: &dyn Fn(Access) -> bool| {
        let said: Vec<bool> = twins.iter().map(|it| says(it.0)).collect();
        over_limit(0, &said)
    };
    let declarations = Declarations {
        some_public: some(&is_public),
        some_not_public: some(&is_not_public),
        some_unknown: some(&is_unknown),
    };
    let first = |says: &dyn Fn(Access) -> bool| {
        let twin = twins.iter().find(|it| says(it.0));
        twin.map(|(_, reason)| reason.clone())
    };
    let ruling = declarations.decide()?;
    let reason = match ruling {
        Ruling::Supported => None,
        Ruling::Contradicted => first(&is_not_public),
        Ruling::TwinsDisagree => {
            Some("twins_disagree: the #[cfg] twins of this item differ in visibility".into())
        }
        _ => first(&is_unknown),
    };
    Ok((ruling, reason))
}

/// `is_public`: the item is declared with a bare `pub`. Whether the crate root
/// re-exports it is not checked, and the evidence says so.
pub(super) fn is_public(graph: &Graph, subject: &str) -> Result<Outcome, String> {
    if name_of(subject, 0)? == Subject::Unnamed {
        return Ok(unnamed());
    }
    let found = match graph.lookup(subject, ANY_SYMBOL) {
        Ok(found) => found,
        Err(e) => return Ok(query_failed(&e, Vec::new())),
    };
    let items = found.distinct_items().len();
    match name_of(subject, items)? {
        Subject::Unnamed => return Ok(unnamed()),
        Subject::Absent => return absent(graph, subject, found.evidence),
        Subject::Ambiguous => {
            let reason =
                format!("ambiguous_subject: {items} items match; name one by its qualified name");
            return Ok(Outcome::not_verifiable(reason, found.evidence));
        }
        Subject::One => {}
    }
    let mut evidence = found.evidence;
    evidence.extend(found.candidates.iter().map(visibility_evidence));
    let (ruling, reason) = rule_on_access(&found.candidates)?;
    if ruling == Ruling::Supported {
        evidence.push(json!({ "source": "graph", "note":
            "declared `pub`; whether the crate root re-exports it is not checked" }));
    }
    Ok(Outcome::of(ruling, reason, evidence))
}

#[cfg(test)]
#[path = "symbols_tests.rs"]
mod tests;

//! clustering::impact_value_reads: whether a call that names nothing may reach a target (ADR-0068).
//!
//! `T[i]()`, `f()` on a parameter or `m.invoke(o)` leave a call site that names no function, so no count of the sites
//! that name the target can include it. Lowering every answer of a graph that holds one such site would lower nearly
//! all of them. What tells the targets apart is the function: a call reaches it through a value only if some file read
//! its name as a value first (`parser::value_reads`).

use std::collections::{BTreeSet, HashMap};

use super::impact_facts::{bare_name, ImpactFacts};
use super::impact_sites::SiteGroup;
use crate::graph_store::{GraphStore, NODE_FUNCTION, NODE_METHOD};
use crate::language_provider::extract_file_prefix_or_self;
use crate::parser::{Language, SWIFT_ONLY};

/// How many files a reason writes out. source: the lists of `epistemic_reasons` stay a line long; the count is whole.
const FILES_IN_A_REASON: usize = 5;

/// What the files of the graph read as values among the names of the targets.
pub(super) enum ValueReads {
    /// `(file, name as read)`, by bare name.
    Known(HashMap<String, Vec<(String, String)>>),
    /// The graph was written before the names were kept.
    NotRecorded,
}

impl ValueReads {
    pub(super) fn load(store: &GraphStore, bares: &[String]) -> Result<Self, String> {
        if !store.has_value_reads()? {
            return Ok(Self::NotRecorded);
        }
        let mut by_name: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for (file, name) in store.value_reads_of(bares)? {
            by_name
                .entry(crate::bridge::last_segment(&name).to_string())
                .or_default()
                .push((file, name));
        }
        Ok(Self::Known(by_name))
    }
}

/// `Some(reason)` when a file reads the name of the target, a function or a method, as a value.
pub(super) fn handed_over_reason(
    facts: &ImpactFacts<'_>,
    target: &str,
) -> Result<Option<String>, String> {
    let Some((label, id)) = facts.callable(target) else {
        return Ok(None);
    };
    let ValueReads::Known(by_name) = &facts.value_reads else {
        return Ok(Some(
            "this graph does not say which files read the name of a function as a value, so a call through a \
             variable, a table or reflection may be missing; index with full: true to record it"
                .to_string(),
        ));
    };
    let file = extract_file_prefix_or_self(id);
    let family = extension_family(&file);
    // `CALL 'name'` runs a function of these languages as well, by the conventions of C (ADR-0070).
    let is_open_to_cobol = matches!(family, Some(Language::C | Language::Rust | Language::Go));
    let is_swift = language_of(&file) == Some(Language::Swift);
    let reads = by_name.get(&bare_name(target)).into_iter().flatten();
    let mut files: BTreeSet<&str> = BTreeSet::new();
    let reads = reads.filter(|(file, name)| {
        let is_family = extension_family(file) == family
            || is_open_to_cobol && language_of(file) == Some(Language::Cobol);
        is_family && (is_swift || !name.starts_with(SWIFT_ONLY))
    });
    for (file, name) in reads {
        if can_be(facts, target, label == NODE_METHOD, name)? {
            files.insert(file);
        }
    }
    if files.is_empty() {
        let is_reached = is_open_to_cobol && facts.cobol_calls_by_value()?;
        return Ok(is_reached.then(|| {
            "a COBOL file of this graph runs a program whose name is data, which can come from a record: it may be this \
             function"
                .to_string()
        }));
    }
    let count = files.len();
    let mut listed: Vec<&str> = files.into_iter().take(FILES_IN_A_REASON).collect();
    if count > listed.len() {
        listed.push("...");
    }
    Ok(Some(format!(
        "{count} file(s) read this name as a value without calling it ({}): a call through a variable, a table or \
         reflection names no function, and may reach this one",
        listed.join(", ")
    )))
}

/// Whether a name as a file reads it can be the target.
fn can_be(
    facts: &ImpactFacts<'_>,
    target: &str,
    is_method: bool,
    name: &str,
) -> Result<bool, String> {
    match name.rsplit_once("::") {
        // A method is reached through its object or its type, never by its name alone. Behind a dot stands an object or a
        // module, so a function can be named there as well.
        None => Ok(!is_method || name.starts_with(['.', '@'])),
        Some((owner, _)) if !is_method => Ok(!facts.repo_types()?.is_a_type(owner)),
        Some(_) => {
            // The rule that says which type the path of a call names.
            let path = SiteGroup {
                named: name.to_string(),
                language: Language::Rust.as_str().to_string(),
                ..SiteGroup::default()
            };
            let filter = facts.other_owner_filter(target)?;
            Ok(!filter.is_some_and(|filter| filter.excludes(&path)))
        }
    }
}

/// See [`ImpactFacts::cobol_calls_by_value`].
pub(super) fn has_a_cobol_call_by_value(store: &GraphStore) -> Result<bool, String> {
    let query =
        "MATCH (s:CallSite) WHERE s.language = 'cobol' AND s.callee_shape = 'call_by_value' \
                 RETURN s.id LIMIT 1";
    Ok(!store.held_rows(query, Vec::new())?.is_empty())
}

/// The languages whose files can name a function of each other, by one of them.
fn extension_family(file: &str) -> Option<Language> {
    Some(match language_of(file)? {
        Language::C | Language::Cpp | Language::ObjC | Language::Swift => Language::C,
        Language::Java | Language::Kotlin => Language::Java,
        alone => alone,
    })
}

fn language_of(file: &str) -> Option<Language> {
    Language::from_extension(file.rsplit('.').next().unwrap_or(""))
}

/// The bare names of the targets that a call can reach.
pub(super) fn callable_names<'a>(
    targets: impl Iterator<Item = (&'a String, &'a Vec<(&'static str, String)>)>,
) -> Vec<String> {
    let is_callable = |(label, _): &(&str, String)| is_callable(label);
    let named = targets.filter(|(_, nodes)| nodes.iter().any(is_callable));
    let names: BTreeSet<String> = named.map(|(target, _)| bare_name(target)).collect();
    names.into_iter().collect()
}

pub(super) fn is_callable(label: &str) -> bool {
    matches!(label, NODE_FUNCTION | NODE_METHOD)
}

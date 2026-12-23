// prd_validator::verdict — the claim-verdict cluster from issue #13's fix:
// classifying a resolved-or-not claim into Resolved / Hallucinated /
// Unverifiable / Absent (issue #450) / Unscored, and the graph lookups it
// depends on.
//
// Split out of prd_validator::mod so the "is this claim real, hallucinated,
// or simply unverifiable" question lives in one small, reviewable place
// (coding-standards §4.1/§4.2 — prd_validator.rs was 929 lines before this
// split). Shared by `axis_symbol` (finding severity) and `mod::validate_prd`
// (summary counters) so the two never diverge on what counts as
// "hallucinated".

use super::{ClaimOrigin, ResolvedClaim};
use crate::decisions::prd_claim::{Cited, Claim, Cover, Name, Route, Sight};
use crate::graph_store::{strings, GraphStore, CFG_GATE_LABELS};
use crate::language_provider::ALL_EXTENSIONS;
use crate::search::strip_leading_path_component;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

// `Unscored` covers claims outside the structured-modify gate (change_kind
// `add`/`unknown`, or regex-fallback tokens that are not `Absent`) —
// unchanged pre-existing behavior: they were never critical findings and are
// not counted as hallucinated in the summary either (see issue #13
// discussion; regex fallback gets its own "info" finding via
// `emit_unresolved_info`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ClaimVerdict {
    /// resolved_qn was Some — not a candidate for this axis at all.
    Resolved,
    /// Symbol absent from a file the indexer actually covers: a real claim
    /// the graph can refute. Critical finding.
    Hallucinated,
    /// Symbol absent, but its file is outside indexer coverage (unsupported
    /// language extension, or no File node at all despite an indexed-looking
    /// extension — pruned, filtered, or never walked). The graph cannot
    /// confirm or refute the claim. Info finding, not counted as hallucinated.
    Unverifiable(String),
    /// Regex fallback only (issue #450): a backticked token that resolves to
    /// nothing AND whose leaf names no code symbol of any kind (Function,
    /// Method, Struct, Enum, Variant, Trait, Field, Module, Constant,
    /// TypeAlias — `CFG_GATE_LABELS`) — the shape of a fabricated class. Without the stage-5 contract its
    /// change_kind is unknown (it may be a symbol the PRD adds, or an
    /// external name), so it is a warning, not a critical hallucination.
    /// A token whose name does exist (only its qualification failed) stays
    /// `Unscored`: the graph shows the PRD is talking about something real.
    /// So does a token whose leaf is not an identifier, or whose existence
    /// probe failed: neither proves anything is missing.
    Absent,
    /// Outside the structured-modify gate — not evaluated by this axis.
    Unscored,
}

pub(super) fn classify_unresolved(
    store: &GraphStore,
    resolved: &[ResolvedClaim],
) -> Result<Vec<ClaimVerdict>, String> {
    let open = resolved.iter().filter(|r| r.resolved.is_err());
    let tokens: Vec<&str> = open.map(|r| r.claim.token.as_str()).collect();
    let names = names_held(store, tokens.iter().map(|token| leaf(token)).collect());
    let files = files_held(store, &tokens)?;
    let verdict = |r| classify_one(r, names.as_ref(), &files);
    resolved.iter().map(verdict).collect()
}

fn leaf(token: &str) -> &str {
    token.rsplit("::").next().unwrap_or(token)
}

/// `names` holds the leaf names the graph knows, and is `None` when a probe failed.
fn classify_one(
    r: &ResolvedClaim,
    names: Option<&HashSet<String>>,
    files: &HashSet<String>,
) -> Result<ClaimVerdict, String> {
    let claim = Claim {
        is_resolved: r.resolved.is_ok(),
        backticked: r.claim.origin == ClaimOrigin::Backticked,
        is_there_already: matches!(r.claim.change_kind.as_str(), "modify" | "remove" | "rename"),
    };
    Ok(match claim.decide()? {
        Route::Resolved => ClaimVerdict::Resolved,
        Route::ByName => classify_name(r, names)?,
        Route::ByFile => match uncovered(&r.claim.token, files)? {
            Some(reason) => ClaimVerdict::Unverifiable(reason),
            None => ClaimVerdict::Hallucinated,
        },
        Route::Unsettled => ClaimVerdict::Unscored,
    })
}

/// A bare or `A::B` token carries no file path, so the only question is whether any code symbol bears its leaf
/// name. The extractor accepts any `[A-Za-z0-9_:]` run, so `Tool::` (an empty leaf) or `localhost:8080` reach
/// here: neither is a symbol name (PR #487 review).
fn classify_name(
    r: &ResolvedClaim,
    names: Option<&HashSet<String>>,
) -> Result<ClaimVerdict, String> {
    let leaf = leaf(&r.claim.token);
    let name = Name {
        is_a_name: is_identifier(leaf),
        has_a_near_name: !r.did_you_mean().is_empty(),
        was_looked_up: names.is_some(),
        is_known: names.is_some_and(|names| names.contains(leaf)),
    };
    Ok(match name.decide()? {
        Sight::Absent => ClaimVerdict::Absent,
        Sight::Unscored => ClaimVerdict::Unscored,
    })
}

// A claimed qualified_name follows `<file_path>::name[::name...]` — file_path
// up to the FIRST `::`, with the rest naming a possibly-nested symbol
// (method, nested module). source: tests/corpus_full.rs::file_id_of, whose
// doc comment cites the authoritative convention from parser/mod.rs::qual;
// the same first-`::` split search::resolve_qualified_name's layer-2
// strip-prefix retry relies on. Splitting on the LAST `::` instead would
// mis-extract the file_path of any multi-segment QN (e.g.
// `src/foo.rs::MyStruct::new` -> wrongly "src/foo.rs::MyStruct"), routing
// real hallucinations into Unverifiable. Returns None when the token
// carries no file prefix at all (a bare identifier) — those cannot be
// checked against file coverage and are conservatively treated as
// verifiable-and-absent (Hallucinated), preserving pre-existing behavior
// for tokens without path context.
fn claim_file_path(token: &str) -> Option<&str> {
    let idx = token.find("::")?;
    let file_path = &token[..idx];
    if file_path.contains('.') {
        Some(file_path)
    } else {
        None
    }
}

// source: issue #13 — a claim's file may be unverifiable for two distinct
// reasons, both meaning "the indexer never produced a File node here":
//   1. The extension isn't in language_provider::ALL_EXTENSIONS at all — the
//      indexer has no parser for it (e.g. bash `.sh`).
//   2. The extension IS supported, but no File node exists for this path —
//      the file was pruned (dependency scope), excluded by a language
//      filter, or simply never walked. Same observable effect: unverifiable.
// Distinguished only in the message text; both return Some(reason).

/// Why each token can't be verified, if it can't, in one read of the graph.
pub(crate) fn unverifiable_reasons(
    store: &GraphStore,
    tokens: &[&str],
) -> Result<Vec<Option<String>>, String> {
    let files = files_held(store, tokens)?;
    tokens
        .iter()
        .map(|token| uncovered(token, &files))
        .collect()
}

/// The files a claim may name: the path as claimed, and the parser's stripped-leading-path-component form (the
/// same retry search::resolve_qualified_names performs at layer 2 — the indexer strips a leading `src/`-style
/// component when building qualified_names, so a claim like `src/main.rs::foo` must be checked against `main.rs`
/// too before concluding the file is unindexed).
fn claimed_files(token: &str) -> impl Iterator<Item = String> {
    let stripped = strip_leading_path_component(token);
    let stripped = stripped.and_then(|token| claim_file_path(&token).map(String::from));
    let claimed = claim_file_path(token).map(String::from);
    claimed.into_iter().chain(stripped)
}

fn uncovered(token: &str, files: &HashSet<String>) -> Result<Option<String>, String> {
    let path = claim_file_path(token);
    let ext = path.and_then(|path| Path::new(path).extension()?.to_str());
    let cited = Cited {
        names_a_file: path.is_some(),
        has_no_parser: ext.is_some_and(|ext| !ALL_EXTENSIONS.contains(&ext)),
        is_indexed: claimed_files(token).any(|path| files.contains(&path)),
    };
    let (path, ext) = (path.unwrap_or_default(), ext.unwrap_or_default());
    Ok(match cited.decide()? {
        Cover::Contradicted => None,
        Cover::NoParser => Some(format!(
            "language not indexed: '.{ext}' has no parser (file '{path}')"
        )),
        Cover::NotIndexed => Some(format!(
            "file not present in the indexed graph: '{path}' \
             (outside indexed scope, or excluded by a language/dependency filter)"
        )),
    })
}

// A symbol name as every indexed language spells one: a letter or `_`, then
// letters, digits or `_`.
fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

// Those of `leaves` that name a code symbol, or `None` when a probe failed.
// Deliberately NOT search::name_lookup's `did_you_mean` list: that one covers only
// SEARCHABLE_LABELS and drops query errors, so a backticked enum variant or
// struct field (Variant/Field nodes) would read as absent, and so would any
// name whose lookup errored (PR #487 review). CFG_GATE_LABELS is the set of
// labels that are named code symbols; every one has a `name` column, which
// verdict_tests::test_names_held_probes_every_label_and_reports_failure
// pins (a label without one would make every probe fail, i.e. `None`).
fn names_held(store: &GraphStore, leaves: BTreeSet<&str>) -> Option<HashSet<String>> {
    let leaves: Vec<String> = leaves.into_iter().map(String::from).collect();
    let mut held = HashSet::new();
    for label in CFG_GATE_LABELS {
        let query = format!("MATCH (n:{label}) WHERE n.name IN $names RETURN DISTINCT n.name");
        let params = vec![("names", strings(&leaves))];
        let found = store.query_prepared_params(&query, params).ok()?;
        held.extend(found.rows.into_iter().flatten());
    }
    Some(held)
}

/// Those of the files the tokens may name that the graph holds. The paths come from PRD text, so they go to the
/// engine as a parameter and never into the query (M1 fix precedent in git_diff.rs).
fn files_held(store: &GraphStore, tokens: &[&str]) -> Result<HashSet<String>, String> {
    let claimed: BTreeSet<String> = tokens.iter().flat_map(|t| claimed_files(t)).collect();
    if claimed.is_empty() {
        return Ok(HashSet::new());
    }
    let paths: Vec<String> = claimed.into_iter().collect();
    let query = "MATCH (f:File) WHERE f.path IN $paths RETURN f.path";
    let found = store.query_prepared_params(query, vec![("paths", strings(&paths))])?;
    Ok(found.rows.into_iter().flatten().collect())
}

// ---------------------------------------------------------------------------
// Tests — pure helpers plus the adversarial-input regression for
// files_held.
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "verdict_tests.rs"]
mod tests;

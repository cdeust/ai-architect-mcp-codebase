//! security_gates::gates — the five gates (S1..S5).
//!
//! Each gate asks `facts` what the graph says of a symbol, reads what that
//! amounts to from `src/decisions/security_gates.tsv`, and words the flag. The
//! table's name for a finding begins with its severity. The marks of unsafe code
//! stay unset where the graph has no column for them: `rattle/security_gates`
//! proves that they change nothing then.

use serde_json::{json, Value};

use super::facts::Facts;
use super::{SecurityFlag, AUTH_CRITICAL_PATTERNS};
use crate::decisions::security_gates::{Coverage, Finding, Imports, Marks, Neighbours, Surface};
use crate::decisions::{over_limit, Answer};

use super::coverage::{LANGUAGE_NOT_RECORDED, UNSAFE_CHECKED_LANGUAGES};

/// The flag of a finding, or `None` if the gate found nothing.
pub(super) fn flag(
    (gate, finding): (&str, Finding),
    symbol: &str,
    message: String,
    details: Value,
) -> Option<SecurityFlag> {
    let severity = finding.severity()?;
    Some(SecurityFlag {
        gate: gate.into(),
        severity: severity.into(),
        symbol: symbol.into(),
        message,
        details,
    })
}

impl Finding {
    /// What the table's name for the finding begins with.
    fn severity(self) -> Option<&'static str> {
        let (name, _) = Self::NAMES.iter().find(|(_, finding)| *finding == self)?;
        let severity = name.split(':').next()?;
        (self != Self::Nothing).then_some(severity)
    }
}

/// Runs the five gates on a symbol of the graph.
pub(super) fn run_gates(facts: &Facts, symbol: &str) -> Result<Vec<SecurityFlag>, String> {
    let flags = [
        auth_critical_touch(facts, symbol)?,
        unsafe_symbol(facts, symbol)?,
        public_api_change(facts, symbol)?,
        unresolved_imports(facts, symbol)?,
        test_coverage_gap(facts, symbol)?,
    ];
    Ok(flags.into_iter().flatten().collect())
}

/// S1.
fn auth_critical_touch(facts: &Facts, symbol: &str) -> Result<Option<SecurityFlag>, String> {
    let community = facts.communities.get(symbol);
    let neighbours = Neighbours {
        shares_community: community.is_some_and(|it| facts.auth_communities.contains(it)),
    };
    let community = community.map_or("", String::as_str);
    Ok(flag(
        ("auth_critical_touch", neighbours.decide()?),
        symbol,
        format!("changed symbol shares community '{community}' with auth-critical symbols"),
        json!({ "community_id": community, "auth_patterns": AUTH_CRITICAL_PATTERNS }),
    ))
}

/// S2. The Rust walker marks `Function` and `Method` nodes, both for an `unsafe
/// fn` and for one that has an `unsafe { ... }` block. A check that did not run
/// is a flag too (issue #450). source: stages/stage-8.md §4.2 and §7 Q1.
fn unsafe_symbol(facts: &Facts, symbol: &str) -> Result<Option<SecurityFlag>, String> {
    let language = facts.languages.get(symbol);
    let shown = language.map_or(LANGUAGE_NOT_RECORDED, String::as_str);
    let found = facts.unsafe_marks.get(symbol);
    let marked: Vec<bool> = found.into_iter().flatten().copied().collect();
    let marks = Marks {
        language_checked: UNSAFE_CHECKED_LANGUAGES.contains(&shown),
        marks_recorded: facts.records_unsafe,
        callable: found.is_some(),
        marked_unsafe: over_limit(0, &marked),
    };
    let finding = marks.decide()?;
    let (message, reason) = word_unsafe(finding, shown);
    let mut details = json!({
        "skipped": reason.is_some(),
        "language": language,
        "checked_languages": UNSAFE_CHECKED_LANGUAGES,
    });
    match reason {
        Some(reason) => details["reason"] = json!(reason),
        None => details["is_unsafe"] = json!(marks.marked_unsafe),
    }
    Ok(flag(("unsafe_symbol", finding), symbol, message, details))
}

/// The message of S2, and why the check did not run if it did not.
fn word_unsafe(finding: Finding, language: &str) -> (String, Option<&'static str>) {
    match finding {
        Finding::LanguageNotChecked => (
            format!(
                "unsafe-code check not run on this symbol (language: {language}): no parser \
                 records is_unsafe for this language yet (checked: {UNSAFE_CHECKED_LANGUAGES:?}; \
                 see stages/stage-8.md §7 Q1)"
            ),
            Some("parser_missing_is_unsafe"),
        ),
        Finding::MarksNotRecorded => (
            format!(
                "unsafe-code check skipped on {language} symbol: graph lacks the `is_unsafe` \
                 column (re-index with a current server)"
            ),
            Some("graph_missing_is_unsafe"),
        ),
        Finding::NotCallable => (
            format!(
                "unsafe-code check skipped on non-callable {language} symbol: `is_unsafe` is \
                 recorded on Function/Method nodes only"
            ),
            Some("symbol_kind_missing_is_unsafe"),
        ),
        _ => (
            format!("changed {language} symbol is marked `unsafe` or contains an `unsafe` block"),
            None,
        ),
    }
}

/// S3. The list of changed symbols doesn't say whether one was removed or
/// renamed, so that the finding is a warning.
fn public_api_change(facts: &Facts, symbol: &str) -> Result<Option<SecurityFlag>, String> {
    let visibility = facts.visibilities.get(symbol);
    let file_path = facts.defining_files.get(symbol);
    let surface = Surface {
        declared_pub: visibility.is_some_and(|it| it == "pub"),
        defined_by_file: file_path.is_some(),
    };
    Ok(flag(
        ("public_api_change", surface.decide()?),
        symbol,
        "touches a crate-root public API symbol — downstream consumers may break".into(),
        json!({ "visibility": "pub", "parent_label": "File", "file_path": file_path }),
    ))
}

/// S4.
fn unresolved_imports(facts: &Facts, symbol: &str) -> Result<Option<SecurityFlag>, String> {
    let file_path = facts.import_files.get(symbol);
    let count = file_path.and_then(|it| facts.unresolved_imports.get(it));
    let count = count.copied().unwrap_or_default();
    let imports = Imports {
        file_known: file_path.is_some(),
        marks_recorded: facts.records_imports,
        some_unresolved: count > 0,
        several_unresolved: count > 1,
    };
    let finding = imports.decide()?;
    let (message, details) = match finding {
        Finding::FileUnknown => (
            "unresolved-import check unavailable: source file not identified".to_string(),
            json!({ "skipped": true, "reason": "source_file_unavailable" }),
        ),
        Finding::MarksNotRecorded => (
            "unresolved-import check skipped: graph lacks the `is_resolved` column of its imports \
             (re-index with a current server)"
                .to_string(),
            json!({ "skipped": true, "reason": "graph_missing_is_resolved" }),
        ),
        _ => (
            format!("{count} unresolved import(s) in the changed symbol's file"),
            json!({ "file_path": file_path, "unresolved_count": count }),
        ),
    };
    Ok(flag(
        ("unresolved_imports", finding),
        symbol,
        message,
        details,
    ))
}

/// S5.
fn test_coverage_gap(facts: &Facts, symbol: &str) -> Result<Option<SecurityFlag>, String> {
    let processes = facts.test_processes.get(symbol);
    let coverage = Coverage {
        reached_by_test: processes.is_some_and(|&count| count > 0),
    };
    Ok(flag(
        ("test_coverage_gap", coverage.decide()?),
        symbol,
        "no ParticipatesIn path from any test-entry process — structural coverage gap".into(),
        json!({ "test_processes_reaching_symbol": 0 }),
    ))
}

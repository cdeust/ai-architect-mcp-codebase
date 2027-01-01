//! How often an answer about the callers of a symbol was right, where a compiler judged it (ADR-0072).
//!
//! No static analysis decides the callers of a program in general (Rice, 1953), so no label of this server says that a
//! list is complete. What can be given is a frequency: how many of the answers with the same label, over projects that
//! served no rule, the compiler found right. A language that no compiler judged has none, and the answer says so.

use serde_json::{json, Value};
use std::path::Path;

const TABLE: &str = include_str!("measured_rates.tsv");

/// One row of the table: the answers of one language that carry one label.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rate {
    language: &'static str,
    boundary: &'static str,
    answers: u32,
    wrong: u32,
    /// The lower bound of the share of right answers at 95 %, the errors of one project held to go together.
    at_least: f64,
    projects: u32,
    judge: &'static str,
    measured_on: &'static str,
}

impl Rate {
    fn read(line: &'static str) -> Option<Self> {
        let mut cells = line.split('\t');
        let rate = Self {
            language: cells.next()?,
            boundary: cells.next()?,
            answers: cells.next()?.parse().ok()?,
            wrong: cells.next()?.parse().ok()?,
            at_least: cells.next()?.parse().ok()?,
            projects: cells.next()?.parse().ok()?,
            judge: cells.next()?,
            measured_on: cells.next()?,
        };
        cells.next().is_none().then_some(rate)
    }

    fn right(&self) -> f64 {
        share(self.answers - self.wrong, self.answers)
    }
}

/// Four decimals, never rounded up: 99,999 of 100,000 is no 1.
// source: policy value; the counts stand beside it.
fn share(part: u32, whole: u32) -> f64 {
    (u64::from(part) * 10_000 / u64::from(whole)) as f64 / 10_000.0
}

fn rates() -> impl Iterator<Item = Rate> {
    let rows = TABLE.lines().filter(|line| !line.starts_with('#'));
    rows.filter_map(Rate::read)
}

/// What an answer is about, as far as the measure goes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Judged<'a> {
    pub(crate) qualified_name: &'a str,
    /// Only methods and constructors were asked about.
    pub(crate) is_callable: bool,
    /// The pass that was measured resolved this graph, and no other repository adds a doubt.
    pub(crate) is_as_measured: bool,
}

/// The `completeness_probability` of an answer with the label `boundary`.
///
/// postcondition: `value` is null, with the reason, unless a row of the table speaks of such answers.
pub(crate) fn probability(of: Judged, boundary: &str) -> Value {
    let file = of.qualified_name.split("::").next().unwrap_or_default();
    let extension = Path::new(file).extension().and_then(|it| it.to_str());
    let language = extension.and_then(crate::parser::Language::from_extension);
    let Some(language) = language.map(|it| it.as_str()) else {
        return none("the target is in no language of a measure");
    };
    let mut of_language = rates().filter(|it| it.language == language).peekable();
    if of_language.peek().is_none() {
        return none(&format!(
            "no answer about {language} was compared with its compiler"
        ));
    }
    if !of.is_callable {
        return none("only answers about functions and methods were compared with the compiler");
    }
    if !of.is_as_measured {
        return none(
            "the measure holds for one repository, analyzed whole by this release: analyze it again, without \
             sibling graphs",
        );
    }
    match of_language.find(|it| it.boundary == boundary) {
        Some(rate) => given(&rate),
        None => none(&format!(
            "no answer about {language} that is '{boundary}' was compared with its compiler"
        )),
    }
}

fn none(reason: &str) -> Value {
    json!({ "value": null, "reason": reason })
}

fn given(rate: &Rate) -> Value {
    json!({
        "value": rate.right(),
        "at_least_95": rate.at_least,
        "right": rate.answers - rate.wrong,
        "judged": rate.answers,
        "projects": rate.projects,
        "judge": rate.judge,
        "measured_on": rate.measured_on,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::epistemic::Boundary;

    fn of(qualified_name: &str) -> Judged<'_> {
        Judged {
            qualified_name,
            is_callable: true,
            is_as_measured: true,
        }
    }

    #[test]
    fn every_row_is_read_and_can_be_right() {
        let written = TABLE.lines().filter(|it| !it.starts_with('#')).count();
        let rows: Vec<Rate> = rates().collect();
        assert_eq!(rows.len(), written);
        let labels = [Boundary::NoKnownGap, Boundary::LowerBound].map(Boundary::as_str);
        for row in rows {
            let language = crate::parser::Language::from_str_opt(row.language);
            assert_eq!(language.map(|it| it.as_str()), Some(row.language));
            assert!(labels.contains(&row.boundary), "{row:?}");
            assert!(0 < row.answers && row.wrong <= row.answers, "{row:?}");
            assert!(row.at_least <= row.right(), "{row:?}");
            assert!(0.0 < row.at_least && row.right() < 1.0, "{row:?}");
        }
    }

    #[test]
    fn a_method_of_java_has_the_rate_of_its_label() {
        let it = probability(of("src/A.java::A::f"), "no-known-gap");
        let (right, judged) = (
            it["right"].as_f64().unwrap(),
            it["judged"].as_f64().unwrap(),
        );
        let value = it["value"].as_f64().unwrap();
        assert!(
            value <= right / judged && right / judged - value < 0.0001,
            "{it}"
        );
        assert!(it["at_least_95"].as_f64().unwrap() <= value, "{it}");
        assert_eq!(it["judge"], "the bytecode of javac 21");
    }

    #[test]
    fn what_no_compiler_judged_has_no_number() {
        let class = Judged {
            is_callable: false,
            ..of("src/A.java::A")
        };
        let stale = Judged {
            is_as_measured: false,
            ..of("src/A.java::A::f")
        };
        for (it, word) in [
            (of("src/a.rs::f"), "rust"),
            (of("README.md"), "no language"),
            (class, "methods"),
            (stale, "analyze it again"),
        ] {
            let given = probability(it, "no-known-gap");
            assert!(given["value"].is_null(), "{given}");
            assert!(given["reason"].as_str().unwrap().contains(word), "{given}");
        }
        assert!(probability(of("A.java::A::f"), "another label")["value"].is_null());
    }

    #[test]
    fn a_share_is_never_rounded_up() {
        assert_eq!(share(99_999, 100_000), 0.9999);
        assert_eq!(share(1, 1), 1.0);
    }
}

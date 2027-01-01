// process_impact_handlers::coverage_evidence — `no-known-gap` must be earned.
//
// source: ADR-9839, measured on DYResearch/dy-wcet @ 1e93ccd on 2026-09-09.

use std::path::Path;

use serde_json::{json, Value};

use crate::decisions::graph_boundary::{Boundary, Impact};
use crate::graph_store::GraphStore;
use crate::indexer::coverage;
use crate::indexing_handlers;

/// The six gap buckets `indexing_handlers::coverage_summary` reports. Any
/// non-zero count means the index knows it did not cover something.
const GAP_BUCKETS: [&str; 6] = [
    "parse_incomplete",
    "skipped",
    "quarantined",
    "outside_build_targets",
    "unlinked_file",
    "feature_gated",
];

/// What the pass of the Java resolver says of the callers of a target (ADR-0067).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JavaPass {
    /// It did not run to its end over this graph: an earlier release wrote it, or a file changed since.
    Missing,
    /// It ended, and the target is no method: no doubt is written for it.
    OfTypes,
    /// It ended, and wrote a doubt for each method that a file which was not read in full names.
    OfMethods,
}

impl JavaPass {
    pub(crate) fn of(store: &GraphStore, is_method: bool) -> Result<Self, String> {
        Ok(match (store.has_java_pass()?, is_method) {
            (false, _) => JavaPass::Missing,
            (true, false) => JavaPass::OfTypes,
            (true, true) => JavaPass::OfMethods,
        })
    }
}

/// Settles the boundary of a `get_impact` response: `no-known-gap` needs a graph that says so of the symbol, no caller in
/// another repository, and a coverage record showing no known gap.
///
/// precondition: `out` carries `epistemic`, as the graph says of the symbol, and an `epistemic_reasons` array;
/// `graph_path` is the graph directory.
/// postcondition: `epistemic` is `no-known-gap` only when a coverage sidecar exists
/// AND reports zero gaps AND its Cargo target map is not `unknown` (issue
/// #316); a missing record appends exactly one reason naming
/// why. The record is read only when nothing else makes the answer a lower bound, which has its own reasons.
pub(crate) fn require_coverage_evidence(
    out: &mut Value,
    graph_path: &Path,
    has_foreign_callers: bool,
    java: JavaPass,
) -> Result<(), String> {
    let mut impact = Impact {
        is_lower: out["epistemic"].as_str() != Some(Boundary::NoKnownGap.as_str()),
        has_foreign_callers,
        is_covered: true,
    };
    if impact.decide()? == Boundary::NoKnownGap {
        let is_java = out["qualified_name"]
            .as_str()
            .is_some_and(crate::java_unit::is_source);
        let summary = if is_java && java != JavaPass::Missing {
            java_summary(graph_path, java == JavaPass::OfMethods)
        } else {
            indexing_handlers::coverage_summary_for_graph(graph_path)
        };
        if let Some(reason) = missing_evidence_reason(&summary) {
            impact.is_covered = false;
            if let Some(reasons) = out["epistemic_reasons"].as_array_mut() {
                reasons.push(json!(reason));
            }
        }
    }
    out["epistemic"] = json!(impact.decide()?.as_str());
    Ok(())
}

/// The coverage record without the gaps that cannot hide a call of a Java method (ADR-0067).
fn java_summary(graph_path: &Path, is_method: bool) -> Value {
    let path = graph_path.parent().map(coverage::coverage_path);
    let report = path.and_then(|it| coverage::load(&it));
    report.map_or(Value::Null, |it| {
        indexing_handlers::coverage_summary(&it.of_java_callers(is_method))
    })
}

/// `None` when the summary is positive evidence of full coverage. `Some(reason)`
/// when it is absent, reports a gap, or reports that the Cargo target map is
/// unknown (issue #316) — one reason naming every cause, so a downgrade still
/// appends exactly one.
fn missing_evidence_reason(summary: &Value) -> Option<String> {
    if summary.is_null() {
        return Some(
            "this graph carries no coverage record, so completeness cannot be \
             established; `no-known-gap` would rest on the absence of a signal rather \
             than on a signal. Re-index to generate one."
                .to_string(),
        );
    }
    let causes: Vec<String> = [gap_reason(summary), unknown_target_map_reason(summary)]
        .into_iter()
        .flatten()
        .collect();
    if causes.is_empty() {
        return None;
    }
    Some(causes.join(" "))
}

/// The reason when any gap bucket is non-zero.
fn gap_reason(summary: &Value) -> Option<String> {
    let flagged: Vec<String> = GAP_BUCKETS
        .iter()
        .filter_map(|bucket| named_count(summary, bucket))
        .collect();
    if flagged.is_empty() {
        return None;
    }
    Some(format!(
        "the index reports files it did not fully cover ({}); a caller in one of \
         them cannot appear in this graph, so the blast radius is a lower bound. \
         Enumerate them with query_graph(graph=\"missed\").",
        flagged.join(", ")
    ))
}

/// The reason when `cargo_attribution.status` is `unknown` (issue #316): the
/// zero `outside_build_targets` / `feature_gated` counts were never computed,
/// so they are not evidence that every Rust file is compiled. `not_recorded`
/// (a sidecar older than the field) does not downgrade: this binary cannot
/// tell what that older run determined, and pre-#316 behaviour is kept.
fn unknown_target_map_reason(summary: &Value) -> Option<String> {
    let attribution = summary.get("cargo_attribution")?;
    if attribution.get("status")?.as_str()? != "unknown" {
        return None;
    }
    let detail = attribution
        .get("detail")
        .and_then(Value::as_str)
        .unwrap_or("no cause recorded");
    Some(format!(
        "cargo_attribution is unknown ({detail}), so the zero outside_build_targets \
         and feature_gated counts are an absence of a signal, not evidence that \
         every Rust file is compiled; a caller in an uncompiled file may be \
         missing, so the blast radius is a lower bound."
    ))
}

/// `Some("<bucket> N")` when that bucket's count is non-zero.
fn named_count(summary: &Value, bucket: &str) -> Option<String> {
    let count = summary.get(bucket)?.get("count")?.as_u64()?;
    if count == 0 {
        return None;
    }
    Some(format!("{bucket} {count}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact_response() -> Value {
        json!({
            "epistemic": Boundary::NoKnownGap.as_str(),
            "epistemic_reasons": [],
        })
    }

    fn boundary_of(out: &Value) -> &str {
        out["epistemic"].as_str().expect("epistemic")
    }

    /// The defect this module exists for: a graph with no coverage record
    /// cannot support an `no-known-gap` claim, because nothing positive attests that
    /// the files holding potential callers were read at all.
    #[test]
    fn no_coverage_record_cannot_support_exact() {
        let reason = missing_evidence_reason(&Value::Null).expect("a reason");
        assert!(
            reason.contains("no coverage record"),
            "reason must name the absent record, got {reason}"
        );
    }

    /// A clean coverage record IS positive evidence, so `no-known-gap` survives it.
    /// Without this the rule would collapse to "never exact", which is honest
    /// but carries no information.
    #[test]
    fn a_clean_coverage_record_leaves_exact_standing() {
        let summary = json!({
            "parse_incomplete": { "count": 0 },
            "skipped": { "count": 0 },
            "quarantined": { "count": 0 },
            "outside_build_targets": { "count": 0 },
            "unlinked_file": { "count": 0 },
            "feature_gated": { "count": 0 },
        });
        assert!(missing_evidence_reason(&summary).is_none());
    }

    /// Every bucket must block on its own. A test that only covered one would
    /// pass while the others silently kept fabricating `no-known-gap`.
    #[test]
    fn each_gap_bucket_blocks_exact_on_its_own() {
        for bucket in GAP_BUCKETS {
            let mut summary = json!({
                "parse_incomplete": { "count": 0 },
                "skipped": { "count": 0 },
                "quarantined": { "count": 0 },
                "outside_build_targets": { "count": 0 },
                "unlinked_file": { "count": 0 },
                "feature_gated": { "count": 0 },
            });
            summary[bucket]["count"] = json!(3);
            let reason = missing_evidence_reason(&summary)
                .unwrap_or_else(|| panic!("{bucket} must block exact"));
            assert!(
                reason.contains(bucket),
                "the reason must name {bucket}, got {reason}"
            );
        }
    }

    fn clean_summary_with(attribution: Value) -> Value {
        json!({
            "parse_incomplete": { "count": 0 },
            "skipped": { "count": 0 },
            "quarantined": { "count": 0 },
            "outside_build_targets": { "count": 0 },
            "unlinked_file": { "count": 0 },
            "feature_gated": { "count": 0 },
            "cargo_attribution": attribution,
        })
    }

    /// Issue #316: an unknown Cargo target map means the two Cargo-derived
    /// buckets were never computed, so their zeros cannot support `no-known-gap`.
    #[test]
    fn an_unknown_cargo_target_map_blocks_exact_and_names_its_cause() {
        let summary =
            clean_summary_with(json!({"status": "unknown", "detail": "cargo not found on PATH"}));
        let reason = missing_evidence_reason(&summary).expect("unknown must block exact");
        assert!(reason.contains("cargo_attribution is unknown"), "{reason}");
        assert!(reason.contains("cargo not found on PATH"), "{reason}");
    }

    #[test]
    fn known_not_applicable_and_not_recorded_leave_exact_standing() {
        for attribution in [
            json!({"status": "known", "detail": null}),
            json!({"status": "not_applicable", "detail": "no Cargo.toml at the analyzed root"}),
            json!({"status": "not_recorded", "detail": "predates"}),
        ] {
            let summary = clean_summary_with(attribution.clone());
            assert!(
                missing_evidence_reason(&summary).is_none(),
                "{attribution} must not block exact"
            );
        }
    }

    /// A gap AND an unknown map still append exactly one reason, naming both.
    #[test]
    fn a_gap_and_an_unknown_map_combine_into_one_reason() {
        let mut summary = clean_summary_with(json!({"status": "unknown", "detail": "x"}));
        summary["skipped"]["count"] = json!(2);
        let reason = missing_evidence_reason(&summary).expect("a reason");
        assert!(reason.contains("skipped 2") && reason.contains("cargo_attribution is unknown"));
    }

    /// A response that is already a lower bound is not touched, and no second
    /// reason is appended.
    #[test]
    fn an_existing_lower_bound_is_left_alone() {
        let mut out = json!({
            "epistemic": Boundary::LowerBound.as_str(),
            "epistemic_reasons": ["an earlier reason"],
        });
        require_coverage_evidence(
            &mut out,
            Path::new("/nonexistent/graph"),
            false,
            JavaPass::Missing,
        )
        .unwrap();
        assert_eq!(boundary_of(&out), Boundary::LowerBound.as_str());
        assert_eq!(
            out["epistemic_reasons"].as_array().expect("reasons").len(),
            1,
            "no second reason on an already-hedged response"
        );
    }

    /// A caller in another repository is a cause of its own, with its own reason.
    #[test]
    fn a_foreign_caller_makes_a_lower_bound() {
        let mut out = exact_response();
        require_coverage_evidence(
            &mut out,
            Path::new("/nonexistent/graph"),
            true,
            JavaPass::Missing,
        )
        .unwrap();
        assert_eq!(boundary_of(&out), Boundary::LowerBound.as_str());
        assert_eq!(out["epistemic_reasons"], json!([]));
    }

    /// A bundle of JavaScript or a chart of Helm that the parser reads in part holds no call of a Java method; a Java
    /// file, a Kotlin file or a directory left out may. A target in another language keeps every gap, and so does one of a
    /// graph that the Java resolver did not end over. A file with a syntax error is a gap for a type: doubts are on methods.
    #[test]
    fn a_gap_makes_a_java_answer_open_only_where_a_java_call_can_be() {
        use crate::indexer::coverage::{CoverageKind, CoverageReport, FileCoverage};
        let of = |pass: JavaPass, target: &str, path: &str, detail: &str| {
            let dir = tempfile::tempdir().expect("a directory");
            let mut report = CoverageReport::new("full", 2);
            let gap = FileCoverage {
                kind: match detail {
                    "syntax" => CoverageKind::ParsePartial,
                    _ => CoverageKind::Skipped,
                },
                detail: detail.to_owned(),
                error_ranges: Vec::new(),
            };
            report.files.insert(path.to_owned(), gap);
            coverage::save(&coverage::coverage_path(dir.path()), &report).expect("a record");
            let mut out = exact_response();
            out["qualified_name"] = json!(target);
            require_coverage_evidence(&mut out, &dir.path().join("graph"), false, pass).unwrap();
            boundary_of(&out).to_owned()
        };
        let boundary =
            |target: &str, path: &str, detail: &str| of(JavaPass::OfMethods, target, path, detail);
        let java = "p/A.java::A::m#1";
        for path in ["web/jquery.min.js", "chart/values.yaml", "a/desert.tsx"] {
            assert_eq!(
                boundary(java, path, "oversized: 9"),
                "no-known-gap",
                "{path}"
            );
            assert_eq!(boundary("a.py::m", path, "oversized: 9"), "lower-bound");
        }
        for path in ["p/B.java", "p/C.JAVA", "p/D.kt"] {
            assert_eq!(boundary(java, path, "oversized: 9"), "lower-bound");
        }
        for detail in ["unreadable", "user_excluded"] {
            assert_eq!(boundary(java, "p/sub", detail), "lower-bound");
        }
        let broken = |pass, target| of(pass, target, "p/B.java", "syntax");
        assert_eq!(broken(JavaPass::OfMethods, java), "no-known-gap");
        assert_eq!(broken(JavaPass::OfTypes, "p/A.java::A"), "lower-bound");
        assert_eq!(broken(JavaPass::Missing, java), "lower-bound");
        let bundle = of(JavaPass::Missing, java, "web/jquery.min.js", "oversized: 9");
        assert_eq!(bundle, "lower-bound");
    }

    /// End to end on a path with no sidecar: `no-known-gap` is downgraded and exactly
    /// one reason is appended.
    #[test]
    fn exact_is_downgraded_when_no_sidecar_exists() {
        let mut out = exact_response();
        require_coverage_evidence(
            &mut out,
            Path::new("/nonexistent/graph"),
            false,
            JavaPass::Missing,
        )
        .unwrap();
        assert_eq!(boundary_of(&out), Boundary::LowerBound.as_str());
        assert_eq!(
            out["epistemic_reasons"].as_array().expect("reasons").len(),
            1
        );
    }
}

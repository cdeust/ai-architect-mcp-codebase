// security_gates — Stage 8: graph-aware pre-merge security gates.
//
// Five gates, each a single Cypher pattern + fixed rule:
//   S1 auth_critical_touch   — change shares a Leiden community with an
//                              auth-pattern symbol.                  critical
//   S2 unsafe_symbol          — changed symbol itself is `unsafe` (Rust:
//                              `unsafe fn` or `unsafe { ... }` block, critical);
//                              INFO-SKIP for unchecked languages (see
//                              `coverage`, issue #450).
//   S3 public_api_change      — crate-root `pub` symbol touched.      warning|critical
//   S4 unresolved_imports     — unresolved Import status in the changed
//                              symbol's source file.                   warning|critical
//   S5 test_coverage_gap      — changed symbol has no ParticipatesIn
//                              path from any test-entry process.      warning
//
// A changed symbol that does not resolve gets no check: `input_unresolved`,
// a warning. `language_coverage` in the report says what S2 did not decide.
//
// Read-only w.r.t. the graph. LLM-free. Deterministic on (graph, Δ).
//
// source: stages/stage-8.md §4 (gate definitions), §6 (severity ladder),
//         §7 (tool schema).

mod coverage;
mod facts;
mod gates;

use crate::decisions::over_limit;
use crate::graph_store::GraphStore;
use crate::search;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

// source: stages/stage-8.md §4 S1 — auth-critical name patterns for
// Leiden community proximity detection.
pub(super) const AUTH_CRITICAL_PATTERNS: &[&str] = &[
    "auth",
    "password",
    "token",
    "permission",
    "role",
    "crypto",
    "encrypt",
    "decrypt",
    "verify",
    "jwt",
    "oauth",
    "session",
];

// source: stages/stage-8.md §6 — security artifact filename.
pub const SECURITY_FILE: &str = "stage-8.security.json";

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

pub struct SecurityReport {
    pub gates_passed: bool,
    pub flags: Vec<SecurityFlag>,
    pub summary: SecuritySummary,
}

impl SecurityReport {
    /// Completion is separate from the severity policy: no assessed symbols,
    /// skipped checks or unknown symbols cannot establish a complete assessment.
    pub fn assessment_complete(&self) -> bool {
        self.summary.changed_symbols > 0
            && !self
                .flags
                .iter()
                .any(|flag| flag.gate == "input_unresolved" || flag.details["skipped"] == true)
    }
}

pub struct SecurityFlag {
    pub gate: String,
    pub severity: String,
    pub symbol: String,
    pub message: String,
    pub details: Value,
}

pub struct SecuritySummary {
    pub changed_symbols: u64,
    pub critical_count: u64,
    pub warning_count: u64,
    pub info_count: u64,
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

pub fn check_gates(
    store: &GraphStore,
    changed_symbols: &[String],
) -> Result<SecurityReport, String> {
    let resolved = search::resolve_qualified_names(store, changed_symbols)?;
    let known = resolved.iter().flatten().cloned().collect();
    let facts = facts::Facts::load(store, &known)?;
    let mut flags: Vec<SecurityFlag> = Vec::new();
    for symbol in resolved.iter().flatten() {
        flags.extend(gates::run_gates(&facts, symbol)?);
    }
    let missed: Vec<_> = resolved.into_iter().filter_map(Result::err).collect();
    flags.extend(coverage::unresolved_flags(store, &missed)?);
    let critical: Vec<bool> = flags.iter().map(|it| it.severity == "critical").collect();
    let is_failed = over_limit(0, &critical);
    Ok(SecurityReport {
        gates_passed: !is_failed,
        summary: tally(&flags, changed_symbols.len() as u64),
        flags,
    })
}

fn tally(flags: &[SecurityFlag], changed_symbols: u64) -> SecuritySummary {
    let mut critical = 0u64;
    let mut warning = 0u64;
    let mut info = 0u64;
    for f in flags {
        match f.severity.as_str() {
            "critical" => critical += 1,
            "warning" => warning += 1,
            _ => info += 1,
        }
    }
    SecuritySummary {
        changed_symbols,
        critical_count: critical,
        warning_count: warning,
        info_count: info,
    }
}

// ---------------------------------------------------------------------------
// Artifact writer
// ---------------------------------------------------------------------------

pub fn report_to_json(
    report: &SecurityReport,
    run_id: &str,
    finding_id: &str,
    graph_path: &Path,
    changed_symbols: &[String],
    checked_at: &str,
) -> Value {
    let flags: Vec<Value> = report
        .flags
        .iter()
        .map(|f| {
            json!({
                "gate": f.gate, "severity": f.severity, "symbol": f.symbol,
                "message": f.message, "details": f.details,
            })
        })
        .collect();
    json!({
        "run_id": run_id,
        "finding_id": finding_id,
        "graph_path": graph_path.to_string_lossy(),
        "changed_symbols": changed_symbols,
        "checked_at": checked_at,
        "gates_passed": report.gates_passed,
        "assessment_complete": report.assessment_complete(),
        "language_coverage": coverage::language_coverage(&report.flags),
        "summary": {
            "changed_symbols": report.summary.changed_symbols,
            "critical_count": report.summary.critical_count,
            "warning_count": report.summary.warning_count,
            "info_count": report.summary.info_count,
        },
        "flags": flags,
    })
}

pub fn write_security(path: &Path, value: &Value) -> Result<PathBuf, String> {
    crate::atomic_file::write_json_atomic(path, value)?;
    Ok(path.to_path_buf())
}

// ---------------------------------------------------------------------------
// Pure-helper tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auth_patterns_lowercase() {
        for p in AUTH_CRITICAL_PATTERNS {
            assert_eq!(*p, p.to_ascii_lowercase(), "patterns must be lowercase");
        }
    }

    #[test]
    fn test_tally_counts() {
        let flags = vec![
            SecurityFlag {
                gate: "g".into(),
                severity: "critical".into(),
                symbol: "s".into(),
                message: "".into(),
                details: json!({}),
            },
            SecurityFlag {
                gate: "g".into(),
                severity: "warning".into(),
                symbol: "s".into(),
                message: "".into(),
                details: json!({}),
            },
            SecurityFlag {
                gate: "g".into(),
                severity: "info".into(),
                symbol: "s".into(),
                message: "".into(),
                details: json!({}),
            },
            SecurityFlag {
                gate: "g".into(),
                severity: "info".into(),
                symbol: "s".into(),
                message: "".into(),
                details: json!({}),
            },
        ];
        let s = tally(&flags, 5);
        assert_eq!(s.critical_count, 1);
        assert_eq!(s.warning_count, 1);
        assert_eq!(s.info_count, 2);
        assert_eq!(s.changed_symbols, 5);
    }
}

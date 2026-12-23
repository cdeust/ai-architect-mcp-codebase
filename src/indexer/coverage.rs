// coverage — indexing-coverage honesty sidecar (issue #57).
//
// Layer: shared/persistence within the indexer. Records, per indexing run, which
// files the indexer could NOT fully cover — so an agent never overtrusts the
// graph. Five kinds of gap:
//   * ParsePartial — the file WAS indexed, but its parse tree had ERROR/MISSING
//     regions (1-based line ranges); constructs inside those lines may be absent
//     from the graph.
//   * Skipped — the file was not indexed at all (oversized, unreadable, or the
//     parse timed out); its File node exists but carries no symbols.
//   * Quarantined — the parser PANICKED on the file; the panic was isolated
//     (caught) so it could not kill the index, and the file was left uncovered.
//   * OutsideBuildTargets (issue #284) — the file WAS indexed (declarations are
//     in the graph) but it is not part of any compiled Cargo target (a Kani
//     proof harness, a `fuzz/` directory excluded from the workspace, a module
//     gated behind a disabled feature the coarse directory-level check misses):
//     calls out of it cannot be resolved by the language server, because
//     rust-analyzer's crate graph never contains it. See `cargo_targets.rs`.
//   * UnlinkedFile (issue #292) — rust-analyzer's own `unlinked-file` verdict,
//     recorded by the LSP pass (only for files it opened), never by the walk.
//     source: ADR-9845.
//   * FeatureGated (issue #291) — the file WAS indexed and sits inside a
//     compiled target's directory, but every `mod` declaration reaching it
//     carries a `#[cfg]` that is false under the package's default features,
//     so the default build (and rust-analyzer) compiles it out. See
//     `feature_gated.rs`. Additive like OutsideBuildTargets (schema note below).
//
// Schema note (issue #284, arbitrage #5 — not bumping `COVERAGE_SCHEMA_VERSION`
// for this addition): the change is purely additive (a new enum variant with a
// snake_case serde tag), and `load()` already treats "schema I don't recognize"
// as `None` via `serde_json::from_slice` failing on an unknown enum tag. An
// OLDER binary reading a sidecar that carries `outside_build_targets` entries
// therefore fails to deserialize the whole report and reports "coverage
// unavailable" rather than mis-parsing it — which is the same honest failure
// mode a version bump would produce, without forcing every consumer through a
// migration for an addition nothing existing depended on.
//
// The same rule covers `cargo_attribution` (issue #316), an additive
// `#[serde(default)]` report field: an old sidecar loads it as `None` ("not
// recorded by the binary that wrote this"), never as `unknown`, and an older
// binary ignores it (no `deny_unknown_fields`).
//
// Storage decision (documented per the issue's "decide from what exists"):
// coverage lives in a DEDICATED `index_coverage.json` sidecar beside the graph,
// NOT inside the graph and NOT folded into the change-detection manifest —
// mirroring the reference's separate `index_coverage` SQLite table
// (DeusData/codebase-memory-mcp src/store/store.c: "coverage is metadata ABOUT
// the graph, not part of it"). Keeping it separate preserves single-responsibility
// (the manifest answers "what changed?"; coverage answers "what's a gap?"), lets
// the incremental pass carry it forward per file exactly like the manifest, and
// lets the artifact bundle it so a bootstrapped clone inherits the honesty signal.
//
// The map is SPARSE: it holds an entry only for files that are NOT fully covered.
// Absence from the map is therefore NOT a completeness guarantee — it only means
// the indexer detected no gap (a file keyed to a subtly wrong grammar can still
// parse "clean"). Every tool that surfaces this repeats that caveat.

use super::cargo_attribution::CargoAttributionStatus;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};

/// Sidecar schema version. A newer schema is treated as "no coverage available"
/// rather than mis-parsed, so an old binary never reports against a format it
/// cannot read.
pub const COVERAGE_SCHEMA_VERSION: u32 = 1;

/// The coverage sidecar filename, written beside the graph in `output_dir`.
pub const COVERAGE_FILE: &str = "index_coverage.json";

/// Opens the detail of a file that is in the graph, and whose references or
/// deployment facts are unknown because its text was not read.
const CONTENT_UNREAD: &str = "content_unread";

/// Opens the detail of a file whose size is past what the parser reads.
pub(super) const OVERSIZED: &str = "oversized";

// Shared by the walk and the Python import coverage witness.
pub(super) const UNREADABLE_WALK_DETAIL: &str = "unreadable";

/// The kind of coverage gap for a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageKind {
    /// Indexed, but the parse tree had ERROR/MISSING ranges.
    ParsePartial,
    /// Not indexed at all (oversized / unreadable / parse timeout).
    Skipped,
    /// The parser panicked; isolated and left uncovered.
    Quarantined,
    /// Indexed, but not part of any compiled Cargo target (issue #284):
    /// declarations are in the graph, calls out of it cannot be resolved by
    /// the language server.
    OutsideBuildTargets,
    /// rust-analyzer answered `unlinked-file` for it (issue #292): the file is
    /// in no crate of the server's crate graph. source: ADR-9845.
    UnlinkedFile,
    /// Indexed, inside a compiled target's directory, but compiled out by a
    /// `#[cfg(feature)]` false under default features (issue #291).
    FeatureGated,
}

/// One uncovered file's record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCoverage {
    pub kind: CoverageKind,
    /// Human-readable reason (for Skipped/Quarantined) or a short summary.
    #[serde(default)]
    pub detail: String,
    /// 1-based inclusive (start, end) line ranges of the gaps (ParsePartial).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub error_ranges: Vec<(u32, u32)>,
}

impl FileCoverage {
    /// The file is in the graph; what its text refers to is unknown (`record_content_skipped`).
    pub(super) fn content_unread(&self) -> bool {
        self.kind == CoverageKind::Skipped && self.detail.starts_with(CONTENT_UNREAD)
    }

    /// The parser did not read the file because of its size alone: the gap is that file and nothing around it.
    pub(super) fn oversized(&self) -> bool {
        self.kind == CoverageKind::Skipped && self.detail.starts_with(OVERSIZED)
    }
}

/// The whole coverage sidecar for one graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageReport {
    pub schema_version: u32,
    /// "full" | "incremental" | "bootstrap_fill" — how this coverage was produced.
    pub index_mode: String,
    /// Files that got a File node (the covered surface). Informational.
    pub files_indexed: u64,
    /// Sparse map: rel_path → gap. Only NOT-fully-covered files appear.
    pub files: BTreeMap<String, FileCoverage>,
    /// Entries the BUILT-IN policy pruned, rel_path → reason. These are a
    /// declared policy rather than a gap, so they are reported separately and
    /// are NOT counted in `counts()`: a reader can see what the walk refused
    /// to enter without `.git` and `target/` making every graph incomplete.
    /// Before this existed a pruned tree left no trace at all.
    /// source: ADR-9841.
    #[serde(default)]
    pub pruned_dirs: BTreeMap<String, String>,
    /// Whether the Cargo-derived buckets (`OutsideBuildTargets`,
    /// `FeatureGated`) carry information (issue #316). `None` only on a
    /// sidecar written before this field existed: every write path of this
    /// binary sets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_attribution: Option<CargoAttributionStatus>,
    /// Files no symbol was extracted from (issue #447): no language parser
    /// handles their extension and the IaC pass drew no node from them.
    /// Extension → file count, over every file the walk yields. A PHP, C# or Lua
    /// file is indexed this way, so a search that finds nothing in it is not
    /// evidence of absence. Like `pruned_dirs`, this is a declared limit of
    /// the indexer, not a per-file gap: it is outside `counts()`, and a
    /// README.md lands here as well as a `.php`. Recomputed every pass (full
    /// and incremental), never carried forward.
    ///
    /// `None` means not recorded: a sidecar written before this field
    /// existed, or an index run with a `language` filter, whose walk yields
    /// only files that filter parses, so its empty tally would claim
    /// "nothing unextracted" about files it never looked at. Every other
    /// write path sets `Some`, an empty map included, so "not recorded" never
    /// reads as "nothing unextracted" (the `cargo_attribution` rule, issue
    /// #316). Additive, see the schema note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_extraction: Option<BTreeMap<String, u64>>,
}

impl CoverageReport {
    pub fn new(index_mode: &str, files_indexed: u64) -> Self {
        CoverageReport {
            schema_version: COVERAGE_SCHEMA_VERSION,
            index_mode: index_mode.to_string(),
            files_indexed,
            files: BTreeMap::new(),
            pruned_dirs: BTreeMap::new(),
            cargo_attribution: None,
            no_extraction: None,
        }
    }

    /// Count of files by kind. A struct rather than a tuple — issue #284 added
    /// a 4th kind, and a 4-tuple return type is where positional confusion
    /// starts to cost more than a named field does.
    pub fn counts(&self) -> CoverageCounts {
        let mut counts = CoverageCounts::default();
        for c in self.files.values() {
            match c.kind {
                CoverageKind::ParsePartial => counts.parse_partial += 1,
                CoverageKind::Skipped => counts.skipped += 1,
                CoverageKind::Quarantined => counts.quarantined += 1,
                CoverageKind::OutsideBuildTargets => counts.outside_build_targets += 1,
                CoverageKind::UnlinkedFile => counts.unlinked_file += 1,
                CoverageKind::FeatureGated => counts.feature_gated += 1,
            }
        }
        counts
    }

    /// Records rust-analyzer's `unlinked-file` verdict for `rel` (issue #292).
    /// `or_insert`, like `CoverageCollector::record_outside_targets`: any gap
    /// already recorded for the file is the stronger or equal signal and wins.
    pub fn record_unlinked_file(&mut self, rel: &str, detail: String) {
        self.files.entry(rel.to_string()).or_insert(FileCoverage {
            kind: CoverageKind::UnlinkedFile,
            detail,
            error_ranges: Vec::new(),
        });
    }
}

/// The key `no_extraction_by_extension` files an extensionless path under.
pub const NO_EXTENSION_KEY: &str = "(none)";

/// Tallies, per extension, the files of `rels` nothing extracted anything
/// from (issue #447). A file is out of the tally when a language parser
/// handles its extension (the rule `index_single_file` applies before it
/// parses: `Language::from_extension` on the raw extension) or when it is in
/// `iac_extracted`, the files the IaC pass drew nodes from (a Dockerfile, a
/// Kubernetes manifest, a Kustomization).
pub fn no_extraction_by_extension<'a>(
    rels: impl IntoIterator<Item = &'a str>,
    iac_extracted: &HashSet<String>,
) -> BTreeMap<String, u64> {
    let mut tally = BTreeMap::new();
    for rel in rels {
        if iac_extracted.contains(rel) {
            continue;
        }
        let ext = Path::new(rel).extension().and_then(|e| e.to_str());
        if ext
            .and_then(crate::parser::Language::from_extension)
            .is_some()
        {
            continue;
        }
        let key = ext.filter(|e| !e.is_empty()).unwrap_or(NO_EXTENSION_KEY);
        *tally.entry(key.to_string()).or_insert(0) += 1;
    }
    tally
}

/// Per-kind file counts returned by `CoverageReport::counts`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CoverageCounts {
    pub parse_partial: u64,
    pub skipped: u64,
    pub quarantined: u64,
    pub outside_build_targets: u64,
    pub unlinked_file: u64,
    pub feature_gated: u64,
}

/// The coverage sidecar path for a given tool `output_dir` (sibling of `graph/`).
pub fn coverage_path(output_dir: &Path) -> PathBuf {
    output_dir.join(COVERAGE_FILE)
}

/// Loads the coverage report at `path`. Returns `None` when absent, unreadable,
/// unparseable, or a newer schema — every "no usable coverage" case, so a caller
/// treats it as "coverage unavailable" (which is itself honest: absence of
/// coverage data is not a completeness claim). A sidecar that is not a regular
/// file is `None` without being opened (Codex review of #478: analyze reads it
/// before reusing a graph).
pub fn load(path: &Path) -> Option<CoverageReport> {
    let (bytes, _) = super::manifest::read_regular(path)?;
    let report: CoverageReport = serde_json::from_slice(&bytes).ok()?;
    if report.schema_version > COVERAGE_SCHEMA_VERSION {
        return None;
    }
    Some(report)
}

#[cfg(test)]
std::thread_local! {
    static FAIL_NEXT_SAVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Arms a one-shot write failure for the next [`save`] call on this thread so
/// in-process reuse/incremental tests can load the prior sidecar first and
/// deterministically fail the replacement write under randomized temp names.
#[cfg(test)]
pub(crate) fn fail_next_save() {
    FAIL_NEXT_SAVE.with(|flag| flag.set(true));
}

/// Writes `report` to `path` atomically (exclusive temp file + rename + policy).
pub fn save(path: &Path, report: &CoverageReport) -> Result<(), String> {
    #[cfg(test)]
    if FAIL_NEXT_SAVE.with(|flag| flag.replace(false)) {
        return Err(format!(
            "coverage: write {}: injected test failure",
            path.display()
        ));
    }
    let json = serde_json::to_vec_pretty(report).map_err(|e| format!("coverage: encode: {e}"))?;
    crate::atomic_file::atomic_write(path, &json).map_err(|e| format!("coverage: write: {e}"))
}

/// Accumulates per-file coverage gaps during one indexing pass. The indexer
/// records each problematic file here; the composition root turns it into a
/// `CoverageReport` (merging carry-forward for the incremental case).
#[derive(Debug, Default)]
pub struct CoverageCollector {
    files: BTreeMap<String, FileCoverage>,
    files_indexed: u64,
    pruned_dirs: BTreeMap<String, String>,
    cargo_attribution: Option<CargoAttributionStatus>,
}

impl CoverageCollector {
    /// Records that a file was successfully given a File node (covered surface).
    pub fn note_indexed(&mut self) {
        self.files_indexed += 1;
    }

    /// Records a parse-partial file with its error line ranges.
    pub fn record_partial(&mut self, rel: &str, error_ranges: Vec<(u32, u32)>) {
        let detail = format!("{} error range(s)", error_ranges.len());
        self.files.insert(
            rel.to_string(),
            FileCoverage {
                kind: CoverageKind::ParsePartial,
                detail,
                error_ranges,
            },
        );
    }

    /// Records a file skipped (not indexed) with a reason.
    pub fn record_skipped(&mut self, rel: &str, reason: String) {
        self.files.insert(
            rel.to_string(),
            FileCoverage {
                kind: CoverageKind::Skipped,
                detail: reason,
                error_ranges: Vec::new(),
            },
        );
    }

    /// Records a file that has its File node and whose text a later pass (IaC,
    /// links) did not read. `or_insert`: a gap the main pass recorded (a skip or
    /// a quarantine that kept the file out of the graph) wins, so the report
    /// keeps saying the file was not indexed (Codex review of #478).
    pub fn record_content_skipped(&mut self, rel: &str, reason: &str) {
        self.files.entry(rel.to_string()).or_insert(FileCoverage {
            kind: CoverageKind::Skipped,
            detail: format!("{CONTENT_UNREAD}: {reason}"),
            error_ranges: Vec::new(),
        });
    }

    /// Records a file quarantined after its parser panicked.
    /// Records one directory pruned by the built-in policy. Directory-level,
    /// not file-level: a pruned tree is one entry, not one per file under it.
    pub fn record_pruned(&mut self, rel: &str, reason: &str) {
        self.pruned_dirs.insert(rel.to_string(), reason.to_string());
    }

    pub fn record_quarantined(&mut self, rel: &str, reason: String) {
        self.files.insert(
            rel.to_string(),
            FileCoverage {
                kind: CoverageKind::Quarantined,
                detail: reason,
                error_ranges: Vec::new(),
            },
        );
    }

    /// Records a file outside every compiled Cargo target (issue #284).
    /// Deliberately `or_insert`, NOT an unconditional overwrite like the other
    /// three `record_*` methods: this sidecar stores at most one gap per file,
    /// and a file that is ALSO parse-incomplete/skipped/quarantined already
    /// carries the stronger signal (its declarations may be missing outright,
    /// which subsumes "declarations present but unresolved calls"). Called
    /// after the main walk (`mod.rs`'s `record_cargo_attributions`) and
    /// after `record_iac_gaps`, so any prior record for the same file wins.
    pub fn record_outside_targets(&mut self, rel: &str, detail: &str) {
        self.files.entry(rel.to_string()).or_insert(FileCoverage {
            kind: CoverageKind::OutsideBuildTargets,
            detail: detail.to_string(),
            error_ranges: Vec::new(),
        });
    }

    /// Records a file compiled out by a default-disabled feature (issue
    /// #291). `or_insert`, for the reason `record_outside_targets` gives.
    pub fn record_feature_gated(&mut self, rel: &str, detail: String) {
        self.files.entry(rel.to_string()).or_insert(FileCoverage {
            kind: CoverageKind::FeatureGated,
            detail,
            error_ranges: Vec::new(),
        });
    }

    /// Records whether this pass's Cargo attribution carried information
    /// (issue #316).
    pub fn set_cargo_attribution(&mut self, status: CargoAttributionStatus) {
        self.cargo_attribution = Some(status);
    }

    /// The status `set_cargo_attribution` recorded, if the pass reached it.
    pub fn cargo_attribution(&self) -> Option<CargoAttributionStatus> {
        self.cargo_attribution.clone()
    }

    pub fn files_indexed(&self) -> u64 {
        self.files_indexed
    }

    /// The set of rel_paths this pass produced a gap record for (used by the
    /// incremental merge to know which files were freshly classified).
    pub fn into_files(self) -> BTreeMap<String, FileCoverage> {
        self.files
    }

    /// The directories this pass pruned by built-in policy, rel_path → reason.
    pub fn pruned_dirs(&self) -> &BTreeMap<String, String> {
        &self.pruned_dirs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_counts() {
        let dir = tempfile::Builder::new()
            .prefix("coverage_rt_")
            .tempdir()
            .expect("temp dir");
        let path = coverage_path(dir.path());

        let mut report = CoverageReport::new("full", 10);
        report.files.insert(
            "src/a.rs".into(),
            FileCoverage {
                kind: CoverageKind::ParsePartial,
                detail: "1 error range(s)".into(),
                error_ranges: vec![(3, 5)],
            },
        );
        report.files.insert(
            "src/big.rs".into(),
            FileCoverage {
                kind: CoverageKind::Skipped,
                detail: "oversized".into(),
                error_ranges: vec![],
            },
        );
        report.files.insert(
            "src/boom.rs".into(),
            FileCoverage {
                kind: CoverageKind::Quarantined,
                detail: "panic in parser".into(),
                error_ranges: vec![],
            },
        );
        report.files.insert(
            "kani/h.rs".into(),
            FileCoverage {
                kind: CoverageKind::OutsideBuildTargets,
                detail: "not in any Cargo target".into(),
                error_ranges: vec![],
            },
        );
        save(&path, &report).expect("save");

        let loaded = load(&path).expect("load");
        assert_eq!(loaded.files.len(), 4);
        let counts = loaded.counts();
        assert_eq!(
            (
                counts.parse_partial,
                counts.skipped,
                counts.quarantined,
                counts.outside_build_targets
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(loaded.files["src/a.rs"].error_ranges, vec![(3, 5)]);
        assert_eq!(loaded.files["src/big.rs"].kind, CoverageKind::Skipped);
    }

    #[test]
    fn absent_or_newer_schema_is_none() {
        let dir = tempfile::Builder::new()
            .prefix("coverage_none_")
            .tempdir()
            .expect("temp dir");
        let path = coverage_path(dir.path());
        assert!(load(&path).is_none());
        let future = format!(
            "{{\"schema_version\":{},\"index_mode\":\"full\",\"files_indexed\":0,\"files\":{{}}}}",
            COVERAGE_SCHEMA_VERSION + 1
        );
        fs::write(&path, future).unwrap();
        assert!(load(&path).is_none());
    }

    #[test]
    fn collector_accumulates_each_kind() {
        let mut c = CoverageCollector::default();
        c.note_indexed();
        c.note_indexed();
        c.record_partial("a.rs", vec![(1, 2)]);
        c.record_skipped("b.rs", "oversized".into());
        c.record_quarantined("c.rs", "panic in parser".into());
        assert_eq!(c.files_indexed(), 2);
        let files = c.into_files();
        assert_eq!(files.len(), 3);
        assert_eq!(files["a.rs"].kind, CoverageKind::ParsePartial);
        assert_eq!(files["c.rs"].kind, CoverageKind::Quarantined);
    }

    #[test]
    fn record_outside_targets_never_overwrites_a_stronger_existing_gap() {
        let mut c = CoverageCollector::default();
        c.record_skipped("oversized_and_outside.rs", "oversized".into());
        c.record_outside_targets("oversized_and_outside.rs", OUTSIDE_TARGETS_DETAIL_FOR_TEST);
        c.record_outside_targets("kani/h.rs", OUTSIDE_TARGETS_DETAIL_FOR_TEST);
        let files = c.into_files();
        assert_eq!(
            files["oversized_and_outside.rs"].kind,
            CoverageKind::Skipped,
            "a pre-existing skipped/quarantined/partial gap must win over outside-targets"
        );
        assert_eq!(files["kani/h.rs"].kind, CoverageKind::OutsideBuildTargets);
    }

    /// Issue #447: an unsupported-language file is tallied by extension; a
    /// supported one (`.h` included) is not, an extensionless file is named,
    /// not dropped, and a file the IaC pass extracted from is not tallied.
    #[test]
    fn no_extraction_tallies_only_files_nothing_extracted_from() {
        let iac: HashSet<String> = ["Dockerfile".to_string(), "k8s/deploy.yaml".to_string()]
            .into_iter()
            .collect();
        let tally = no_extraction_by_extension(
            [
                "src/a.php",
                "src/b.php",
                "lib/c.cs",
                "init.lua",
                "src/main.rs",
                "include/x.h",
                "web/app.js",
                "Makefile",
                "trailing.",
                "Dockerfile",
                "k8s/deploy.yaml",
            ],
            &iac,
        );
        let expected: BTreeMap<String, u64> = [
            ("php".to_string(), 2),
            ("cs".to_string(), 1),
            ("lua".to_string(), 1),
            // `Makefile` and `trailing.` (an empty extension is not a key).
            (NO_EXTENSION_KEY.to_string(), 2),
        ]
        .into_iter()
        .collect();
        assert_eq!(tally, expected);
    }

    /// Issue #447: the tally survives the sidecar, stays out of the gap
    /// counts, an old sidecar without it loads as `None` (not recorded), and
    /// a recorded empty tally round-trips as `Some({})`.
    #[test]
    fn no_extraction_round_trips_and_an_old_sidecar_is_not_recorded() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = coverage_path(dir.path());
        let mut report = CoverageReport::new("full", 2);
        report.no_extraction = Some(no_extraction_by_extension(
            ["a.php", "b.lua"],
            &HashSet::new(),
        ));
        save(&path, &report).expect("save");
        let loaded = load(&path).expect("load");
        assert_eq!(loaded.no_extraction, report.no_extraction);
        assert_eq!(loaded.counts(), CoverageCounts::default());

        fs::write(
            &path,
            r#"{"schema_version":1,"index_mode":"full","files_indexed":2,"files":{}}"#,
        )
        .unwrap();
        assert_eq!(
            load(&path).expect("old sidecar").no_extraction,
            None,
            "an old sidecar is not recorded, never an empty tally"
        );

        report.no_extraction = Some(BTreeMap::new());
        save(&path, &report).expect("save an empty tally");
        assert_eq!(
            load(&path).expect("load").no_extraction,
            Some(BTreeMap::new()),
            "a recorded empty tally survives the round trip as recorded"
        );
    }

    const OUTSIDE_TARGETS_DETAIL_FOR_TEST: &str = "not in any Cargo target (test fixture)";

    /// Issue #316: a sidecar written before `cargo_attribution` existed loads
    /// with `None`, which means "not recorded", never "unknown".
    #[test]
    fn an_old_sidecar_loads_with_no_cargo_attribution_recorded() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = coverage_path(dir.path());
        fs::write(
            &path,
            r#"{"schema_version":1,"index_mode":"full","files_indexed":2,"files":{}}"#,
        )
        .unwrap();
        let loaded = load(&path).expect("an old sidecar still loads");
        assert_eq!(loaded.cargo_attribution, None);
    }

    #[test]
    fn cargo_attribution_round_trips_through_the_sidecar() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = coverage_path(dir.path());
        let mut report = CoverageReport::new("full", 1);
        report.cargo_attribution = Some(CargoAttributionStatus::Unknown {
            detail: "cargo not found on PATH".into(),
        });
        save(&path, &report).expect("save");
        let loaded = load(&path).expect("load");
        assert_eq!(loaded.cargo_attribution, report.cargo_attribution);
    }

    #[test]
    fn unlinked_file_round_trips_and_never_overwrites_an_existing_gap() {
        let dir = tempfile::Builder::new()
            .prefix("coverage_unlinked_")
            .tempdir()
            .expect("temp dir");
        let path = coverage_path(dir.path());
        let mut report = CoverageReport::new("full", 3);
        report.files.insert(
            "kani/h.rs".into(),
            FileCoverage {
                kind: CoverageKind::OutsideBuildTargets,
                detail: OUTSIDE_TARGETS_DETAIL_FOR_TEST.into(),
                error_ranges: vec![],
            },
        );
        report.record_unlinked_file("kani/h.rs", "unlinked".into());
        report.record_unlinked_file("src/orphan.rs", "unlinked".into());
        save(&path, &report).expect("save");

        let loaded = load(&path).expect("load");
        assert_eq!(
            loaded.files["kani/h.rs"].kind,
            CoverageKind::OutsideBuildTargets,
            "an existing gap must win over the LSP verdict"
        );
        assert_eq!(
            loaded.files["src/orphan.rs"].kind,
            CoverageKind::UnlinkedFile
        );
        let counts = loaded.counts();
        assert_eq!((counts.outside_build_targets, counts.unlinked_file), (1, 1));
        let raw = fs::read_to_string(&path).expect("read");
        assert!(
            raw.contains("\"unlinked_file\""),
            "snake_case wire tag: {raw}"
        );
    }

    #[test]
    fn fail_next_save_is_one_shot() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = coverage_path(dir.path());
        let report = CoverageReport::new("full", 1);
        fail_next_save();
        let err = save(&path, &report).expect_err("first save must fail");
        assert!(err.contains("injected test failure"), "got: {err}");
        save(&path, &report).expect("second save must succeed");
    }
}

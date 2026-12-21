//! Read-only correlation of externally produced, declared HTTP facts.
//! This is an opt-in library seam, not a tool, index writer, attestation, or
//! deployment inference. The future caller must derive the index identity
//! from the same sealed graph handle and pin the selected producer inputs.
use crate::{
    graph_store::GraphStore,
    indexer::manifest::{hash_bytes as digest, FileManifest},
};
mod candidates;
mod inputs;
mod matching;
pub use candidates::CandidateReads;
use serde::{Deserialize, Serialize};

// source: provisional heuristic (4 MiB per library document, separate from the
// 2 MiB combined MCP limit). Calibrate by recording Angular/Spring document bytes
// and parse times in pinned nominal runs at 128 and 512 facts per side.
const MAX_FACT_BYTES: usize = 4 * 1024 * 1024;
// source: provisional heuristic, documented as 512 facts per side in
// docs/angular-spring-http-contract.md. The 128-pair fixture measures two queries
// and 384 candidate rows; rerun at 512 pairs and record counts against both caps.
const MAX_ROWS: usize = 512;

#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
    pub snapshot: &'a str,
    pub manifest_sha256: &'a str,
    pub profile_sha256: &'a str,
    /// The digests of explicitly selected producer inputs, not attestations.
    pub angular_facts_sha256: &'a str,
    pub spring_facts_sha256: &'a str,
    pub http_declaration_sha256: &'a str,
    pub spring_web_sha256: &'a str,
    pub frontend: &'a str,
    pub backend: &'a str,
}

/// All three sidecars must be read from the same immutable/sealed index
/// as the supplied graph handle. The core compares their identities but cannot
/// lock the surrounding storage or attest the producer.
#[derive(Clone, Copy)]
pub struct IndexEvidence<'a> {
    pub manifest: &'a [u8],
    pub metadata: &'a [u8],
    pub analysis_seal: &'a [u8],
}
#[derive(Deserialize)]
struct IndexMetadata {
    commit_sha: String,
}
#[derive(Deserialize)]
struct AnalysisSeal {
    manifest_sha256: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    InvalidDocument,
    StaleIndex,
    WrongProfile,
    WrongInput,
    OutsideScope,
    MissingNode,
    AmbiguousNode,
    CandidateLimitExceeded,
    AmbiguousRoute,
    GraphRead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verb {
    Get,
    Post,
}
impl Verb {
    fn annotation(self) -> &'static str {
        match self {
            Self::Get => "org.springframework.web.bind.annotation.GetMapping",
            Self::Post => "org.springframework.web.bind.annotation.PostMapping",
        }
    }
}

#[derive(Deserialize)]
struct Angular {
    schema: String,
    snapshot: String,
    #[serde(rename = "profileSha256")]
    profile_sha256: String,
    profile: AngularProfile,
    rows: Vec<AngularRow>,
}
#[derive(Deserialize)]
struct AngularProfile {
    authority: String,
    #[serde(rename = "pluginExecution")]
    plugin_execution: bool,
    files: Vec<Blob>,
    plugins: Vec<Blob>,
}
#[derive(Deserialize)]
struct Blob {
    file: String,
    sha256: String,
}
#[derive(Deserialize)]
struct AngularRow {
    verb: Verb,
    path: String,
    site: Site,
    evidence: Vec<Evidence>,
}
#[derive(Deserialize)]
struct Site {
    #[serde(flatten)]
    blob: Blob,
    line: u64,
    #[serde(rename = "startByte")]
    start: u64,
    #[serde(rename = "endByte")]
    end: u64,
}
#[derive(Deserialize)]
struct Evidence {
    kind: String,
    #[serde(flatten)]
    blob: Blob,
}
#[derive(Deserialize)]
struct JavaRow {
    snapshot: String,
    file: String,
    file_sha256: String,
    owner: String,
    method: String,
    verb: Verb,
    path: String,
    annotation: String,
    utf8_start: u64,
    utf8_end_exclusive: u64,
    start_line: u64,
    end_line: u64,
    mapping_line: u64,
    spring_web_sha256: String,
    javac_error_count: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Match {
    pub client_id: String,
    pub handler_id: String,
    pub client_line: u64,
    pub handler_start_line: u64,
    pub verb: Verb,
    pub path: String,
    pub client_utf8: [u64; 2],
    pub handler_utf8: [u64; 2],
    pub javac_error_count: u64,
}
#[derive(Debug, Serialize)]
pub struct DeclaredHttpMatches {
    pub authority: &'static str,
    pub snapshot: String,
    pub manifest_sha256: String,
    pub profile_sha256: String,
    pub matches: Vec<Match>,
}

fn lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn relative(value: &str) -> bool {
    !value.is_empty()
        && !value.contains(['\\', ':'])
        && !value.chars().any(char::is_control)
        && value.split('/').all(|c| !matches!(c, "" | "." | ".."))
}
fn scoped(file: &str, dir: &str) -> bool {
    relative(file)
        && file
            .strip_prefix(dir)
            .is_some_and(|tail| tail.starts_with('/'))
}
fn route(path: &str) -> bool {
    path == "/"
        || path.strip_prefix('/').is_some_and(|tail| {
            tail.split('/').all(|c| {
                !matches!(c, "" | "." | "..")
                    && c.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            })
        })
}
fn indexed_blob(manifest: &FileManifest, file: &str, hash: &str) -> Result<u64, Refusal> {
    if !relative(file) || !lower_hex(hash, 64) {
        return Err(Refusal::InvalidDocument);
    }
    let entry = manifest.files.get(file).ok_or(Refusal::StaleIndex)?;
    (entry.content_hash == hash)
        .then_some(entry.size)
        .ok_or(Refusal::StaleIndex)
}

fn span(start: u64, end: u64, bytes: u64) -> Result<(), Refusal> {
    if start < end && end <= bytes {
        Ok(())
    } else {
        Err(Refusal::InvalidDocument)
    }
}
/// Join explicitly supplied fact documents over exactly one pinned index.
/// No tables, graph data or file state are written. A route is only unique
/// among the declared facts in scope, not among arbitrary deployed handlers.
pub fn correlate(
    graph: &GraphStore,
    index: IndexEvidence<'_>,
    angular_bytes: &[u8],
    java_bytes: &[u8],
    expected: Expected<'_>,
) -> Result<DeclaredHttpMatches, Refusal> {
    correlate_with_metrics(graph, index, angular_bytes, java_bytes, expected)
        .map(|(matches, _)| matches)
}

/// As `correlate`, with internal lookup/candidate counters for nominal
/// instrumented replays. The MCP response deliberately does not expose them.
pub fn correlate_with_metrics(
    graph: &GraphStore,
    index: IndexEvidence<'_>,
    angular_bytes: &[u8],
    java_bytes: &[u8],
    expected: Expected<'_>,
) -> Result<(DeclaredHttpMatches, CandidateReads), Refusal> {
    let manifest = inputs::validated_manifest(index, angular_bytes, java_bytes, expected)?;
    let angular = inputs::read_angular(angular_bytes, &manifest, expected)?;
    let java = inputs::read_java(java_bytes, &manifest, expected)?;
    let prepared = matching::prepare(angular.rows, &java, &manifest, expected)?;
    let (matches, metrics) = prepared.resolve(graph)?;
    Ok((
        DeclaredHttpMatches {
            authority: "declared_source_and_profile_only",
            snapshot: expected.snapshot.to_owned(),
            manifest_sha256: expected.manifest_sha256.to_owned(),
            profile_sha256: expected.profile_sha256.to_owned(),
            matches,
        },
        metrics,
    ))
}

//! Read-only correlation of externally produced, declared HTTP facts.
//! This is an opt-in library seam, not a tool, index writer, attestation, or
//! deployment inference. The future caller must derive the index identity
//! from the same sealed graph handle and pin the selected producer inputs.
use crate::{
    graph_store::GraphStore,
    indexer::manifest::{hash_bytes as digest, FileManifest},
};
mod candidates;
pub use candidates::CandidateReads;
use candidates::{ClientKey, HandlerKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_FACT_BYTES: usize = 4 * 1024 * 1024;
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
    if !relative(expected.frontend)
        || !relative(expected.backend)
        || expected.frontend == expected.backend
        || scoped(expected.frontend, expected.backend)
        || scoped(expected.backend, expected.frontend)
    {
        return Err(Refusal::OutsideScope);
    }
    let meta: IndexMetadata =
        serde_json::from_slice(index.metadata).map_err(|_| Refusal::StaleIndex)?;
    let seal: AnalysisSeal =
        serde_json::from_slice(index.analysis_seal).map_err(|_| Refusal::StaleIndex)?;
    if !lower_hex(expected.snapshot, 40)
        || meta.commit_sha != expected.snapshot
        || seal.manifest_sha256 != expected.manifest_sha256
        || digest(index.manifest) != expected.manifest_sha256
    {
        return Err(Refusal::StaleIndex);
    }
    if angular_bytes.len() > MAX_FACT_BYTES || java_bytes.len() > MAX_FACT_BYTES {
        return Err(Refusal::InvalidDocument);
    }
    if digest(angular_bytes) != expected.angular_facts_sha256
        || digest(java_bytes) != expected.spring_facts_sha256
    {
        return Err(Refusal::WrongInput);
    }
    let manifest: FileManifest =
        serde_json::from_slice(index.manifest).map_err(|_| Refusal::StaleIndex)?;
    if manifest.schema_version != crate::indexer::manifest::MANIFEST_SCHEMA_VERSION
        || manifest
            .scope
            .as_ref()
            .is_none_or(|scope| scope.language.is_some())
    {
        return Err(Refusal::StaleIndex);
    }
    let angular: Angular =
        serde_json::from_slice(angular_bytes).map_err(|_| Refusal::InvalidDocument)?;
    if angular.snapshot != expected.snapshot {
        return Err(Refusal::StaleIndex);
    }
    if angular.schema != "angular-declared-http-facts/v1"
        || !lower_hex(expected.profile_sha256, 64)
        || angular.profile_sha256 != expected.profile_sha256
        || angular.profile.authority != "declared_build_inputs_only"
        || angular.profile.plugin_execution
    {
        return Err(Refusal::WrongProfile);
    }
    if angular.rows.len() > MAX_ROWS {
        return Err(Refusal::InvalidDocument);
    }
    if !lower_hex(expected.http_declaration_sha256, 64)
        || !lower_hex(expected.spring_web_sha256, 64)
    {
        return Err(Refusal::WrongInput);
    }
    for blob in angular.profile.files.iter().chain(&angular.profile.plugins) {
        indexed_blob(&manifest, &blob.file, &blob.sha256)?;
    }
    let mut java_by_route = BTreeMap::new();
    for line in java_bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        if java_by_route.len() >= MAX_ROWS {
            return Err(Refusal::InvalidDocument);
        }
        let java: JavaRow = serde_json::from_slice(line).map_err(|_| Refusal::InvalidDocument)?;
        if java.snapshot != expected.snapshot {
            return Err(Refusal::StaleIndex);
        }
        if java.spring_web_sha256 != expected.spring_web_sha256
            || java.annotation != java.verb.annotation()
            || !route(&java.path)
            || !relative(&java.file)
            || java.start_line == 0
            || !(java.start_line..=java.end_line).contains(&java.mapping_line)
            || java
                .owner
                .split('.')
                .any(|part| part.is_empty() || part.contains(['/', ':', '#']))
            || java.method.is_empty()
            || java.method.contains(['/', ':', '#'])
        {
            return Err(Refusal::WrongInput);
        }
        let file = format!("{}/{}", expected.backend, java.file);
        let size = indexed_blob(&manifest, &file, &java.file_sha256)?;
        span(java.utf8_start, java.utf8_end_exclusive, size)?;
        let key = (java.verb, java.path.clone());
        if java_by_route.insert(key, (file, java)).is_some() {
            return Err(Refusal::AmbiguousRoute);
        }
    }
    let mut seen = BTreeSet::new();
    let mut pending = Vec::new();
    let mut requested_handlers = BTreeSet::new();
    for fact in angular.rows {
        let site = &fact.site;
        if !scoped(&site.blob.file, expected.frontend) {
            return Err(Refusal::OutsideScope);
        }
        if site.line == 0
            || !route(&fact.path)
            || !seen.insert((site.blob.file.clone(), site.start, site.end))
        {
            return Err(Refusal::InvalidDocument);
        }
        let size = indexed_blob(&manifest, &site.blob.file, &site.blob.sha256)?;
        span(site.start, site.end, size)?;
        let signatures = fact
            .evidence
            .iter()
            .filter(|e| e.kind == "http-client-signature")
            .count();
        if signatures != 1 {
            return Err(Refusal::WrongInput);
        }
        for e in &fact.evidence {
            let b = &e.blob;
            if e.kind == "http-client-signature" {
                if !scoped(&b.file, "node_modules/@angular/common")
                    || b.sha256 != expected.http_declaration_sha256
                {
                    return Err(Refusal::WrongInput);
                }
            } else {
                indexed_blob(&manifest, &b.file, &b.sha256)?;
            }
        }
        let client = ClientKey {
            file: site.blob.file.clone(),
            line: site.line,
            start: site.start,
            end: site.end,
        };
        let route = (fact.verb, fact.path.clone());
        if let Some((file, java)) = java_by_route.get(&route) {
            let handler = HandlerKey {
                file: file.clone(),
                owner: java.owner.rsplit_once('.').map_or_else(
                    || format!(":{}", java.owner),
                    |(pkg, name)| format!("{pkg}:{name}"),
                ),
                method: java.method.clone(),
                start_line: java.start_line,
                end_line: java.end_line,
            };
            requested_handlers.insert(handler.clone());
            pending.push((fact, client, Some((handler, java))));
        } else {
            pending.push((fact, client, None));
        }
    }
    let mut metrics = CandidateReads::default();
    let client_ids = candidates::clients(
        graph,
        pending.iter().map(|(_, key, _)| key.clone()).collect(),
        &mut metrics,
    )?;
    let handler_ids = candidates::handlers(graph, requested_handlers, &mut metrics)?;
    let mut matches = Vec::new();
    for (fact, client, selected) in pending {
        let Some((handler, java)) = selected else {
            continue;
        };
        matches.push(Match {
            client_id: client_ids.get(&client).ok_or(Refusal::MissingNode)?.clone(),
            handler_id: handler_ids
                .get(&handler)
                .ok_or(Refusal::MissingNode)?
                .clone(),
            client_line: client.line,
            handler_start_line: java.start_line,
            verb: fact.verb,
            path: fact.path,
            client_utf8: [client.start, client.end],
            handler_utf8: [java.utf8_start, java.utf8_end_exclusive],
            javac_error_count: java.javac_error_count,
        });
    }
    matches.sort_by(|a, b| a.client_id.cmp(&b.client_id));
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

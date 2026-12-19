//! Read-only transport for query_graph(graph="compiler-http"). Supplied facts
//! are never read from paths. Only three fixed index sidecars are opened.
use crate::{
    compiler_http::{self, Expected, IndexEvidence, Refusal},
    graph_store::{seal::seal_path, GraphStore},
    indexer::manifest::{manifest_path, MAX_MANIFEST_BYTES},
    response_budget::MAX_RESPONSE_CHARS,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    time::SystemTime,
};

// source: provisional heuristic, 256 KiB for each metadata or seal file;
// the manifest has its own existing bound. Calibrate by recording each
// sidecar's size on pinned cold, warm and imported fixture indexes.
const SMALL_SIDECAR: u64 = 256 * 1024;
// source: provisional heuristic, documented 2 MiB combined decoded inline
// fact fields in docs/angular-spring-http-contract.md. Calibrate using nominal
// 128- and 512-pair runs, recording combined fact bytes and parse times.
const MAX_INPUT: usize = 2 * 1024 * 1024;
const AUTHORITY: &str = "compiler_facts_supplied_routing_not_attested";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request<'a> {
    snapshot: &'a str,
    manifest_sha256: &'a str,
    profile_sha256: &'a str,
    angular_facts_sha256: &'a str,
    spring_facts_sha256: &'a str,
    http_declaration_sha256: &'a str,
    spring_web_sha256: &'a str,
    frontend: &'a str,
    backend: &'a str,
    angular_facts_json: &'a str,
    spring_facts_jsonl: &'a str,
}

impl Request<'_> {
    fn expected(&self) -> Expected<'_> {
        Expected {
            snapshot: self.snapshot,
            manifest_sha256: self.manifest_sha256,
            profile_sha256: self.profile_sha256,
            angular_facts_sha256: self.angular_facts_sha256,
            spring_facts_sha256: self.spring_facts_sha256,
            http_declaration_sha256: self.http_declaration_sha256,
            spring_web_sha256: self.spring_web_sha256,
            frontend: self.frontend,
            backend: self.backend,
        }
    }
}

/// A coherence check for a local private index, not an OS isolation boundary.
#[derive(PartialEq, Eq)]
struct Stamp {
    bytes: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
}
impl Stamp {
    fn of(meta: fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        if !meta.is_file() {
            return None;
        }
        Some(Self {
            bytes: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
        })
    }
    fn at(path: &Path) -> Option<Self> {
        Self::of(fs::symlink_metadata(path).ok()?)
    }
}

fn bounded_read(path: &Path, max: u64) -> Option<Vec<u8>> {
    let before = Stamp::at(path)?;
    if before.bytes > max {
        return None;
    }
    let file = File::open(path).ok()?;
    if Stamp::of(file.metadata().ok()?)? != before {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != before.bytes || Stamp::at(path)? != before {
        return None;
    }
    Some(bytes)
}

/// Recheck the manifest without keeping a second, potentially large copy.
fn same_bytes(path: &Path, expected: &[u8]) -> bool {
    fn check(path: &Path, expected: &[u8]) -> Option<bool> {
        let start = Stamp::at(path)?;
        if start.bytes != expected.len() as u64 {
            return Some(false);
        }
        let mut file = File::open(path).ok()?;
        if Stamp::of(file.metadata().ok()?)? != start {
            return Some(false);
        }
        let mut buffer = vec![0u8; 64 * 1024];
        for chunk in expected.chunks(buffer.len()) {
            let buffer = &mut buffer[..chunk.len()];
            file.read_exact(buffer).ok()?;
            if buffer != chunk {
                return Some(false);
            }
        }
        let mut tail = [0];
        Some(file.read(&mut tail).ok()? == 0 && Stamp::at(path)? == start)
    }
    check(path, expected) == Some(true)
}

#[derive(PartialEq, Eq)]
struct Sidecars {
    manifest: Vec<u8>,
    metadata: Vec<u8>,
    seal: Vec<u8>,
}
impl Sidecars {
    fn read(path: &Path) -> Option<Self> {
        let parent = path.parent()?;
        Some(Self {
            manifest: bounded_read(&manifest_path(parent), MAX_MANIFEST_BYTES)?,
            metadata: bounded_read(&parent.join("meta.json"), SMALL_SIDECAR)?,
            seal: bounded_read(&seal_path(path), SMALL_SIDECAR)?,
        })
    }
    fn unchanged(&self, path: &Path) -> bool {
        path.parent().is_some_and(|parent| {
            same_bytes(&manifest_path(parent), &self.manifest)
                && bounded_read(&parent.join("meta.json"), SMALL_SIDECAR).as_ref()
                    == Some(&self.metadata)
                && bounded_read(&seal_path(path), SMALL_SIDECAR).as_ref() == Some(&self.seal)
        })
    }

    fn evidence(&self) -> IndexEvidence<'_> {
        IndexEvidence {
            manifest: &self.manifest,
            metadata: &self.metadata,
            analysis_seal: &self.seal,
        }
    }
}
fn reason(failure: Refusal) -> &'static str {
    match failure {
        Refusal::InvalidDocument => "invalid_facts",
        Refusal::StaleIndex => "snapshot_or_manifest_mismatch",
        Refusal::WrongProfile => "profile_mismatch",
        Refusal::WrongInput => "producer_input_mismatch",
        Refusal::OutsideScope => "scope_mismatch",
        Refusal::MissingNode => "index_node_missing",
        Refusal::AmbiguousNode | Refusal::AmbiguousRoute | Refusal::CandidateLimitExceeded => {
            "ambiguous_facts"
        }
        Refusal::GraphRead => "graph_unavailable",
    }
}

fn correlate(path: &Path, request: Request<'_>) -> Result<Value, &'static str> {
    if request
        .angular_facts_json
        .len()
        .saturating_add(request.spring_facts_jsonl.len())
        > MAX_INPUT
    {
        return Err("facts_size_exceeded");
    }
    super::validate_graph_path_safe(path).map_err(|_| "index_unavailable")?;
    crate::runtime_policy::check_write_allowed(path).map_err(|_| "index_unavailable")?;
    let parent = path
        .parent()
        .ok_or("index_unavailable")?
        .canonicalize()
        .map_err(|_| "index_unavailable")?;
    let graph = parent.join("graph");
    if crate::graph_cache::has_open_handle(&graph) {
        return Err("graph_unavailable");
    }
    let fingerprint = Stamp::at(&graph).ok_or("index_unavailable")?;
    // The engine owns its native graph read/lock, without writer recovery.
    let store = GraphStore::open_sealed_read_only(&graph).map_err(|_| "graph_unavailable")?;
    crate::indexer::require_path_identity(&store).map_err(|_| "index_unavailable")?;
    // Do not load the manifest for an index whose path form we cannot trust.
    let prior = Sidecars::read(&graph).ok_or("index_unavailable")?;
    let result = compiler_http::correlate(
        &store,
        prior.evidence(),
        request.angular_facts_json.as_bytes(),
        request.spring_facts_jsonl.as_bytes(),
        request.expected(),
    )
    .map_err(reason)?;
    if Stamp::at(&graph).as_ref() != Some(&fingerprint) || !prior.unchanged(&graph) {
        return Err("index_changed_during_read");
    }
    let out = json!({
        "stage":3, "tool":"query_graph", "graph":"compiler-http", "status":"ok",
        "authority":AUTHORITY, "approval_binding":"none", "correlation":result,
    });
    if out.to_string().len() > MAX_RESPONSE_CHARS {
        return Err("result_size_exceeded");
    }
    Ok(out)
}

pub(super) fn query(path: &Path, payload: Option<&Value>) -> Value {
    // Strings are borrowed from the request and never interpreted as filenames.
    let result = payload
        .ok_or("invalid_request")
        .and_then(|v| Request::deserialize(v).map_err(|_| "invalid_request"))
        .and_then(|request| correlate(path, request));
    result.unwrap_or_else(|reason| {
        json!({
            "stage":3, "tool":"query_graph", "graph":"compiler-http", "status":"unknown",
            "authority":AUTHORITY, "approval_binding":"none", "reason":reason,
        })
    })
}

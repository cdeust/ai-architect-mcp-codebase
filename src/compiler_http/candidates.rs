//! Two bounded scans with exact key matching in Rust, never a scan per fact.
use super::{relative, Refusal};
use crate::graph_store::{GraphStore, READ_QUERY_TIMEOUT_MS};
use lbug::{LogicalType, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Graph IDs and the manifest share one case-sensitive path form. A literal
/// Unix backslash can never stand in for the slash in an evidence path.
fn split_id(id: &str) -> Option<(&str, &str)> {
    let (path, rest) = id.split_once("::")?;
    relative(path).then_some((path, rest))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CandidateReads {
    pub queries: usize,
    pub candidate_rows: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ClientKey {
    pub file: String,
    pub line: u64,
    pub start: u64,
    pub end: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct HandlerKey {
    pub file: String,
    pub owner: String,
    pub method: String,
    pub start_line: u64,
    pub end_line: u64,
}

trait CandidateKey: Ord + Sized {
    const QUERY: &'static str;
    fn file(&self) -> &str;
    fn line(&self) -> u64;
    fn from_row(row: &[String]) -> Option<Self>;
}

impl CandidateKey for ClientKey {
    // Split only at the first identifier separator (paths cannot contain ':').
    const QUERY: &'static str = "MATCH (c:CallSite) WHERE c.language = 'typescript' AND concat(split_part(c.id, '::', 1), ':', CAST(c.line AS STRING)) IN $coordinates RETURN c.id, c.line";
    fn file(&self) -> &str {
        &self.file
    }
    fn line(&self) -> u64 {
        self.line
    }
    fn from_row(row: &[String]) -> Option<Self> {
        let [id, line] = row else { return None };
        let (file, rest) = split_id(id)?;
        let (_, span) = rest.rsplit_once('#')?;
        let (start, end) = span.split_once('-')?;
        Some(Self {
            file: file.to_owned(),
            line: line.parse().ok()?,
            start: start.parse().ok()?,
            end: end.parse().ok()?,
        })
    }
}
impl CandidateKey for HandlerKey {
    // Count all structural owners before using their persisted Java identity.
    // An unowned method or one with several owner edges is not evidence.
    const QUERY: &'static str = "MATCH (m:Method) WHERE m.language = 'java' AND concat(split_part(m.id, '::', 1), ':', CAST(m.start_line AS STRING)) IN $coordinates OPTIONAL MATCH (o)-[:HasMethod_Struct_Method|HasMethod_Enum_Method|HasMethod_Trait_Method]->(m) RETURN m.id, m.name, m.start_line, m.end_line, count(o), min(o.java_owner), min(o.language)";
    fn file(&self) -> &str {
        &self.file
    }
    fn line(&self) -> u64 {
        self.start_line
    }
    fn from_row(row: &[String]) -> Option<Self> {
        let [id, method, start, end, count, owner, language] = row else {
            return None;
        };
        let (file, rest) = split_id(id)?;
        let (class, suffix) = rest.split_once("::")?;
        let (same_method, _) = suffix.rsplit_once('#')?;
        let (_, owner_name) = owner.split_once(':')?;
        if count != "1" || language != "java" || same_method != method || owner_name != class {
            return None;
        }
        Some(Self {
            file: file.to_owned(),
            owner: owner.to_owned(),
            method: method.to_owned(),
            start_line: start.parse().ok()?,
            end_line: end.parse().ok()?,
        })
    }
}

// Rows selected by file and line can include innocent calls/symbols that do
// not match the precise fact. Keep a fixed overscan cap; if we cannot read the
// complete candidate set we cannot decide uniqueness, so refuse the view.
const CANDIDATE_CAP: usize = super::MAX_ROWS * 4;

fn load<K: CandidateKey>(
    graph: &GraphStore,
    keys: BTreeSet<K>,
    metrics: &mut CandidateReads,
) -> Result<BTreeMap<K, String>, Refusal> {
    if keys.is_empty() {
        return Ok(BTreeMap::new());
    }
    // The accepted evidence path cannot contain a colon.
    // Bind exact pairs, not the Cartesian product of file and line lists.
    let mut coordinates = BTreeSet::new();
    for key in &keys {
        let line = i64::try_from(key.line()).map_err(|_| Refusal::InvalidDocument)?;
        coordinates.insert(format!("{}:{line}", key.file()));
    }
    let query = format!("{} LIMIT {}", K::QUERY, CANDIDATE_CAP + 1);
    let params = vec![(
        "coordinates",
        Value::List(
            LogicalType::String,
            coordinates.into_iter().map(Value::String).collect(),
        ),
    )];
    metrics.queries += 1;
    let rows = graph
        .execute_read_only_query_params(&query, params, READ_QUERY_TIMEOUT_MS)
        .map_err(|_| Refusal::GraphRead)?
        .rows;
    metrics.candidate_rows += rows.len();
    if rows.len() > CANDIDATE_CAP {
        return Err(Refusal::CandidateLimitExceeded);
    }
    let mut matched = BTreeMap::new();
    for row in rows {
        if let Some(key) = K::from_row(&row) {
            if keys.contains(&key) && matched.insert(key, row[0].clone()).is_some() {
                return Err(Refusal::AmbiguousNode);
            }
        }
    }
    if matched.len() != keys.len() {
        return Err(Refusal::MissingNode);
    }
    Ok(matched)
}

pub(super) fn clients(
    graph: &GraphStore,
    keys: BTreeSet<ClientKey>,
    metrics: &mut CandidateReads,
) -> Result<BTreeMap<ClientKey, String>, Refusal> {
    load(graph, keys, metrics)
}

pub(super) fn handlers(
    graph: &GraphStore,
    keys: BTreeSet<HandlerKey>,
    metrics: &mut CandidateReads,
) -> Result<BTreeMap<HandlerKey, String>, Refusal> {
    load(graph, keys, metrics)
}

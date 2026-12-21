use ai_architect_mcp::{
    compiler_http::{
        correlate, correlate_with_metrics, CandidateReads, Expected, IndexEvidence, Refusal,
    },
    graph_store::{cypher_str, GraphStore},
    indexer::manifest::{hash_bytes as hash, FileManifest, FileState, IndexScope},
};
use serde_json::{json, Value};
use std::fs;

#[path = "compiler_http/fixtures.rs"]
mod fixtures;
use fixtures::*;
#[path = "compiler_http/candidate_bounds.rs"]
mod candidate_bounds;
#[path = "compiler_http/input_pins.rs"]
mod input_pins;
#[path = "compiler_http/jhipster_replay.rs"]
mod jhipster_replay;
#[path = "compiler_http/linkage.rs"]
mod linkage;
#[cfg(unix)]
#[path = "compiler_http/path_identity.rs"]
mod path_identity;

// lib.rs — the whole server. `src/main.rs` calls `server::main` and holds nothing else.
//
// The public modules are the library's API: the integration tests, the workspace's own tools and downstream users
// import them. The others belong to the server.

pub mod ambiguity_policy;
pub mod artifact;
pub mod atomic_file;
pub mod bridge;
pub mod call_evidence;
pub mod clustering;
pub mod cochange;
pub mod codebase_brief;
pub mod compiler_http;
pub mod doc_claims;
pub mod epistemic;
pub mod git_diff;
pub mod git_provenance;
pub mod graph_store;
pub mod history;
pub mod hook_augment;
pub mod host_install;
pub mod indexer;
pub mod input_document;
pub mod language_provider;
pub mod lsp_client;
pub mod lsp_resolver;
pub mod macro_expansion;
pub mod parser;
pub mod prd_input;
pub mod prd_validator;
pub mod resolver;
pub mod resolver_layers;
pub mod response_budget;
pub mod runtime_policy;
pub mod search;
pub mod security_gates;
pub mod semantic_diff;
pub mod server;
pub mod simplification;
pub mod stdlib_index;
#[cfg(test)]
mod test_support;
pub mod token_surface;
pub mod tool_schemas;
pub mod wiki;
pub mod write_diagnostics;

mod cli;
mod decisions;
mod graph_cache;
mod graph_freshness;
mod java_unit;
mod mcp_prompts;
mod measured_rates;
mod stdio_frame;
mod tool_profile;

mod analyze_handlers;
mod brief_handlers;
mod cluster_handlers;
mod context_handlers;
mod doc_claims_handlers;
mod finding_extract;
mod finding_index;
mod finding_refine;
mod handler_util;
mod history_handlers;
mod indexing_handlers;
mod indexing_handlers_coverage;
mod indexing_handlers_missed;
mod prd_handlers;
mod process_impact_handlers;
mod query_handlers;
mod search_context_handlers;
mod symbol_handlers;
mod trace_ingest;
mod verification_core;
mod verification_ops;
mod verify_handlers;
mod wiki_handlers;

pub(crate) use analyze_handlers::*;
pub(crate) use brief_handlers::run_build_codebase_brief;
pub(crate) use cluster_handlers::run_cluster_graph;
pub(crate) use context_handlers::*;
pub(crate) use doc_claims_handlers::*;
pub(crate) use finding_extract::*;
pub(crate) use finding_refine::*;
#[cfg(test)]
pub(crate) use history_handlers::*;
pub(crate) use indexing_handlers::*;
pub(crate) use prd_handlers::*;
pub(crate) use process_impact_handlers::*;
pub(crate) use query_handlers::*;
pub(crate) use search_context_handlers::*;
#[cfg(test)]
pub(crate) use server::dispatch_tool;
pub(crate) use symbol_handlers::*;
pub(crate) use trace_ingest::*;
pub(crate) use verification_ops::*;
pub(crate) use verify_handlers::run_verify_codebase_changes;
pub(crate) use wiki_handlers::run_export_wiki_skeleton;

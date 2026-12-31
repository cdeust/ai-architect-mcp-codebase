// clustering — Stage 3c: community detection + process tracing.
//
// Clustering: Louvain algorithm (Blondel et al. 2008, J Stat Mech P10008)
// implemented in Rust inline (Branch C — lbug 0.15.3 algo extension
// requires network download, unavailable in-process).
// Post-processing: C2 repair pass splits disconnected communities
// (Traag et al. 2019, Scientific Reports 9(1), 5233, section 3.2).
//
// Process tracing: BFS from entry points along Calls edges.
// source: stages/stage-3c.md §2, §3

mod community;
mod impact;
mod impact_context;
mod impact_facts;
mod impact_other_owner;
mod impact_reasons;
mod impact_sites;
mod impact_value_reads;
mod process;

// ---------------------------------------------------------------------------
// Symbol labels eligible for clustering — source: stage-3c.md §2.4
// ---------------------------------------------------------------------------

pub(crate) const SYMBOL_LABELS: &[&str] = &[
    "Function",
    "Method",
    "Struct",
    "Enum",
    "Trait",
    "Constant",
    "TypeAlias",
    "Module",
];

pub(crate) use community::page_request;
pub use community::{
    cluster_graph, cluster_id_from_community_id, collect_cluster_memberships, ClusterMembership,
    ClusteringResult,
};
pub use impact::{get_impact, impact_digests, ImpactDigest, ImpactNode, ImpactResult};
pub use impact_context::summarize as summarize_caller_contexts;
pub(crate) use impact_facts::bare_name;
pub use impact_reasons::outside_target_sites_query;
pub use impact_sites::UnresolvedSite;
pub use process::{get_processes, trace_processes, ProcessInfo};

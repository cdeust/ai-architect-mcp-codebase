//! The prompts that the server can publish: their names, their descriptions and their arguments.

/// A single declared prompt argument. Every argument carries `name`, `title`,
/// `description`, and `required` (issue #65 criterion 2).
pub(super) struct ArgSpec {
    pub(super) name: &'static str,
    pub(super) title: &'static str,
    pub(super) description: &'static str,
    pub(super) required: bool,
}

/// A prompt's static metadata (everything except the profile-dependent steps
/// and the argument-substituted body).
pub(super) struct PromptMeta {
    pub(super) name: &'static str,
    pub(super) title: &'static str,
    pub(super) description: &'static str,
    pub(super) args: &'static [ArgSpec],
}

const EXPLORE: PromptMeta = PromptMeta {
    name: "explore_codebase",
    title: "Explore codebase",
    description: "Graph-first structural discovery: index/resolve then query, \
                  look up, and search a codebase to answer a question.",
    args: &[
        ArgSpec {
            name: "project",
            title: "Project",
            description: "Absolute path to the codebase to index and explore.",
            required: true,
        },
        ArgSpec {
            name: "question",
            title: "Question",
            description: "Architecture or implementation question to investigate.",
            required: true,
        },
    ],
};

const REVIEW: PromptMeta = PromptMeta {
    name: "review_change_impact",
    title: "Review change impact",
    description: "Map a change's blast radius: affected symbols, reverse \
                  dependencies, communities, processes, and risks.",
    args: &[
        ArgSpec {
            name: "project",
            title: "Project",
            description: "Absolute path to the indexed codebase.",
            required: true,
        },
        ArgSpec {
            name: "change",
            title: "Change",
            description: "The change, symbol, or area whose impact to review.",
            required: true,
        },
        ArgSpec {
            name: "base_branch",
            title: "Base branch",
            description: "Git ref for detect_changes to diff against; defaults to main.",
            required: false,
        },
    ],
};

const VERIFY: PromptMeta = PromptMeta {
    name: "verify_finding",
    title: "Verify a finding",
    description: "Drive the finding lifecycle: extract, refine, open a \
                  clarification session, and finalize a verified receipt.",
    args: &[
        ArgSpec {
            name: "run_id",
            title: "Run ID",
            description: "The run under output_dir whose finding is being verified.",
            required: true,
        },
        ArgSpec {
            name: "finding_id",
            title: "Finding ID",
            description: "The finding to extract, refine, and verify.",
            required: true,
        },
    ],
};

const GROUND_PRD: PromptMeta = PromptMeta {
    name: "ground_prd",
    title: "Ground a PRD on the graph",
    description: "Bundle graph intel for a verified finding or a free-text \
                  feature, then validate the generated PRD against the graph.",
    args: &[
        ArgSpec {
            name: "project",
            title: "Project",
            description: "Absolute path to the resolved+clustered codebase graph.",
            required: true,
        },
        ArgSpec {
            name: "target",
            title: "Target",
            description: "A verified finding_id, or a free-text feature description \
                          to ground directly against the graph.",
            required: true,
        },
    ],
};

/// Every prompt the server can publish, in list order. Which of these is
/// actually offered depends on the active profile (see `is_available`).
pub(super) const ALL_PROMPTS: [&PromptMeta; 4] = [&EXPLORE, &REVIEW, &VERIFY, &GROUND_PRD];

pub(super) fn meta_by_name(name: &str) -> Option<&'static PromptMeta> {
    ALL_PROMPTS.into_iter().find(|m| m.name == name)
}

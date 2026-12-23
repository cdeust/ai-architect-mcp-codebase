//! The cells and the answers of `prd_claim.tsv`, which `rattle/prd_claim` proves.

use super::decision;

decision! {
    /// What settles a claim.
    pub(crate) answers Route {
        /// The graph has the symbol.
        Resolved = "resolved",
        /// Whether anything has its name.
        ByName = "by_name",
        /// Whether the graph covers its file.
        ByFile = "by_file",
        /// Nothing: the claim says of no symbol that it is there.
        Unsettled = "unscored",
    }
}

decision! {
    /// A claim of the text.
    pub(crate) cells Claim in "prd_claim.tsv" "claim" {
        is_resolved,
        /// It is a word between backticks, not a claim of the contract.
        backticked,
        /// It modifies, removes or renames the symbol.
        is_there_already,
    }
    gives Route
}

decision! {
    pub(crate) answers Sight {
        /// Nothing in the graph has this name.
        Absent = "absent",
        Unscored = "unscored",
    }
}

decision! {
    /// The last part of a claim between backticks.
    pub(crate) cells Name in "prd_claim.tsv" "name" {
        /// It is spelled as a symbol.
        is_a_name,
        /// The search has a symbol to suggest.
        has_a_near_name,
        /// The graph answered.
        was_looked_up,
        is_known,
    }
    gives Sight
}

decision! {
    pub(crate) answers Cover {
        /// The graph covers the file and has no such symbol.
        Contradicted = "hallucinated",
        NoParser = "no_parser",
        NotIndexed = "not_indexed",
    }
}

decision! {
    /// The file of a claim of the contract.
    pub(crate) cells Cited in "prd_claim.tsv" "file" {
        names_a_file,
        /// Its extension is one that no parser reads.
        has_no_parser,
        is_indexed,
    }
    gives Cover
}

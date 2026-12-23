//! The cells and the answers of `doc_claims.tsv`, which `rattle/doc_claims` proves.

use super::decision;

decision! {
    /// Whether a claim is checked, and if not, why.
    pub(crate) answers Anchor {
        Checked = "checked",
        FileUnread = "file_unread",
        NoText = "no_text",
        /// The file has fewer lines.
        NoLine = "no_line",
        /// The text isn't at the line that the claim names.
        TextElsewhere = "text_elsewhere",
        KindUnknown = "kind_unknown",
    }
}

decision! {
    /// What a claim is about.
    pub(crate) answers Subject {
        Unnamed = "unnamed",
        Absent = "absent",
        One = "one",
        Ambiguous = "ambiguous",
    }
}

decision! {
    /// What is said of a thing that a document says is there.
    pub(crate) answers Existence {
        Exists = "exists",
        /// That the graph doesn't have it is no proof against the document.
        NotFound = "not_found",
        /// The graph couldn't have it, or its path is refused.
        Undecided = "undecided",
    }
}

decision! {
    /// What one declaration says of who can use the item.
    pub(crate) answers Access {
        Public = "public",
        /// It is open to a part of the crate.
        Restricted = "restricted",
        Private = "private",
        /// The graph records no visibility for its kind.
        KindSilent = "kind_silent",
        LanguageUnread = "language_unread",
        /// It is as visible as the trait.
        OfTrait = "of_trait",
        /// A method without a word is private in a type and public in a trait, and the graph
        /// doesn't say which it is.
        EitherWay = "either_way",
        WordUnknown = "word_unknown",
    }
}

decision! {
    /// What a claim gets.
    pub(crate) answers Ruling {
        Supported = "supported",
        Contradicted = "contradicted",
        /// It claims more than the graph has, and the graph can lack some.
        MoreMayExist = "more_may_exist",
        /// It is true of some builds and false of others.
        BuildDependent = "build_dependent",
        /// Nobody read the source, so the graph's count can only support a claim.
        Unestablished = "unestablished",
        /// The source isn't what the graph was made of.
        SourceDisagrees = "source_disagrees",
        /// Declarations under different build conditions differ.
        TwinsDisagree = "twins_disagree",
        /// One declaration doesn't say.
        AccessUnknown = "access_unknown",
    }
}

decision! {
    /// Whether the harness surely compiles and runs what is declared, and if not, why.
    pub(crate) answers Compiled {
        Counted = "counted",
        NotRust = "not_rust",
        GraphTooOld = "graph_too_old",
        FileUnknown = "file_unknown",
        TargetNotRun = "target_not_run",
        FileGated = "file_gated",
        SourceUnread = "source_unread",
        NotAtLine = "not_at_line",
        /// The compiler doesn't run a test inside a function.
        Nested = "nested",
        /// An attribute depends on the build.
        Conditional = "conditional",
        Gated = "gated",
    }
}

decision! {
    /// What is found where the claim says that it was read.
    pub(crate) cells Claim in "doc_claims.tsv" "anchor" {
        file_read,
        text_given,
        line_in_file,
        text_at_line,
        kind_known,
    }
    gives Anchor
}

decision! {
    /// What has the name that the claim gives.
    pub(crate) cells Name in "doc_claims.tsv" "subject" {
        given,
        some_match,
        several_match,
    }
    gives Subject
}

decision! {
    /// Where the thing is found.
    pub(crate) cells Trace in "doc_claims.tsv" "existence" {
        in_graph,
        /// It is a file of the repository.
        in_repository,
        /// It is outside what the graph covers, or can't be looked for.
        undecidable,
    }
    gives Existence
}

decision! {
    /// What the graph says of one declaration.
    pub(crate) cells Declaration in "doc_claims.tsv" "access" {
        /// The graph records a visibility for its kind.
        kind_has_access,
        /// It is Rust, whose words this check knows.
        language_read,
        bare_pub,
        /// It has `pub(..)`.
        restricted_pub,
        no_word,
        method,
        /// It is in an `impl` of a trait.
        of_trait,
    }
    gives Access
}

decision! {
    /// What the declarations of one item say, which can be several under different build
    /// conditions.
    pub(crate) cells Declarations in "doc_claims.tsv" "is_public" {
        some_public,
        some_not_public,
        some_unknown,
    }
    gives Ruling
}

decision! {
    /// What is known of the file of a test or a proof.
    pub(crate) cells File in "doc_claims.tsv" "file" {
        rust_source,
        /// The graph records what builds a file.
        columns_recorded,
        in_graph,
        /// A target that the harness runs reaches it.
        target_run,
        /// It has a build condition other than the harness's own.
        gated,
        source_read,
    }
    gives Compiled
}

decision! {
    /// What the source says of one test or proof.
    pub(crate) cells Function in "doc_claims.tsv" "function" {
        /// The source has a function at the graph's line.
        at_line,
        nested,
        /// An attribute of it depends on the build.
        conditional,
        /// It has a build condition other than the harness's own.
        gated,
    }
    gives Compiled
}

decision! {
    /// How a claimed count of tests or proofs compares with two that are known: how many surely
    /// run, and how many are declared.
    pub(crate) cells Total in "doc_claims.tsv" "count" {
        /// It claims a least number, and not an exact one.
        at_least,
        below_surely_run,
        above_surely_run,
        below_declared,
        above_declared,
    }
    gives Ruling
}

decision! {
    /// How a claimed count of an enum's variants compares with two that are known: those that every
    /// build has, and those that are declared.
    pub(crate) cells Shape in "doc_claims.tsv" "variants" {
        /// It is Rust, whose source this check reads.
        language_read,
        /// The source declares as many as the graph has.
        source_agrees,
        at_least,
        below_in_every_build,
        above_in_every_build,
        below_declared,
        above_declared,
    }
    gives Ruling
}

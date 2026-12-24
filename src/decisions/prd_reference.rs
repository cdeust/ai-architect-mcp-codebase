//! The cells and the answers of `prd_reference.tsv`, which `rattle/prd_reference` proves.

use super::decision;

decision! {
    /// What a word of the text cites.
    pub(crate) answers Word {
        Skipped = "skipped",
        /// A word of the search.
        Plain = "plain",
        Path = "path",
        Name = "name",
        /// Spelled as code, but neither a name nor a path.
        NotAName = "not_a_name",
    }
}

decision! {
    /// A word of the text.
    pub(crate) cells Token in "prd_reference.tsv" "word" {
        /// It stands between backquotes.
        verbatim,
        /// It is spelled as code.
        explicit,
        /// It is long enough for a word of the search.
        is_long_enough,
        is_empty,
        is_a_path,
        is_a_name,
    }
    gives Word
}

decision! {
    /// What the graph has for a cited path.
    pub(crate) answers Held {
        File = "file",
        /// The file that alone has this name.
        NamedFile = "named_file",
        Directory = "directory",
        SeveralFiles = "several_files",
        NoPath = "no_path",
    }
}

decision! {
    /// A path that the text cites.
    pub(crate) cells Cited in "prd_reference.tsv" "path" {
        is_a_file,
        has_a_slash,
        one_file_has_the_name,
        several_files_have_the_name,
        is_a_directory,
    }
    gives Held
}

decision! {
    /// Where a cited path places a name.
    pub(crate) answers Bound {
        InFile = "in_file",
        /// Under the directory.
        Below = "below",
        /// In a file that the graph does not have, where nothing is.
        InNothing = "in_nothing",
        /// The path says nothing of a place.
        Unbound = "unbound",
    }
}

decision! {
    /// A cited path, when it says where a name is.
    pub(crate) cells Located in "prd_reference.tsv" "scope" {
        is_a_file,
        is_a_directory,
        /// The end of file names (`.test.ts`).
        is_an_ending,
    }
    gives Bound
}

decision! {
    /// Where the text says that a name is.
    pub(crate) answers Place {
        /// In its own spelling.
        Qualified = "qualified",
        /// In the files that its clause cites.
        OwnFiles = "own_files",
        /// In those that the text cites, or anywhere if it cites none.
        AllFiles = "all_files",
        Unsaid = "unsaid",
    }
}

decision! {
    /// A name of the text, with the files that the text cites.
    pub(crate) cells Citation in "prd_reference.tsv" "place" {
        is_qualified,
        /// One of its clauses cites several files.
        has_several_own_files,
        has_an_own_file,
        text_has_several_files,
    }
    gives Place
}

decision! {
    /// The declaration that holds the cited call.
    pub(crate) answers Owner {
        Absent = "absent",
        Unique = "unique",
        Ambiguous = "ambiguous",
    }
}

decision! {
    /// The calls of the name in the cited files.
    pub(crate) cells Calls in "prd_reference.tsv" "owner" {
        some_owner,
        several_owners,
        /// One constant has the qualified name of the owner.
        one_constant,
        ends_with_its_name,
    }
    gives Owner
}

decision! {
    /// What a cited name designates.
    pub(crate) answers Finding {
        /// The declaration that fits.
        Declaration = "declaration",
        /// The constant that holds the cited call.
        Constant = "constant",
        NoDeclaration = "no_declaration",
        SeveralDeclarations = "several_declarations",
        SeveralFiles = "several_files",
    }
}

decision! {
    /// What the graph has for a cited name.
    pub(crate) cells Evidence in "prd_reference.tsv" "reference" {
        /// The text does not say in which of its files the name is.
        unsaid,
        some_fits,
        several_fit,
        /// It is a call in a cited file.
        asks_for_owner,
        has_no_owner,
        has_one_owner,
    }
    gives Finding
}

decision! {
    /// What a further hit does to the match of a symbol.
    pub(crate) answers Mode {
        Raised = "raised",
        Unchanged = "unchanged",
    }
}

decision! {
    /// A further hit on a symbol.
    pub(crate) cells Hit in "prd_reference.tsv" "mode" {
        was_verbatim,
        was_exact,
        is_verbatim,
        is_exact,
    }
    gives Mode
}

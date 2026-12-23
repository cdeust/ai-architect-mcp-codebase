//! The cells and the answers of `source_file.tsv`, which `rattle/source_file` proves.

use super::decision;

decision! {
    /// What is taken of a file.
    pub(crate) answers Content {
        Text = "text",
        /// The text, with a mark for each byte that is none.
        Mended = "mended",
        /// Its size.
        Oversized = "oversized",
        /// The reason.
        Unreadable = "unreadable",
    }
}

decision! {
    /// A file that is read.
    pub(crate) cells Reading in "source_file.tsv" "content" {
        was_read,
        is_too_large,
        /// Its bytes are UTF-8.
        is_text,
        is_prose,
    }
    gives Content
}

decision! {
    /// What the walk does with a directory.
    pub(crate) answers Listing {
        Entered = "entered",
        /// It is a gap of the coverage record.
        PassedOver = "passed_over",
        /// The index fails.
        Fatal = "fatal",
    }
}

decision! {
    /// A directory that the walk comes to.
    pub(crate) cells Directory in "source_file.tsv" "directory" {
        was_listed,
        is_the_root,
        /// The system says that this process may not, or cannot, open it.
        is_closed_to_us,
    }
    gives Listing
}

decision! {
    /// What a gap hides from the resolution of the imports.
    pub(crate) answers Hidden {
        Nothing = "nothing",
        /// Whether there is a module at this path.
        ItsPath = "its_path",
        /// Whether there is one at any path.
        AnyModule = "any_module",
    }
}

decision! {
    /// A gap, for the imports of TypeScript: a module of another extension competes with one.
    pub(crate) cells Gap in "source_file.tsv" "typescript" {
        is_oversized,
        is_an_unlisted_directory,
        /// Only its text was not read, by a pass that is not the parser.
        is_known_by_name,
    }
    gives Hidden
}

decision! {
    /// A gap, for the imports of Python.
    pub(crate) cells PythonGap in "source_file.tsv" "python" {
        /// Its extension is that of Python.
        is_a_module,
        is_oversized,
        is_an_unlisted_directory,
    }
    gives Hidden
}

decision! {
    /// Whether the index can say that a module is not there.
    pub(crate) answers Witness {
        /// It can, except for the hidden paths.
        Known = "known",
        Unknown = "unknown",
    }
}

decision! {
    /// What was walked.
    pub(crate) cells Scope in "source_file.tsv" "witness" {
        /// The caller left out files that can hold a module.
        is_partial,
        /// A gap hides any module.
        some_gap_hides_any,
    }
    gives Witness
}

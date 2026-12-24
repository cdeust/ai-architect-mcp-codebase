//! The cells and the answers of `security_gates.tsv`, which `rattle/security_gates` proves.

use super::decision;

decision! {
    /// What a gate says of a symbol. A name begins with the severity.
    pub(crate) answers Finding {
        Nothing = "none",
        /// No parser marks unsafe code in its language.
        LanguageNotChecked = "info:language_not_checked",
        /// The graph is older than the marks.
        MarksNotRecorded = "info:marks_not_recorded",
        /// Only functions and methods are marked.
        NotCallable = "info:not_callable",
        /// The graph doesn't say which file it is in.
        FileUnknown = "info:file_unknown",
        Warning = "warning",
        /// The change fails.
        Critical = "critical",
    }
}

decision! {
    /// What the graph says of the symbols that are grouped with it.
    pub(crate) cells Neighbours in "security_gates.tsv" "auth_critical_touch" {
        /// Its community has a symbol whose name is one of authentication.
        shares_community,
    }
    gives Finding
}

decision! {
    /// What the graph says of unsafe code in the symbol.
    pub(crate) cells Marks in "security_gates.tsv" "unsafe_symbol" {
        /// A parser marks unsafe code in its language.
        language_checked,
        /// The graph has the column of the marks.
        marks_recorded,
        /// It is a function or a method.
        callable,
        /// One of its declarations is marked.
        marked_unsafe,
    }
    gives Finding
}

decision! {
    /// What the graph says of who can use the symbol.
    pub(crate) cells Surface in "security_gates.tsv" "public_api_change" {
        declared_pub,
        /// It is directly in its file, in no module of it.
        defined_by_file,
    }
    gives Finding
}

decision! {
    /// What the graph says of the imports of the symbol's file.
    pub(crate) cells Imports in "security_gates.tsv" "unresolved_imports" {
        file_known,
        /// The graph has the column that says which imports are resolved.
        marks_recorded,
        /// At least one.
        some_unresolved,
        /// More than one.
        several_unresolved,
    }
    gives Finding
}

decision! {
    /// What the graph says of the tests of the symbol.
    pub(crate) cells Coverage in "security_gates.tsv" "test_coverage_gap" {
        /// A process that begins at a test goes through it.
        reached_by_test,
    }
    gives Finding
}

decision! {
    /// Whether the graph has the symbol at all.
    pub(crate) cells Input in "security_gates.tsv" "input_unresolved" {
        found,
    }
    gives Finding
}

// parser::language — the Language enum and its extension/string detection.
// Split from parser/mod.rs to keep files under the 300-line limit. Pure move.

// ---------------------------------------------------------------------------
// Supported languages
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Java,
    Kotlin,
    Swift,
    ObjC,
    C,
    Cpp,
    Go,
    /// Shallow-path language (ADR-0056): node-kind rows only, no deep
    /// extraction. See `spec::ruby`.
    Ruby,
    /// Read by hand, without a tree-sitter grammar (ADR-0070). See `parser::cobol`.
    Cobol,
    /// source: ADR-0069. See `spec::csharp`.
    CSharp,
}

impl Language {
    /// Detects language from file extension. Returns None for unsupported.
    ///
    /// Ambiguity policy — a few extensions do not map 1:1 to a grammar. Each is
    /// resolved to the most common case below; when a file is mapped to a
    /// grammar that doesn't fit it, tree-sitter recovers into ERROR/MISSING
    /// nodes and `ParseResult.parse_errors` (see stage-3.md §10.5) becomes
    /// non-zero — so a mis-detection is observable rather than silent. Callers
    /// that know better can override via `from_str_opt` (the tool's `language:`
    /// arg). The specific rulings:
    ///   - `.h`  → C here, the answer when nothing else is known. The indexer
    ///     does not stop at it: `parser::header_dialect::header_language` picks
    ///     the grammar of each `.h` from the language filter or, without one,
    ///     from C++ constructs in the header itself (#399).
    ///   - `.mm` → ObjC. This is Objective-C++; the Objective-C grammar covers
    ///     the ObjC constructs and embedded C, but NOT full C++ (templates,
    ///     namespaces) — those portions become parse_errors. Full fidelity would
    ///     need a dedicated ObjC++ grammar, which tree-sitter has no crate for.
    ///   - `.js/.jsx/.mjs/.cjs` → TypeScript enum, parsed with the TSX grammar
    ///     dialect (see parser::typescript). JS is a syntactic subset of TSX
    ///     (minus type annotations, which JS files don't use), so functions /
    ///     classes / JSX all extract cleanly. source: viz "AST regardless of
    ///     file type" requirement, 2026-06-03.
    ///   - an extension has no case: `A.JAVA` is Java, as a tree that comes from a
    ///     system without lower case writes it. `.C` is C++ for a Unix compiler and
    ///     C in such a tree: `header_dialect` reads the file, as it does for a `.h`.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "rs" => Some(Language::Rust),
            "py" => Some(Language::Python),
            "ts" | "tsx" => Some(Language::TypeScript),
            "java" => Some(Language::Java),
            "kt" | "kts" => Some(Language::Kotlin),
            "swift" => Some(Language::Swift),
            "m" | "mm" => Some(Language::ObjC),
            "c" | "h" => Some(Language::C),
            "cc" | "cpp" | "cxx" | "c++" | "hh" | "hpp" | "hxx" | "ipp" => Some(Language::Cpp),
            "go" => Some(Language::Go),
            "rb" => Some(Language::Ruby),
            "cbl" | "cob" | "cobol" | "cpy" => Some(Language::Cobol),
            "cs" => Some(Language::CSharp),
            "js" | "jsx" | "mjs" | "cjs" => Some(Language::TypeScript),
            _ => None,
        }
    }

    /// Whether the extension of `path` is `ext`, whatever its case.
    pub(crate) fn has_extension(path: &str, ext: &str) -> bool {
        let extension = path.rsplit_once('.').map(|(_, extension)| extension);
        extension.is_some_and(|extension| extension.eq_ignore_ascii_case(ext))
    }

    #[allow(dead_code)]
    pub fn as_str(&self) -> &'static str {
        match self {
            Language::Rust => "rust",
            Language::Python => "python",
            Language::TypeScript => "typescript",
            Language::Java => "java",
            Language::Kotlin => "kotlin",
            Language::Swift => "swift",
            Language::ObjC => "objc",
            Language::C => "c",
            Language::Cpp => "cpp",
            Language::Go => "go",
            Language::Ruby => "ruby",
            Language::Cobol => "cobol",
            Language::CSharp => "csharp",
        }
    }

    /// Parses a language string from the tool schema.
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "rust" => Some(Language::Rust),
            "python" => Some(Language::Python),
            "typescript" => Some(Language::TypeScript),
            "java" => Some(Language::Java),
            "kotlin" => Some(Language::Kotlin),
            "swift" => Some(Language::Swift),
            "objc" | "objective-c" => Some(Language::ObjC),
            "c" => Some(Language::C),
            "cpp" | "c++" => Some(Language::Cpp),
            "go" => Some(Language::Go),
            "ruby" => Some(Language::Ruby),
            "cobol" => Some(Language::Cobol),
            "csharp" | "c#" => Some(Language::CSharp),
            _ => None,
        }
    }
}

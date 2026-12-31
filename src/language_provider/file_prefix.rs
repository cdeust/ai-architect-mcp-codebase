// language_provider::file_prefix — recovering the originating file path from a
// node id or qualified name.
//
// Split from `language_provider/mod.rs` (already past the §4.1 cap) when the
// three copies of the total form were folded into one; the extension table
// and the two functions that read it are one concern.

/// All recognized source-file extensions (without the dot), across every
/// supported language. File-id extraction needs no per-node language: the
/// extension set is effectively disjoint, so the union recognizes any node's
/// originating file. source: parser::Language::from_extension (authoritative).
pub const ALL_EXTENSIONS: &[&str] = &[
    "rs", "py", "ts", "tsx", "java", "kt", "kts", "swift", "m", "mm", "c", "h", "cc", "cpp", "cxx",
    "c++", "hh", "hpp", "hxx", "ipp", "go", "js", "jsx", "mjs", "cjs", "rb", "cs", "cbl", "cob",
    "cobol", "cpy",
];

/// Extract the file-path prefix from a node id or qualified name of the form
/// `<file_path>.<ext>::<rest>`: what stands before the first `::` that follows
/// a known extension, in any case (`A.JAVA::A::run` is of `A.JAVA`), else None.
pub fn extract_file_prefix(id: &str) -> Option<String> {
    let mut end = 0;
    for part in id.split("::") {
        end += part.len();
        // An extension holds no `::`, so it is in the last part. To look for it in the whole path each time would cost the
        // square of the length of a path that holds many.
        let extension = part.rsplit_once('.').map(|(_, extension)| extension);
        if end < id.len() && extension.is_some_and(is_source_extension) {
            return Some(id[..end].to_string());
        }
        end += "::".len();
    }
    None
}

/// Whether a parser reads the files of this extension, in any case.
pub fn is_source_extension(ext: &str) -> bool {
    ALL_EXTENSIONS.iter().any(|it| it.eq_ignore_ascii_case(ext))
}

/// Total form of [`extract_file_prefix`]: the originating file path of a node
/// id or qualified name, or the whole input when no known extension marks the
/// boundary (a bare file path already IS the answer; anything else has no file
/// component to recover and keying on the full string is what the callers
/// want).
///
/// Every consumer that turns a `<file>.<ext>::<rest>` key into a file id wants
/// exactly this, and three of them — `resolver`'s qualified-name and import-id
/// helpers and `lsp_resolver::sites` — each wrote the same
/// `unwrap_or_else(|| id.to_string())` adapter. One home, so a change to the
/// fallback cannot land on one and miss the others.
pub fn extract_file_prefix_or_self(id: &str) -> String {
    extract_file_prefix(id).unwrap_or_else(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Language;

    #[test]
    fn every_extension_read_as_cpp_recovers_its_file_from_a_node_id() {
        for ext in ["cc", "cpp", "cxx", "c++", "hh", "hpp", "hxx", "ipp"] {
            assert_eq!(Language::from_extension(ext), Some(Language::Cpp), "{ext}");
            assert_eq!(
                extract_file_prefix(&format!("dir/a.{ext}::ns::f")),
                Some(format!("dir/a.{ext}")),
                "{ext}"
            );
            let upper = ext.to_uppercase();
            assert_eq!(
                extract_file_prefix(&format!("dir/A.{upper}::ns::f")),
                Some(format!("dir/A.{upper}")),
                "{upper}"
            );
        }
    }

    /// The path that a `.tsx` file imports can end in `.ts` itself: it is no file of the node.
    #[test]
    fn the_file_of_an_import_is_the_one_that_holds_it() {
        let import = "web/page.tsx::..::src::tax.ts::rate";
        assert_eq!(extract_file_prefix(import).as_deref(), Some("web/page.tsx"));
    }

    #[test]
    fn a_name_without_a_file_or_a_rest_has_no_prefix() {
        for id in [
            "",
            "::",
            "a.rs",
            "std::io",
            "dir.d/a::b",
            "a.x::rs::f",
            "v1.0::a",
        ] {
            assert_eq!(extract_file_prefix(id), None, "{id}");
        }
        let odd = [
            ("a.rs::", "a.rs"),
            ("a:::b.c::f", "a:::b.c"),
            ("a.b::c.rs::f", "a.b::c.rs"),
        ];
        for (id, file) in odd {
            assert_eq!(extract_file_prefix(id).as_deref(), Some(file), "{id}");
        }
    }

    /// Unix lets the name of a folder hold `::`. A repository chooses its paths, and each call site is asked for its file.
    #[test]
    fn a_path_full_of_separators_costs_its_length() {
        let path = format!("{}a.rs", "a::".repeat(1_000_000));
        let started = std::time::Instant::now();
        assert_eq!(extract_file_prefix(&format!("{path}::f")), Some(path));
        let spent = started.elapsed();
        assert!(spent < std::time::Duration::from_secs(5), "{spent:?}");
    }
    /// What follows the file can end like a file name too, whatever the order of the list.
    #[test]
    fn the_first_file_name_of_an_id_is_its_file() {
        for (id, file) in [
            ("Api.cs::acme.go::Client", "Api.cs"),
            ("src/Api.cs::Acme.js::Client::Run@3", "src/Api.cs"),
            ("lib/api.go::acme.cs::Client", "lib/api.go"),
        ] {
            assert_eq!(extract_file_prefix(id).as_deref(), Some(file), "{id}");
        }
    }
}

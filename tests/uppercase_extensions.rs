//! A file named `A.JAVA` or `main.PY` is read as `A.java` and `main.py` are: an extension has no case for a parser.

use ai_architect_mcp::clustering::get_impact;
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::indexer::{self, IndexOptions};
use ai_architect_mcp::parser::Language;
use ai_architect_mcp::resolver;
use std::path::{Path, PathBuf};

fn write(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let sources = dir.path().join("src");
    std::fs::create_dir_all(&sources).expect("sources");
    for (name, text) in files {
        std::fs::write(sources.join(name), text).expect("source");
    }
    (dir, sources)
}

fn resolved(sources: &Path, options: &IndexOptions) -> GraphStore {
    let graph = sources.with_file_name("graph");
    indexer::index_codebase_with_language(sources, &graph, options).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    store
}

fn callers(store: &GraphStore, target: &str) -> Vec<String> {
    let impact = get_impact(store, target).expect("impact");
    impact.callers.into_iter().map(|c| c.id).collect()
}

/// `(callee, its callers)` for three calls between two files, whose extensions `case` writes.
fn cross_file_callers(case: fn(&str) -> String) -> Vec<(String, Vec<String>)> {
    let lib = format!("lib.{}", case("h"));
    let caller = format!("#include \"{lib}\"\nint run(void) {{ return total(1); }}\n");
    let defined = format!("#include \"{lib}\"\nint total(int a) {{ return a; }}\n");
    let named = |stem: &str, ext: &str| format!("{stem}.{}", case(ext));
    let (_dir, sources) = write(&[
        (&lib, "int total(int a);\n"),
        (&named("lib", "c"), &defined),
        (&named("main", "c"), &caller),
        (&named("util", "py"), "def price():\n    return 1\n"),
        (
            &named("shop", "py"),
            "from util import price\n\ndef sell():\n    return price()\n",
        ),
        (
            &named("Tax", "java"),
            "class Tax {\n  static int rate() { return 1; }\n}\n",
        ),
        (
            &named("Bill", "java"),
            "class Bill {\n  int sum() { return Tax.rate(); }\n}\n",
        ),
    ]);
    let store = resolved(&sources, &IndexOptions::default());
    let calls = "MATCH (a)-[:Calls_Function_Function|Calls_Method_Method]->(b) RETURN b.id, a.id ORDER BY b.id";
    let rows = store.execute_query(calls).expect("calls").rows;
    let of = |row: &Vec<String>| (row[0].clone(), callers(&store, &row[0]));
    rows.iter().map(of).collect()
}

#[test]
fn a_call_between_two_files_is_resolved_whatever_the_case_of_their_extensions() {
    let lower = cross_file_callers(str::to_string);
    let upper = cross_file_callers(str::to_uppercase);
    assert_eq!(lower.len(), 3, "{lower:?}");
    let unified = |found: &[(String, Vec<String>)]| format!("{found:?}").to_lowercase();
    assert_eq!(unified(&upper), unified(&lower));
    assert!(
        upper.iter().any(|(id, _)| id.contains(".PY::")),
        "{upper:?}"
    );
}

#[test]
fn the_filter_of_a_language_keeps_its_upper_case_files() {
    let (_dir, sources) = write(&[
        ("A.JAVA", "class A {\n  void run() {}\n}\n"),
        ("b.py", "def f():\n    pass\n"),
    ]);
    let options = IndexOptions {
        language_filter: Some(Language::Java),
        ..IndexOptions::default()
    };
    let store = resolved(&sources, &options);
    let files = store
        .execute_query("MATCH (f:File) RETURN f.id")
        .expect("files");
    assert_eq!(files.rows, [["A.JAVA"]]);
    let methods = store
        .execute_query("MATCH (m:Method) RETURN m.name")
        .expect("methods");
    assert_eq!(methods.rows, [["run"]]);
}

/// source: https://gcc.gnu.org/onlinedocs/gcc/Overall-Options.html: `.C` is C++. In a tree that came from a system
/// without lower case it is C, so the text decides, as it does for a `.h`.
#[test]
fn the_text_of_a_dot_upper_c_file_says_whether_it_is_cpp() {
    let (_dir, sources) = write(&[
        (
            "shape.C",
            "namespace geo {\nstruct Shape {\n  int area() { return 1; }\n};\n}\n",
        ),
        ("PLAIN.C", "int plain(void) { return 1; }\n"),
        ("PLAIN.H", "int plain(void);\n"),
    ]);
    let store = resolved(&sources, &IndexOptions::default());
    let rows = store
        .execute_query("MATCH (n:Function) RETURN n.id, n.language UNION ALL MATCH (n:Method) RETURN n.id, n.language")
        .expect("symbols");
    let language = |file: &str| {
        let row = rows.rows.iter().find(|row| row[0].starts_with(file));
        row.unwrap_or_else(|| panic!("no symbol of {file} in {:?}", rows.rows))[1].clone()
    };
    assert_eq!(language("shape.C"), "cpp");
    assert_eq!(language("PLAIN.C"), "c");
}

/// A crate that depends on this one could read the list before the case of an extension stopped to matter.
#[test]
fn the_list_of_extensions_stays_public() {
    let known = ai_architect_mcp::language_provider::ALL_EXTENSIONS;
    assert!(known.contains(&"rs") && known.contains(&"java"));
}

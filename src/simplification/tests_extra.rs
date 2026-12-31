use super::*;
use crate::clustering;
use crate::indexer;
use crate::parser::Language;
use crate::resolver;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn build_lang_snapshot(
    tmp: &Path,
    name: &str,
    rel_file: &str,
    src: &str,
    lang: Language,
) -> (PathBuf, PathBuf) {
    let repo = tmp.join(format!("repo_{name}"));
    let file_path = repo.join(rel_file);
    if let Some(parent) = file_path.parent() {
        fs::create_dir_all(parent).expect("parent dir");
    }
    fs::write(&file_path, src).expect("write source");

    let graph = tmp.join(format!("graph_{name}"));
    let opts = indexer::IndexOptions {
        language_filter: Some(lang),
        ..Default::default()
    };
    indexer::index_codebase_with_language(&repo, &graph, &opts).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    clustering::cluster_graph(&store, 1.0).expect("cluster");
    (repo, graph)
}

#[test]
fn modifying_existing_function_without_diff_fails_closed_and_catches_unsafe() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn entry(x: i32) -> i32 { x + 1 }\n";
    let after_safe = "pub fn entry(x: i32) -> i32 { x + 2 }\n";
    let after_unsafe = "pub fn entry(x: i32) -> i32 { unsafe { x + 2 } }\n";

    let (_, before_graph) = build_lang_snapshot(
        tmp.path(),
        "before",
        "src/lib.rs",
        before_src,
        Language::Rust,
    );
    let (safe_repo, safe_graph) = build_lang_snapshot(
        tmp.path(),
        "after_safe",
        "src/lib.rs",
        after_safe,
        Language::Rust,
    );
    let (unsafe_repo, unsafe_graph) = build_lang_snapshot(
        tmp.path(),
        "after_unsafe",
        "src/lib.rs",
        after_unsafe,
        Language::Rust,
    );

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a_safe = GraphStore::open_or_create(&safe_graph).expect("open safe");
    let res_safe = verify(
        &b,
        &a_safe,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &safe_graph,
            codebase_path: &safe_repo,
            diff_text: None,
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify safe without diff");
    assert!(!res_safe.report.change_scope_complete);
    assert_eq!(
        res_safe.report.verdict,
        VerifyVerdict::Block,
        "omitting diff and base_ref/head_ref must never return pass"
    );

    let a_unsafe = GraphStore::open_or_create(&unsafe_graph).expect("open unsafe");
    let res_unsafe = verify(
        &b,
        &a_unsafe,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &unsafe_graph,
            codebase_path: &unsafe_repo,
            diff_text: None,
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify unsafe without diff");
    assert_eq!(res_unsafe.report.verdict, VerifyVerdict::Block);
    assert!(
        !res_unsafe.report.security_gates.gates_passed,
        "existing function modified to include unsafe must be caught by S2 even without diff: {:?}",
        res_unsafe.report.security_gates
    );
}

#[test]
fn python_public_function_not_flagged_dead_while_private_underscore_is() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "def existing():\n    return 1\n";
    let after_src = "def existing():\n    return 1\n\ndef calculate(x):\n    return x + 1\n\ndef _unused_internal(y):\n    return y * 2\n";
    let diff = "\
diff --git a/pkg.py b/pkg.py
--- a/pkg.py
+++ b/pkg.py
@@ -2,0 +3,6 @@
+def calculate(x):
+    return x + 1
+
+def _unused_internal(y):
+    return y * 2
";
    let (_, before_graph) = build_lang_snapshot(
        tmp.path(),
        "py_before",
        "pkg.py",
        before_src,
        Language::Python,
    );
    let (after_repo, after_graph) = build_lang_snapshot(
        tmp.path(),
        "py_after",
        "pkg.py",
        after_src,
        Language::Python,
    );

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: Some(diff),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify python");

    let dead_names: Vec<&str> = res
        .report
        .simplification
        .dead_symbols
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert!(
        !dead_names.contains(&"calculate"),
        "public python function must not be flagged dead: {dead_names:?}"
    );
    assert!(
        dead_names.contains(&"_unused_internal"),
        "private underscore python helper must be flagged dead: {dead_names:?}"
    );
}

#[test]
fn rust_enum_with_variants_produces_zero_dangling_references_and_passes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src =
        "pub enum Status { Active, Pending }\npub fn ok() -> Status { Status::Active }\n";
    let after_src =
        "pub enum Status { Active, Pending, Done }\npub fn ok() -> Status { Status::Done }\n";
    let diff = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,2 +1,2 @@
-pub enum Status { Active, Pending }
-pub fn ok() -> Status { Status::Active }
+pub enum Status { Active, Pending, Done }
+pub fn ok() -> Status { Status::Done }
";
    let (_, before_graph) = build_lang_snapshot(
        tmp.path(),
        "enum_before",
        "src/lib.rs",
        before_src,
        Language::Rust,
    );
    let (after_repo, after_graph) = build_lang_snapshot(
        tmp.path(),
        "enum_after",
        "src/lib.rs",
        after_src,
        Language::Rust,
    );

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a = GraphStore::open_or_create(&after_graph).expect("open after");
    let res = verify(
        &b,
        &a,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &after_repo,
            diff_text: Some(diff),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify enum");

    assert_eq!(res.report.semantic_diff.dangling_references, 0);
    assert_eq!(res.report.verdict, VerifyVerdict::Pass);
}

#[test]
fn self_recursive_function_passes_while_mutual_cycle_blocks() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_src = "pub fn start() -> u32 { 1 }\n";
    let rec_src = "pub fn start() -> u32 { fact(5) }\npub fn fact(n: u32) -> u32 { if n <= 1 { 1 } else { n * fact(n - 1) } }\n";
    let cycle_src = "pub fn start() -> u32 { ping(3) }\npub fn ping(n: u32) -> u32 { if n == 0 { 0 } else { pong(n - 1) } }\npub fn pong(n: u32) -> u32 { if n == 0 { 0 } else { ping(n - 1) } }\n";
    let diff = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1 +1,3 @@
-pub fn start() -> u32 { 1 }
+pub fn start() -> u32 { fact(5) }
";
    let (_, before_graph) = build_lang_snapshot(
        tmp.path(),
        "cyc_before",
        "src/lib.rs",
        before_src,
        Language::Rust,
    );
    let (rec_repo, rec_graph) =
        build_lang_snapshot(tmp.path(), "cyc_rec", "src/lib.rs", rec_src, Language::Rust);
    let (cyc_repo, cyc_graph) = build_lang_snapshot(
        tmp.path(),
        "cyc_mutual",
        "src/lib.rs",
        cycle_src,
        Language::Rust,
    );

    let b = GraphStore::open_or_create(&before_graph).expect("open before");
    let a_rec = GraphStore::open_or_create(&rec_graph).expect("open rec");
    let res_rec = verify(
        &b,
        &a_rec,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &rec_graph,
            codebase_path: &rec_repo,
            diff_text: Some(diff),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify recursive");
    assert_eq!(
        res_rec.report.verdict,
        VerifyVerdict::Pass,
        "single-function recursion must not block: {:?}",
        res_rec.report.reasons
    );

    let a_cyc = GraphStore::open_or_create(&cyc_graph).expect("open mutual");
    let res_cyc = verify(
        &b,
        &a_cyc,
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &cyc_graph,
            codebase_path: &cyc_repo,
            diff_text: Some(diff),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify mutual cycle");
    assert_eq!(
        res_cyc.report.verdict,
        VerifyVerdict::Block,
        "mutual multi-node dependency cycle must block"
    );
}

#[test]
fn an_initializer_of_java_is_no_dead_symbol() {
    let dir = tempfile::tempdir().expect("a directory");
    let source = "class A {\n  static int a = make();\n  int b = make();\n  static int make() { return 1; }\n  \
                  private void unused() {}\n}\n";
    let (_, graph) = build_lang_snapshot(dir.path(), "java", "A.java", source, Language::Java);
    let store = GraphStore::open_or_create(&graph).expect("open");
    let rows = store.execute_query("MATCH (m:Method) RETURN m.qualified_name ORDER BY m.id");
    let rows = rows.expect("the methods").rows;
    assert_eq!(rows.len(), 4);
    let added = rows
        .into_iter()
        .map(|mut it| ("Method".to_string(), it.remove(0)));
    let added: Vec<_> = added.collect();
    let dead = dead_code::find_new_dead_symbols(&store, &added, 9).expect("an answer");
    let names: Vec<&str> = dead
        .findings
        .rows
        .iter()
        .map(|it| it.name.as_str())
        .collect();
    assert_eq!(names, ["unused"]);
}

/// A paragraph runs after the one before it and a program can be named by a job: neither is said dead (ADR-0070). No
/// measure is taken of COBOL, which has no syntax tree, and that stops nothing.
#[test]
fn a_cobol_paragraph_that_nothing_names_is_not_flagged_dead() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before = "identification division. program-id. p.\nprocedure division.\nmain. goback.\n";
    let after = format!("{before}idle. exit.\n");
    let diff =
        "diff --git a/P.cbl b/P.cbl\n--- a/P.cbl\n+++ b/P.cbl\n@@ -3,0 +4,1 @@\n+idle. exit.\n";
    let build = |tag, text| build_lang_snapshot(tmp.path(), tag, "P.cbl", text, Language::Cobol);
    let ((_, before_graph), (repo, after_graph)) =
        (build("cbl_before", before), build("cbl_after", &after));
    let store = |graph| GraphStore::open_or_create(graph).expect("open");
    let result = verify(
        &store(&before_graph),
        &store(&after_graph),
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &repo,
            diff_text: Some(diff),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");
    let dead = &result.report.simplification.dead_symbols;
    assert!(dead.is_empty(), "{dead:?}");
}

/// A private method that no recorded call reaches is not said dead in C#: a property, an operator or a page can use it.
#[test]
fn csharp_private_method_is_not_flagged_dead() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before = "class A {\n    public void Run() { }\n}\n";
    let after = "class A {\n    public void Run() { }\n    private void Idle() { }\n}\n";
    let diff = "diff --git a/A.cs b/A.cs\n--- a/A.cs\n+++ b/A.cs\n@@ -2,0 +3,1 @@\n+    private void Idle() { }\n";
    let build = |tag, text| build_lang_snapshot(tmp.path(), tag, "A.cs", text, Language::CSharp);
    let ((_, before_graph), (repo, after_graph)) =
        (build("cs_before", before), build("cs_after", after));
    let store = |graph| GraphStore::open_or_create(graph).expect("open");
    let result = verify(
        &store(&before_graph),
        &store(&after_graph),
        &VerifyOptions {
            before_graph_path: &before_graph,
            after_graph_path: &after_graph,
            codebase_path: &repo,
            diff_text: Some(diff),
            base_ref: None,
            head_ref: None,
            doc_claims: Vec::new(),
            thresholds: SimplificationThresholds::default(),
        },
    )
    .expect("verify");
    let dead = &result.report.simplification.dead_symbols;
    assert!(dead.is_empty(), "{dead:?}");
}

use super::*;
use crate::clustering;
use crate::decisions::complexity::measures::Counts;
use crate::indexer;
use crate::parser::Language;
use crate::resolver;
use std::collections::BTreeSet;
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

fn measure(tree: &tree_sitter::Tree, source: &str, lines: (u32, u32)) -> Counts {
    let functions = ast_metrics::find_functions(tree.root_node(), &BTreeSet::from([lines]));
    let node = functions.get(&lines).copied();
    ast_metrics::measure_symbol_complexity(node, source, lines).expect("measures")
}

#[test]
fn single_line_rust_and_python_functions_measure_full_complexity() {
    let rust_src = "pub fn dense(x: i32, a: bool, b: bool) -> i32 { if x > 0 { if a && b { 2 } else { 1 } } else { 0 } }\n";
    let rust_tree =
        ast_metrics::parse_source_tree(rust_src, "src/lib.rs", Language::Rust).expect("parse rust");
    let rust_m = measure(&rust_tree, rust_src, (1, 1));
    assert!(
        rust_m.cyclomatic >= 4 && rust_m.nesting >= 2 && rust_m.cognitive >= 4,
        "single-line rust function must not collapse to a leaf: {rust_m:?}"
    );

    let py_src = "def dense(x, a, b): return 2 if (x > 0 and a or b) else 0\n";
    let py_tree =
        ast_metrics::parse_source_tree(py_src, "app.py", Language::Python).expect("parse python");
    let py_m = measure(&py_tree, py_src, (1, 1));
    assert!(
        py_m.cyclomatic >= 4 && py_m.nesting >= 1 && py_m.cognitive >= 3,
        "single-line python function must not collapse to a leaf: {py_m:?}"
    );
}

#[test]
fn a_level_ends_with_the_nodes_below_the_one_that_opened_it() {
    let src = "\
fn levels(a: bool, b: bool) {
    if a {
        while b {
            run();
        }
        call(|| if b {});
    }
    if a && b {}
    fn inner(c: bool) {
        if c {}
    }
}
";
    let tree = ast_metrics::parse_source_tree(src, "src/lib.rs", Language::Rust).expect("parse");
    let counts = measure(&tree, src, (1, 12));
    // Paths: the function, `if a`, `while b`, `if b` in the closure, `if a && b` and its `&&`.
    assert_eq!(counts.cyclomatic, 6);
    // `if a` is at level 1, `while b` at 2, `if b` at 3 in the closure's level, `if a && b` at 1.
    assert_eq!(counts.cognitive, 1 + 2 + 3 + 1 + 1);
    assert_eq!(counts.nesting, 3);
    assert_eq!(counts.lines, 12);
}

#[test]
fn ruby_and_go_control_flow_nodes_are_measured_accurately() {
    let ruby_src = r#"
def process(x, flag)
  if x > 0 && flag
    while x > 1
      unless x == 2
        x -= 1
      end
    end
  elsif x < 0
    case x
    when -1
      return 1
    else
      return 2
    end
  end
  x
end
"#;
    let ruby_tree =
        ast_metrics::parse_source_tree(ruby_src, "app.rb", Language::Ruby).expect("parse ruby");
    let ruby_m = measure(&ruby_tree, ruby_src, (2, 18));
    assert!(
        ruby_m.cyclomatic >= 7 && ruby_m.nesting >= 3 && ruby_m.cognitive >= 8,
        "ruby control flow must be counted: {ruby_m:?}"
    );

    let go_src = r#"package main

func classify(x int, ok bool) int {
	switch x {
	case 1:
		if ok && x > 0 {
			return 1
		}
	case 2:
		return 2
	default:
		return 0
	}
	return -1
}
"#;
    let go_tree =
        ast_metrics::parse_source_tree(go_src, "main.go", Language::Go).expect("parse go");
    let go_m = measure(&go_tree, go_src, (3, 15));
    assert!(
        go_m.cyclomatic >= 6 && go_m.nesting >= 2 && go_m.cognitive >= 6,
        "go switch/case/if control flow must be counted: {go_m:?}"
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

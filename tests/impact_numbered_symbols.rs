//! `get_impact` on a symbol whose id carries a mark of the parser: a sequence number (`A::is#4`) or, for the second
//! definition of a name in a file, its line (`a.py::is@4`). A call spells the name alone, so an open call that names
//! the target was never tied to it, and the answer was `exact` without a caller.

use ai_architect_mcp::clustering::get_impact;
use ai_architect_mcp::epistemic::Boundary;
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::{indexer, resolver};

/// One language: a file where a call that nothing resolves names `probe`, and none names `idle`.
struct Case {
    file: &'static str,
    source: &'static str,
    /// How the id of each symbol of the case ends, after its name.
    marked_by: char,
}

const CASES: &[Case] = &[
    Case {
        file: "A.java",
        source: "class A {\n  boolean probe() { return true; }\n  boolean idle() { return true; }\n}\n\
                 class B {\n  boolean probe() { return false; }\n}\n\
                 class C {\n  void run(org.lib.Box all) { all.get(0).probe(); }\n}\n",
        marked_by: '#',
    },
    Case {
        file: "a.kt",
        source: "class A {\n  fun probe() = true\n  fun idle() = true\n}\nclass B {\n  fun probe() = false\n}\n\
                 fun run(all: List<A>) { all.first().probe() }\n",
        marked_by: '#',
    },
    Case {
        file: "a.go",
        source: "package a\n\ntype A struct{}\ntype B struct{}\n\nfunc (a A) probe() bool { return true }\n\
                 func (a A) idle() bool { return true }\nfunc (b B) probe() bool { return false }\n\
                 func run(all map[string]A) { all[\"x\"].probe() }\n",
        marked_by: '#',
    },
    Case {
        file: "a.swift",
        source: "class A {\n  func probe() -> Bool { return true }\n  func idle() -> Bool { return true }\n}\n\
                 class B {\n  func probe() -> Bool { return false }\n}\n\
                 func run(all: [A]) { all[0].probe() }\n",
        marked_by: '#',
    },
    Case {
        file: "a.cpp",
        source: "struct A {\n  bool probe() { return true; }\n  bool idle() { return true; }\n};\n\
                 struct B {\n  bool probe() { return false; }\n};\n\
                 template <class T> void run(T &all) { all.front().probe(); }\n",
        marked_by: '#',
    },
    Case {
        file: "a.py",
        source: "class A:\n    def probe(self): return True\n    def probe(self): return False\n\
                 \x20   def idle(self): return True\n    def idle(self): return False\n\n\
                 class B:\n    def probe(self): return False\n\ndef run(all):\n    all[0].probe()\n",
        marked_by: '@',
    },
    Case {
        file: "a.rb",
        source: "class A\n  def probe\n    true\n  end\n  def probe\n    false\n  end\n\
                 \x20 def idle\n    true\n  end\n  def idle\n    false\n  end\nend\n\
                 class B\n  def probe\n    false\n  end\nend\n\
                 def run(all)\n  all.first.probe\nend\n",
        marked_by: '@',
    },
    Case {
        file: "a.m",
        source: "@implementation A\n- (BOOL)probe { return YES; }\n- (BOOL)idle { return YES; }\n@end\n\
                 @implementation B\n- (BOOL)probe { return NO; }\n@end\n\
                 void run(id one) { [one probe]; }\n",
        marked_by: '#',
    },
    Case {
        file: "A.cs",
        source: "class A {\n  bool probe() => true;\n  bool probe(int n) => true;\n\
                 \x20 bool idle() => true;\n  bool idle(int n) => true;\n}\n\
                 class B {\n  bool probe() => false;\n}\n\
                 class C {\n  void run() { var one = Unread.Make(); one.probe(); }\n}\n",
        marked_by: '@',
    },
];

/// The graph of one file, and the ids of the symbols of `A` that bear a mark of the parser.
fn graph(case: &Case) -> (tempfile::TempDir, GraphStore, Vec<String>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let sources = dir.path().join("src");
    std::fs::create_dir_all(&sources).expect("sources");
    std::fs::write(sources.join(case.file), case.source).expect("source");
    let graph = dir.path().join("graph");
    indexer::index_codebase(&sources, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    let rows = store
        .execute_query("MATCH (n:Method) RETURN n.id ORDER BY n.id")
        .expect("ids");
    let ids = rows.rows.into_iter().flatten().collect();
    (dir, store, ids)
}

/// The id of `A::{name}` that bears the mark of the case.
fn marked(case: &Case, ids: &[String], name: &str) -> String {
    let start = format!("::A::{name}{}", case.marked_by);
    let id = ids.iter().find(|id| id.contains(&start));
    id.unwrap_or_else(|| panic!("{}: no {start} among {ids:?}", case.file))
        .clone()
}

/// What `get_impact` says of `A::{name}` in each case: the file, how many open calls name the symbol, the boundary.
fn answers(name: &str) -> Vec<(&'static str, u64, Boundary)> {
    let answer = |case: &Case| {
        let (_dir, store, ids) = graph(case);
        let impact = get_impact(&store, &marked(case, &ids, name)).expect("impact");
        assert!(impact.callers.is_empty(), "{}: {name}", case.file);
        let open = impact.unresolved_callsites_naming_target;
        (case.file, open, impact.epistemic)
    };
    CASES.iter().map(answer).collect()
}

fn every_case(open: u64, boundary: Boundary) -> Vec<(&'static str, u64, Boundary)> {
    CASES.iter().map(|it| (it.file, open, boundary)).collect()
}

#[test]
fn an_open_call_that_names_a_marked_symbol_makes_its_impact_a_lower_bound() {
    assert_eq!(answers("probe"), every_case(1, Boundary::LowerBound));
}

#[test]
fn a_marked_symbol_that_no_call_names_keeps_its_exact_answer() {
    // No C# answer is exact yet (ADR-0069).
    let expected =
        every_case(0, Boundary::Exact)
            .into_iter()
            .map(|(file, open, exact)| match file {
                "A.cs" => (file, open, Boundary::LowerBound),
                _ => (file, open, exact),
            });
    assert_eq!(answers("idle"), expected.collect::<Vec<_>>());
}

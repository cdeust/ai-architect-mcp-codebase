//! What the C# resolver decides (ADR-0069), on repositories of a few files: each edge follows from a rule of the
//! language, and what no rule decides stays an open call.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ai_architect_mcp::clustering::get_impact;
use ai_architect_mcp::epistemic::Boundary;
use ai_architect_mcp::git_diff::analyze_diff;
use ai_architect_mcp::graph_store::{GraphStore, REL_TABLES};
use ai_architect_mcp::indexer::{self, manifest, IndexOptions};
use ai_architect_mcp::resolver;

struct Repo {
    dir: tempfile::TempDir,
}

type Files<'f> = &'f [(&'f str, &'f str)];

impl Repo {
    fn new(files: Files) -> Self {
        let repo = Repo {
            dir: tempfile::tempdir().expect("tempdir"),
        };
        repo.write(files);
        repo
    }

    fn sources(&self) -> PathBuf {
        self.dir.path().join("src")
    }

    fn write(&self, files: Files) {
        for (file, text) in files {
            let path = self.sources().join(file);
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("mkdir");
            std::fs::write(path, text).expect("write");
        }
    }

    fn graph(&self, name: &str) -> GraphStore {
        let graph = self.dir.path().join(name);
        indexer::index_codebase(&self.sources(), &graph).expect("index");
        let store = GraphStore::open_or_create(&graph).expect("open");
        resolver::resolve_graph(&store).expect("resolve");
        store
    }
}

/// `{from} -> {to}` for each row of the tables that begin with `kind`, call sites left out.
fn edges(store: &GraphStore, kind: &str) -> BTreeSet<String> {
    let tables = REL_TABLES
        .iter()
        .filter(|(rel, from, _)| rel.starts_with(kind) && *from != "CallSite");
    let rows = tables.flat_map(|(rel, from, to)| {
        let query = format!("MATCH (a:{from})-[:{rel}]->(b:{to}) RETURN a.id, b.id");
        store.execute_query(&query).expect("edges").rows
    });
    rows.map(|row| format!("{} -> {}", row[0], row[1]))
        .collect()
}

/// The reason of each call left open, `{callee}: {reason}`.
fn open_calls(store: &GraphStore) -> BTreeSet<String> {
    let query =
        "MATCH (s:CallSite) WHERE s.is_resolved <> true RETURN s.callee_name, s.unresolved_reason";
    let rows = store.execute_query(query).expect("sites").rows;
    rows.into_iter()
        .map(|row| format!("{}: {}", row[0], row[1]))
        .collect()
}

fn calls_of(files: Files) -> BTreeSet<String> {
    edges(&Repo::new(files).graph("graph"), "Calls_")
}

fn set(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(ToString::to_string).collect()
}

/// One file `A.cs`, with the ids of the edges cut after it.
fn calls_in(source: &str) -> BTreeSet<String> {
    let all = calls_of(&[("A.cs", source)]);
    all.into_iter().map(|it| it.replace("A.cs::", "")).collect()
}

#[test]
fn a_call_reaches_the_overload_that_takes_its_arguments() {
    let found = calls_in(
        "class A {\n  void F(int n) { }\n  void F(string s) { }\n  void F(object o, bool b = false) { }\n\
         \x20 void Run(A a) { F(1); a.F(\"x\"); this.F(a, true); F(b: true, o: 1); }\n}\n",
    );
    assert_eq!(
        found,
        set(&["A::Run -> A::F", "A::Run -> A::F@3", "A::Run -> A::F@4"])
    );
}

#[test]
fn overloads_that_the_types_known_do_not_tell_apart_leave_the_call_open() {
    let repo = Repo::new(&[(
        "A.cs",
        "class A {\n  void F(int n) { }\n  void F(string s) { }\n  void Run() { F(Unread.Value()); }\n}\n",
    )]);
    let store = repo.graph("graph");
    assert_eq!(edges(&store, "Calls_"), set(&[]));
    assert_eq!(
        open_calls(&store),
        set(&["F: ambiguous_candidates", "Value: external_callee"])
    );
}

#[test]
fn a_member_comes_from_the_bases_and_an_override_replaces_it() {
    let found = calls_in(
        "class Base<T> { public T Get() => default; public virtual void Run(T it) { } public void Stop() { } }\n\
         class Line { public void Print() { } }\n\
         class Order : Base<Line> { public override void Run(Line it) { base.Run(it); } }\n\
         class User { void Go(Order o) { o.Get().Print(); o.Run(new Line()); o.Stop(); } }\n",
    );
    let expected = [
        "Order::Run -> Base::Run",
        "User::Go -> Base::Get",
        "User::Go -> Line::Print",
        "User::Go -> Order::Run",
        "User::Go -> Base::Stop",
    ];
    assert_eq!(found, set(&expected));
}

#[test]
fn the_parts_of_a_partial_type_are_one_type() {
    let found = calls_of(&[
        (
            "A1.cs",
            "namespace N; partial class A { int _n; void F() { G(_n); } }\n",
        ),
        (
            "A2.cs",
            "namespace N { partial class A { void G(int n) { } void G(string s) { } } }\n",
        ),
        ("B.cs", "namespace M; class A { void G(int n) { } }\n"),
    ]);
    assert_eq!(found, set(&["A1.cs::N::A::F -> A2.cs::N::A::G"]));
}

#[test]
fn an_extension_is_called_through_the_using_that_brings_it() {
    let extension = "public static class E { public static void Add(this Order o, int n) { } }";
    let near = format!("namespace Near; {extension}\n");
    let far = format!("namespace Far; {extension}\n");
    let order = "namespace Shop; public class Order { }\n";
    let user = "using Near;\nnamespace App; class U { void F(Shop.Order o) { o.Add(1); } }\n";
    let found = calls_of(&[
        ("Near.cs", &format!("using Shop;\n{near}")),
        ("Far.cs", &format!("using Shop;\n{far}")),
        ("Order.cs", order),
        ("U.cs", user),
    ]);
    assert_eq!(found, set(&["U.cs::App::U::F -> Near.cs::Near::E::Add"]));
}

#[test]
fn a_method_of_the_type_comes_before_an_extension() {
    let found = calls_in(
        "class A { public void F(int n) { } }\n\
         static class E { public static void F(this A a, int n) { } public static void F(this A a, string s) { } }\n\
         class U { void Run(A a) { a.F(1); a.F(\"x\"); E.F(a, 1); } }\n",
    );
    assert_eq!(
        found,
        set(&["U::Run -> A::F", "U::Run -> E::F", "U::Run -> E::F@2"])
    );
}

#[test]
fn a_private_method_is_no_candidate_from_another_type() {
    let found = calls_in(
        "class A { private void F(int n) { } public void F(object o) { } void Own() { F(1); } }\n\
         class U { void Run(A a) { a.F(1); } }\n",
    );
    assert_eq!(found, set(&["A::Own -> A::F", "U::Run -> A::F@1"]));
}

#[test]
fn a_conversion_that_a_type_writes_lets_its_argument_in() {
    let found = calls_in(
        "class Name { public static implicit operator Name(string s) => null; }\n\
         class A { void F(Name n) { } void F(int n) { } void Run() { F(\"x\"); } }\n",
    );
    assert_eq!(found, set(&["A::Run -> A::F"]));
}

#[test]
fn a_creation_reaches_the_constructor_or_the_type_without_one() {
    let repo = Repo::new(&[(
        "A.cs",
        "class A { public A(int n) { } public A(string s) : this(1) { } }\n\
         class B : A { public B() : base(\"x\") { } }\nclass Plain { }\n\
         class U { A _a = new(1); void F() { var p = new Plain(); A a = new(\"x\"); } }\n",
    )]);
    let store = repo.graph("graph");
    let named = |kind: &str| -> BTreeSet<String> {
        edges(&store, kind)
            .iter()
            .map(|it| it.replace("A.cs::", ""))
            .collect()
    };
    let expected = [
        "A::A@1 -> A::A",
        "B::B -> A::A@1",
        "U::.ctor -> A::A",
        "U::F -> A::A@1",
    ];
    assert_eq!(named("Calls_"), set(&expected));
    assert!(
        named("Uses_").contains("U::F -> Plain"),
        "{:?}",
        named("Uses_")
    );
}

#[test]
fn the_parameter_of_a_function_has_the_type_the_method_gives_it() {
    let found = calls_in(
        "using System; using System.Linq; using System.Collections.Generic;\n\
         class Line { public int Size() => 1; public List<Line> All; }\n\
         class U {\n  void Each(Action<Line> run) { }\n\
         \x20 void F(Line one) { Each(it => it.Size()); one.All.Where(it => it.Size() > 1).First().Size(); }\n}\n",
    );
    assert_eq!(found, set(&["U::F -> Line::Size", "U::F -> U::Each"]));
}

/// Two projects declare the same type: the file sees the one its project refers to.
#[test]
fn a_project_sees_the_types_of_the_projects_it_refers_to() {
    let tool = "namespace Lib; public class Tool { public void Run() { } }\n";
    let user = "using Lib;\nclass U { void F(Tool t) { t.Run(); } }\n";
    let plain = "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>";
    let to_two = "<Project Sdk=\"Microsoft.NET.Sdk\"><ItemGroup>\
                  <ProjectReference Include=\"..\\two\\Two.csproj\" /></ItemGroup></Project>";
    let found = calls_of(&[
        ("one/One.csproj", plain),
        ("one/Tool.cs", tool),
        ("two/Two.csproj", plain),
        ("two/Tool.cs", tool),
        ("app/App.csproj", to_two),
        ("app/U.cs", user),
    ]);
    assert_eq!(
        found,
        set(&["app/U.cs::U::F -> two/Tool.cs::Lib::Tool::Run"])
    );
}

#[test]
fn bases_and_usings_are_edges() {
    let repo = Repo::new(&[
        (
            "I.cs",
            "namespace N; public interface I { }\npublic interface J : I { }\n",
        ),
        (
            "A.cs",
            "using N;\nusing System;\nclass A : Exception, J { }\nclass B : A { I _i; }\n",
        ),
    ]);
    let store = repo.graph("graph");
    assert_eq!(
        edges(&store, "Implements_"),
        set(&["A.cs::A -> I.cs::N::J"])
    );
    assert_eq!(
        edges(&store, "Extends_"),
        set(&["A.cs::B -> A.cs::A", "I.cs::N::J -> I.cs::N::I"])
    );
    assert_eq!(edges(&store, "Imports_"), set(&["A.cs -> I.cs::N"]));
    assert_eq!(edges(&store, "Uses_"), set(&["A.cs::B::_i -> I.cs::N::I"]));
}

/// No measure on a held-out set allows `exact` yet, for any kind of symbol, called or not.
#[test]
fn no_answer_on_a_csharp_symbol_is_exact() {
    let source = "class A { void Idle() { } void F() { G(); } void G() { } int P { get { return 1; } } }\nenum E { X }\n";
    let store = Repo::new(&[("A.cs", source)]).graph("graph");
    for id in [
        "A.cs",
        "A.cs::A",
        "A.cs::A::Idle",
        "A.cs::A::G",
        "A.cs::A::P",
        "A.cs::E",
    ] {
        let impact = get_impact(&store, id).expect("impact");
        assert_eq!(impact.epistemic, Boundary::LowerBound, "{id}");
        let says_why = impact
            .epistemic_reasons
            .iter()
            .any(|it| it.contains("target is C#"));
        assert!(says_why, "{id}: {:?}", impact.epistemic_reasons);
    }
}

/// The change of a method that nothing calls, every line of it read: `exact` in any other language.
#[test]
fn a_change_of_a_csharp_method_is_a_lower_bound() {
    let source = "class A {\n  void Idle() {\n    int n = 1;\n  }\n}\n";
    let store = Repo::new(&[("A.cs", source)]).graph("graph");
    let diff = "diff --git a/A.cs b/A.cs\n--- a/A.cs\n+++ b/A.cs\n@@ -3,1 +3,1 @@\n-old\n+new\n";
    let analysis = analyze_diff(&store, diff).expect("the diff");
    let changed: Vec<&str> = analysis
        .symbols_affected
        .iter()
        .map(|it| it.name.as_str())
        .collect();
    assert_eq!(changed, ["Idle"]);
    assert_eq!(
        analysis.epistemic, "lower-bound",
        "{:?}",
        analysis.epistemic_reasons
    );
}

/// An edit of one file changes what the calls of another one reach: the graph must be that of a new index.
#[test]
fn an_incremental_pass_gives_the_graph_of_a_full_one() {
    let user = "using N;\nclass U { void F(Tool t) { t.Run(1); t.Stop(); } }\n";
    let before =
        "namespace N; public class Tool { public void Run(object o) { } public void Stop() { } }\n";
    let after = "namespace N; public class Tool { public void Run(object o) { } public void Run(int n) { } }\n";
    let repo = Repo::new(&[
        ("U.cs", user),
        ("Tool.cs", before),
        ("Idle.cs", "class Idle { }\n"),
    ]);
    let (graph, options) = (repo.dir.path().join("graph"), IndexOptions::default());
    let record = manifest::manifest_path(repo.dir.path());
    drop(repo.graph("graph"));
    indexer::write_full_manifest(&repo.sources(), &record, &options).expect("manifest");
    repo.write(&[("Tool.cs", after)]);
    let prior = manifest::load(&record).expect("the manifest");
    indexer::index_incremental(&repo.sources(), &graph, &record, &options, &prior).expect("a pass");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    let full = repo.graph("full");
    assert_eq!(
        edges(&store, "Calls_"),
        set(&["U.cs::U::F -> Tool.cs::N::Tool::Run@1"])
    );
    for kind in ["Calls_", "Uses_", "Imports_", "HasMethod_"] {
        assert_eq!(edges(&store, kind), edges(&full, kind), "{kind}");
    }
    assert_eq!(open_calls(&store), open_calls(&full));
}

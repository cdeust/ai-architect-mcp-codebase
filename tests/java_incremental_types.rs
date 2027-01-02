//! ADR-0067: a graph of Java updated file by file equals the graph of the same tree analyzed at once, also where the
//! edit of one file changes what a call of another file means.
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::fs;
use std::path::{Path, PathBuf};

/// The caller, which no step edits.
const CALLER: (&str, &str) = (
    "p/Caller.java",
    "package p;
class Caller extends Base {
  Api api;
  void overload() { api.take(\"x\"); }
  void inherited() { hook(); }
  void created() { new Api(1); }
  void chained() { api.next().take(null); }
  void walked(java.util.List<Api> all) { all.forEach(it -> it.take(2)); }
  void looped(Many all) { for (Api it : all) it.take(it); }
}
",
);

/// Each step writes these files; an empty text deletes the file.
type Step = &'static [(&'static str, &'static str)];

const STEPS: &[Step] = &[
    &[
        ("p/Api.java", "package p;\nclass Api {\n  void take(Object it) {}\n  Api next() { return this; }\n}\n"),
        ("p/Base.java", "package p;\nclass Base {\n  void hook() {}\n}\n"),
        ("p/Many.java", "package p;\nabstract class Many implements Iterable<Api> {}\n"),
    ],
    // More specific overloads, and constructors where there was none.
    &[(
        "p/Api.java",
        "package p;\nclass Api {\n  Api(int size) {}\n  Api(String name) {}\n  void take(Object it) {}\n  \
         void take(String it) {}\n  void take(int it) {}\n  Api next() { return this; }\n}\n",
    )],
    // The method moves up to a new superclass, and the caller of a lambda parameter keeps its type.
    &[
        ("p/Base.java", "package p;\nclass Base extends Root {}\n"),
        ("p/Root.java", "package p;\nclass Root {\n  void hook() {}\n}\n"),
    ],
    // Lombok writes `hook()` under the settings of a file that comes and goes, beside no edit of a source.
    &[(
        "p/Base.java",
        "package p;\nimport lombok.Getter;\n@Getter class Base extends Root { int hook; }\n",
    )],
    &[("p/lombok.config", "lombok.accessors.fluent = true\n")],
    &[("p/lombok.config", "")],
    // A library that nothing shows, an annotation, a loop over a method of the project.
    &[
        ("p/Base.java", "package p;\nclass Base extends org.lib.Root {}\n"),
        (
            "p/Many.java",
            "package p;\nabstract class Many implements Iterable<Api> {\n  @org.lib.Scheduled void tick() {}\n  \
             public java.util.Iterator<Api> iterator() { return null; }\n}\n",
        ),
    ],
    // A grammar names a method, a syntax error hides a part, a file goes.
    &[
        ("p/Parser.jj", "void f(): {} { { api.take(1); } }\n"),
        ("p/Broken.java", "package p;\nclass Broken {\n  void t(Many it) { it.tick( ; }\n}\n"),
        ("p/Root.java", ""),
    ],
    &[("p/Parser.jj", ""), ("p/Broken.java", "")],
    // A package with the name of a build output, then a directory that a build wrote.
    &[("p/out/Port.java", "package p.out;\nclass Port {\n  void t() { new p.Many() {}.iterator(); }\n}\n")],
    &[("p/out/Port.java", "package other;\nclass Port {\n  void t() { new p.Many() {}.iterator(); }\n}\n")],
    &[("p/out/Port.java", "")],
    // The build says which of two copies a module sees, and changes its mind beside no edit of a source; Kotlin comes.
    &[
        ("m/pom.xml", "<project><artifactId>m</artifactId><dependencies><dependency><artifactId>a</artifactId></dependency></dependencies></project>"),
        ("a/pom.xml", "<project><artifactId>a</artifactId></project>"),
        ("b/pom.xml", "<project><artifactId>b</artifactId></project>"),
        ("m/src/main/java/q/Use.java", "package q;\nclass Use {\n  void t() { new Item().go(); }\n}\n"),
        ("a/src/main/java/q/Item.java", "package q;\nclass Item {\n  Item() {}\n  void go() {}\n}\n"),
        ("b/src/main/java/q/Item.java", "package q;\nclass Item {\n  Item() {}\n  void go() {}\n}\n"),
        ("m/src/main/kotlin/q/K.kt", "package q\nfun f(it: Item) = it.go()\n"),
    ],
    &[("m/pom.xml", "<project><artifactId>m</artifactId><dependencies><dependency><artifactId>b</artifactId></dependency></dependencies></project>")],
    &[("m/pom.xml", ""), ("m/src/main/kotlin/q/K.kt", "")],
    &[("p/Api.java", "")],
];

struct Graph {
    _dir: tempfile::TempDir,
    graph: PathBuf,
    manifest: PathBuf,
}

impl Graph {
    fn of(source: &Path) -> Self {
        let dir = tempfile::tempdir().expect("a directory");
        let (graph, manifest) = (dir.path().join("graph"), dir.path().join("manifest.json"));
        indexer::index_codebase(source, &graph).expect("index");
        let options = indexer::IndexOptions::default();
        indexer::write_full_manifest(source, &manifest, &options).expect("manifest");
        let made = Graph {
            _dir: dir,
            graph,
            manifest,
        };
        made.resolve();
        made
    }

    fn store(&self) -> GraphStore {
        GraphStore::open_or_create(&self.graph).expect("open")
    }

    fn resolve(&self) {
        resolver::resolve_graph(&self.store()).expect("resolve");
    }

    fn update(&self, source: &Path) {
        let prior = indexer::manifest::load(&self.manifest).expect("the manifest loads");
        let options = indexer::IndexOptions::default();
        indexer::index_incremental(source, &self.graph, &self.manifest, &options, &prior)
            .expect("update");
        self.resolve();
    }

    /// Every fact that an answer about Java reads, as sorted lines.
    fn facts(&self) -> Vec<String> {
        let store = self.store();
        let mut all = Vec::new();
        let mut read = |what: &str, query: &str| {
            let rows = store.execute_query(query).expect(query).rows;
            all.extend(
                rows.into_iter()
                    .map(|row| format!("{what} {}", row.join(" | "))),
            );
        };
        read("doubt", "MATCH (n:JavaDoubt) RETURN n.id, n.cause, n.sites");
        read(
            "site",
            "MATCH (c:CallSite) RETURN c.id, c.is_resolved, c.unresolved_reason, c.unresolved_detail",
        );
        for table in [
            "Calls_Method_Method",
            "Calls_CallSite_Method",
            "Calls_CallSite_Struct",
            "Extends_Struct_Struct",
        ] {
            read(
                table,
                &format!(
                    "MATCH (a)-[r:{table}]->(b) RETURN a.id, b.id, r.confidence, r.resolution_method"
                ),
            );
        }
        all.sort();
        all
    }

    /// The lines that say what the calls of a method of the caller bind to.
    fn bound(&self, method: &str) -> Vec<String> {
        let all = self.facts();
        let is_of = |it: &&String| {
            it.starts_with("Calls_CallSite") && it.contains(&format!("Caller::{method}#"))
        };
        all.iter().filter(is_of).cloned().collect()
    }
}

fn write(source: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = source.join(name);
        if text.is_empty() {
            fs::remove_file(path).expect("the file goes");
        } else {
            fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
            fs::write(path, text).expect("the file is written");
        }
    }
}

#[test]
fn an_updated_graph_equals_one_analyzed_at_once() {
    let source = tempfile::tempdir().expect("a directory");
    let source = source.path();
    write(source, &[CALLER]);
    write(source, STEPS[0]);
    let updated = Graph::of(source);
    let mut targets = vec![updated.bound("overload")];
    for (number, step) in STEPS.iter().enumerate().skip(1) {
        write(source, step);
        updated.update(source);
        let (after, at_once) = (updated.facts(), Graph::of(source).facts());
        let missing: Vec<_> = at_once.iter().filter(|it| !after.contains(it)).collect();
        let stale: Vec<_> = after.iter().filter(|it| !at_once.contains(it)).collect();
        assert!(
            missing.is_empty() && stale.is_empty(),
            "step {number}\nmissing {missing:#?}\nstale {stale:#?}"
        );
        targets.push(updated.bound("overload"));
    }
    // The case says something: the call of the file that nobody edited did change its target, then lost it.
    assert_eq!(targets[0].len(), 1);
    assert_eq!(targets[1].len(), 1);
    assert_ne!(targets[0], targets[1]);
    assert_eq!(targets.last().map(Vec::len), Some(0));
}

/// A source tells a package from the output of a build, whatever the name of the directory (JLS §7.2.1, §7.4.1).
#[test]
fn a_package_with_the_name_of_a_build_output_is_read() {
    let source = tempfile::tempdir().expect("a directory");
    let source = source.path();
    write(
        source,
        &[
            (
                "src/a/port/out/Save.java",
                "package a.port.out;\npublic interface Save {\n  void save();\n}\n",
            ),
            (
                "src/a/Run.java",
                "package a;\nclass Run {\n  void run(a.port.out.Save it) { it.save(); }\n}\n",
            ),
            (
                "build/generated/a/Made.java",
                "package a;\nclass Made {\n  void run(a.port.out.Save it) { it.save(); }\n}\n",
            ),
        ],
    );
    let graph = Graph::of(source).store();
    let query =
        "MATCH (a:Method)-[r:Calls_Method_Method]->(b:Method) RETURN a.id, b.id, r.confidence";
    let rows = graph.execute_query(query).expect("the calls").rows;
    let rows: Vec<String> = rows.into_iter().map(|it| it.join(" ")).collect();
    assert_eq!(
        rows,
        ["src/a/Run.java::Run::run#1 src/a/port/out/Save.java::Save::save#1 1"]
    );
}

//! `get_impact` on a function that a call reaches without naming it: through a table, a variable, a parameter, a field
//! or reflection (ADR-0068). The call site names nothing that ties it to the function, so the answer was `no-known-gap`, with
//! no caller. The name of the function read as a value is what gives it away.

use ai_architect_mcp::clustering::{get_impact, ImpactNode, ImpactResult};
use ai_architect_mcp::epistemic::Boundary;
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::{indexer, resolver};
use std::path::Path;

/// One language: a file where `probe*` are called without being named by the call, and `idle*` are not called at all.
struct Case {
    file: &'static str,
    source: &'static str,
}

const CASES: &[Case] = &[
    Case {
        file: "a.rs",
        source: "struct S { cb: fn() }\nstruct T;\nimpl T {\n  fn probe_method() {}\n  fn idle_method() {}\n}\n\
                 fn probe_table() {}\nfn probe_field() {}\nfn probe_macro() {}\nfn idle() {}\n\
                 const TABLE: [fn(); 1] = [probe_table];\n\
                 fn run(i: usize) {\n  TABLE[i]();\n  let s = S { cb: probe_field };\n  (s.cb)();\n\
                 \x20 let m = T::probe_method;\n  m();\n  each!(probe_macro);\n  let idle = 1;\n  drop(idle);\n}\n",
    },
    Case {
        file: "a.py",
        source: "class K:\n    def probe_bound(self): pass\n    def probe_named(self): pass\n    def idle_method(self): pass\n\
                 \x20   def start(self):\n        go = self.probe_bound\n        go()\n\
                 \x20       getattr(self, 'probe_named')()\n\n\
                 def probe_table(): pass\n@app.route('/')\ndef probe_decorated(): pass\ndef idle(): pass\n\n\
                 TABLE = {'x': probe_table}\n\ndef run(name, idle):\n    TABLE[name]()\n    use(idle)\n\n\
                 import a\n\ndef probe_module(): pass\nrun(a.probe_module)\n",
    },
    Case {
        file: "a.ts",
        source: "class K {\n  probeBound() {}\n  probeNamed() {}\n  idleMethod() {}\n\
                 \x20 start(o: K) { const { probeTaken } = o; const f = this.probeBound; f(); o['probeNamed'](); use(probeTaken); }\n\
                 \x20 probeTaken() {}\n}\n\
                 function probeTable() {}\nfunction probeShort() {}\nfunction idle() {}\n\
                 const TABLE: any = { x: probeTable, probeShort };\n\
                 export function run(name: string, idle: number) { TABLE[name](); use(idle); }\n\
                 export function probeModule() {}\nexport async function late() { const m = await import('./a'); use(m.probeModule); }\n",
    },
    Case {
        file: "A.java",
        source: "class A {\n  void probeRef() {}\n  static void probeStatic() {}\n  public void probeNamed() {}\n\
                 \x20 void idle() {}\n\
                 \x20 void run(Runnable r) { r.run(); }\n\
                 \x20 void start(int idle) throws Exception {\n    run(this::probeRef);\n    run(A::probeStatic);\n\
                 \x20   getClass().getMethod(\"probeNamed\").invoke(this);\n    use(idle);\n    run(ProbeMade::new);\n  }\n}\nclass ProbeMade {\n  ProbeMade() {}\n}\n",
    },
    Case {
        file: "a.go",
        source: "package a\n\nimport \"reflect\"\n\ntype K struct{ idle int }\n\n\
                 func probeTable() {}\nfunc idle() {}\nfunc (k K) ProbeBound() {}\nfunc (k K) ProbeNamed() {}\n\
                 func (k K) idleMethod() {}\n\n\
                 var table = map[string]func(){\"x\": probeTable}\n\n\
                 func run(name string, k K) {\n\ttable[name]()\n\tf := k.ProbeBound\n\tf()\n\
                 \treflect.ValueOf(k).MethodByName(\"ProbeNamed\").Call(nil)\n\tuse(K{idle: 1})\n}\n",
    },
    Case {
        file: "a.c",
        source: "typedef void (*F)(void);\nstruct ops { F read; int idle; };\n\
                 void probe_table(void) {}\nvoid probe_address(void) {}\nvoid probe_field(void) {}\nvoid idle(void) {}\n\
                 static F table[] = { probe_table };\nstruct ops o = { .read = probe_field, .idle = 1 };\n\
                 void run(F f, int i) { table[i](); f(); o.read(); }\nvoid start(int idle) { run(&probe_address, idle); }\n",
    },
    Case {
        file: "a.cpp",
        source: "struct K {\n  void probe_member() {}\n  void idle_method() {}\n  void probe_out();\n};\n\
                 void K::probe_out() {}\n\
                 void probe_param() {}\nvoid idle() {}\n\
                 template <class F> void run(F f) { f(); }\n\
                 void start(K k, int idle) { run(probe_param); auto m = &K::probe_member; (k.*m)(); m = &K::probe_out; (k.*m)(); use(idle); }\n",
    },
    Case {
        file: "a.m",
        source: "@implementation K\n- (void)probeSelector { }\n- (void)idleMethod { }\n\
                 - (void)start { [self performSelector:@selector(probeSelector)]; }\n@end\n\
                 void probe_param(void) {}\nvoid idle(void) {}\n\
                 void run(void (*f)(void)) { f(); }\nvoid go(void) { run(probe_param); }\n",
    },
    Case {
        file: "a.kt",
        source: "class K {\n  fun probeRef() {}\n  fun idleMethod() {}\n  fun start() { run(this::probeRef) }\n}\n\
                 fun probeTop() {}\nfun idle() {}\n\
                 fun run(f: () -> Unit) { f() }\nfun go(idle: Int) { run(::probeTop); use(idle) }\n",
    },
    Case {
        file: "a.swift",
        source: "class K {\n  func probeBare() {}\n  func probeSelf() {}\n  func idleMethod() {}\n\
                 \x20 func start() { run(probeBare); run(self.probeSelf) }\n}\n\
                 func probeTop() {}\nfunc idle() {}\n\
                 func run(_ f: () -> Void) { f() }\nfunc go(idle: Int) { run(probeTop); use(idle) }\n",
    },
    Case {
        file: "a.rb",
        source: "class K\n  before_action :probe_symbol\n  def probe_symbol\n    1\n  end\n  def probe_sent\n    1\n  end\n\
                 \x20 def idle_method\n    1\n  end\n  def start(idle_method)\n    send('probe_sent')\n    use(idle_method)\n  end\nend\n",
    },
];

/// The same, where a variable of the name stands near: before it is bound, after its block, in the other branch or in
/// the default of a parameter, the name is still that of the function.
const NEAR_A_BINDING: &[Case] = &[
    Case {
        file: "a.rs",
        source: "mod api { pub fn probe_path() {} }\nmod other { pub struct api; }\n\
                 fn probe_shadow() {}\nfn probe_after() {}\nfn probe_else() {}\nfn probe_item() {}\nfn idle() {}\n\
                 fn run(v: Option<fn()>) {\n  let probe_shadow = probe_shadow;\n  let a = probe_shadow;\n  a();\n\
                 \x20 if let Some(probe_after) = v { let _ = probe_after; }\n  let b = probe_after;\n  b();\n\
                 \x20 let c = if let Some(probe_else) = v { probe_else } else { probe_else };\n  c();\n\
                 \x20 let probe_item = 1;\n  fn inner() { let d = probe_item; d(); }\n  drop(probe_item);\n\
                 \x20 let e = api::probe_path;\n  e();\n\
                 \x20 let idle = 1;\n  { drop(idle); }\n  for idle in 0..2 { drop(idle); }\n}\n",
    },
    Case {
        file: "a.go",
        source: "package a\n\nfunc probeShadow() {}\nfunc probeLater() {}\nfunc probeSwitch() {}\nfunc idle() {}\n\n\
                 func run(v any, xs []int) {\n\tprobeShadow := probeShadow\n\ta := probeShadow\n\ta()\n\
                 \tb := probeLater\n\tb()\n\tprobeLater := 1\n\tuse(probeLater)\n\
                 \tswitch probeSwitch := v.(type) {\n\tcase int:\n\t\tuse(probeSwitch)\n\t}\n\tc := probeSwitch\n\tc()\n\
                 \tidle := 2\n\tfor _, x := range xs {\n\t\tuse(idle, x)\n\t}\n}\n",
    },
    Case {
        file: "a.py",
        source: "class K:\n    def probe_named(self): pass\n    def idle_fallback(self): pass\n\n\
                 def probe_loop(): pass\ndef probe_source(): pass\ndef probe_default(): pass\ndef probe_global(): pass\n\
                 def idle(): pass\n\n\
                 def run(xs, probe_default=probe_default):\n    global probe_global\n    probe_global = wrap(probe_global)\n\
                 \x20   junk = [probe_loop for probe_loop in xs]\n    use(probe_loop, junk)\n\
                 \x20   use([1 for probe_source in table(probe_source)])\n\
                 \x20   getattr(K(), 'probe_named', 'idle_fallback')()\n\
                 \x20   idle = 1\n    use([idle for x in xs], {idle: 2 for idle in xs})\n",
    },
    Case {
        file: "A.java",
        source: "class A {\n  static <T> void probeTyped() {}\n  static void probePlain() {}\n  static void idleMethod() {}\n\
                 \x20 void start(int idleMethod) {\n    Runnable r = A::<String>probeTyped;\n    r.run();\n\
                 \x20   Runnable s = A::probePlain;\n    s.run();\n    use(idleMethod);\n  }\n}\n",
    },
    Case {
        file: "a.m",
        source: "@implementation K\n- (void)probe:(id)a with:(id)b { }\n- (void)probeText:(id)a with:(id)b { }\n\
                 - (void)idle { }\n- (void)idle:(id)a { }\n\
                 - (void)start { [self go:@selector(probe: with:)]; [self go:NSSelectorFromString(@\"probeText:with:\")];\n\
                 \x20 [self go:@selector(idle:with:)]; }\n@end\n",
    },
    Case {
        file: "a.c",
        source: "typedef void (*F)(void);\nvoid probe_declared(void) {}\nvoid probe_early(void) {}\nvoid idle(void) {}\n\
                 void run(void) { extern void probe_declared(void); F a = probe_declared; a(); F b = probe_early; b();\n\
                 \x20 int probe_early = 1; use(probe_early); int idle = 2; { use(idle); } }\n",
    },
    Case {
        file: "a.cpp",
        source: "void probe_if() {}\nvoid probe_catch() {}\nvoid idle() {}\n\
                 void run(int n) { if (int probe_if = n) { use(probe_if); } auto a = probe_if; a();\n\
                 \x20 try { n = 1; } catch (E probe_catch) { use(probe_catch); } auto b = probe_catch; b();\n\
                 \x20 int idle = 1; if (n) { use(idle); } }\n",
    },
    Case {
        file: "a.swift",
        source: "func probeElse() {}\nfunc probeAfter() {}\nfunc probeShadow() {}\nfunc idle() {}\n\
                 func run(v: Int?, xs: [Int]) {\n  if let probeElse = v { use(probeElse) } else { use(probeElse) }\n\
                 \x20 for probeAfter in xs { use(probeAfter) }\n  use(probeAfter)\n\
                 \x20 let probeShadow = probeShadow\n  use(probeShadow)\n\
                 \x20 let idle = 1\n  if v == nil { use(idle) }\n  guard let idle = v else { return }\n  use(idle)\n}\n",
    },
    Case {
        file: "a.rb",
        source: "def probe_block\n  1\nend\ndef probe_early\n  1\nend\ndef idle\n  1\nend\n\
                 def run(xs)\n  xs.each { |probe_block| use(probe_block) }\n  use(probe_block)\n\
                 \x20 use(probe_early)\n  probe_early = 1\n  use(probe_early)\n\
                 \x20 idle = 1\n  xs.each { |x| use(idle, x) }\nend\n",
    },
    Case {
        file: "b.cpp",
        source: "struct K {\n  static void probe_static() {}\n  static void probe_outside() {}\n  static void idle_method() {}\n\
                 \x20 static void run() { auto f = probe_static; f(); }\n  void go();\n};\n\
                 void K::go() { auto f = probe_outside; f(); int idle_method = 1; use(idle_method); }\n\
                 void other() { use(idle_method); }\n\
                 void probe_argument() {}\nvoid probe_started() {}\nvoid probe_plain() {}\nvoid idle() {}\n\
                 template <void (*F)()> void run_it() { F(); }\n\
                 void start() { run_it<&probe_argument>(); run_it<probe_plain>(); std::thread t(probe_started); }\n\
                 struct probe_built { probe_built() {} };\nstruct idle_built { idle_built() {} };\n\
                 void build() { auto p = std::make_unique<probe_built>(); }\n",
    },
    Case {
        file: "b.rs",
        source: "use crate::x::probe_renamed as given;\nuse crate::x::other as unread;\n\
                 fn probe_renamed() {}\nfn idle() {}\nfn probe_in_macro() {}\nfn probe_called_in_macro() {}\n\
                 fn probe_typed<T>() {}\nmod api { pub fn probe_behind() {} }\nuse self::api::probe_behind as kept;\n\
                 macro_rules! each { () => { register(probe_in_macro); probe_called_in_macro(); probe_typed::<u8>(); }; }\n\
                 fn run() { let f = given; f(); let g = self::kept; g(); each!(); }\n\
                 struct S { probe_field: u8 }\nfn probe_field() {}\n\
                 fn take(s: S) { let S { probe_field: other } = s; let h = probe_field; h(); drop(other); }\n",
    },
    Case {
        file: "b.py",
        source: "from b import probe_renamed as given, other as unread\ndef probe_renamed(): pass\ndef probe_two(): pass\ndef idle(): pass\n\
                 def run():\n    from b import probe_two as two\n    register(given, two)\n\
                 def probe_global(): pass\n\
                 def outer():\n    idle = probe_global = 1\n    def inner():\n        nonlocal idle\n        global probe_global\n\
                 \x20       use(idle, probe_global)\n\
                 from builtins import getattr as lookup\ndef probe_looked_up(): pass\ndef probe_injected(): pass\n\
                 def ask(o): return lookup(o, 'probe_looked_up')()\n\
                 def route(db: Annotated[Session, Depends(probe_injected)]): pass\n",
    },
    Case {
        file: "b.ts",
        source: "import { probeRenamed as given, probeTwo as two, other as unread } from './b';\n\
                 export function probeRenamed() {}\nexport function probeTwo() {}\nexport function idle() {}\nregister(given, { two });\n",
    },
    Case {
        file: "b.kt",
        source: "import a.probeRenamed as given\nimport a.probeTwo as two\nimport a.other as unread\n\
                 fun probeRenamed() {}\nfun probeTwo() {}\nfun idle() {}\nfun go() { run(::given); run(::two) }\n",
    },
    Case {
        file: "a.ts",
        source: "function probeSwitch() {}\nfunction probeBlock() {}\nfunction idle() {}\n\
                 function run(n: number) {\n  switch (n) { case 1: const probeSwitch = 1; use(probeSwitch); }\n  use(probeSwitch);\n\
                 \x20 { const probeBlock = 1; use(probeBlock); }\n  use(probeBlock);\n\
                 \x20 use(() => idle);\n  const idle = 1;\n}\n",
    },
];

/// What stands between the name and the call that reaches it: a macro, two imports, the key of a map, an object.
const BEHIND_ANOTHER_NAME: &[Case] = &[
    Case {
        file: "a.rs",
        source: "mod api {\n  pub fn probe_twice() {}\n}\nfn probe_route() {}\nfn idle() {}\n\
                 use self::api::probe_twice as first;\nuse self::first as second;\n\
                 macro_rules! made { () => { build::<idle>() }; }\n\
                 fn run(call: fn(fn())) {\n  register!(route::<probe_route>);\n  call(second);\n}\n",
    },
    Case {
        file: "a.go",
        source: "package a\n\nfunc probeKey() {}\nfunc probeIndex() {}\nfunc idle() {}\n\n\
                 var table = map[int]string{keep(probeKey): \"x\"}\nvar other = map[int]K{keep(probeIndex): K{idle: 1}}\n",
    },
    Case {
        file: "a.py",
        source: "class K:\n    def probe_late(self): pass\n    def idle(self): pass\n\n\
                 def ask(o):\n    find(o, 'probe_late')()\n    other(o, 'idle')\n\n\
                 def ask_again(o):\n    find(o, 'probe_too')()\n\ndef probe_too(): pass\n\n\
                 from builtins import getattr as find, max as other\nask(K())\n",
    },
    Case {
        file: "b.py",
        source: "from operator import attrgetter\nclass K:\n    def probe_path(self): pass\n    def idle(self): pass\n\n\
                 def run(): attrgetter('probe_path')(K())()\n\ndef probe_near(): pass\nTABLE = [probe_near]\n\n\
                 def unrelated():\n    from builtins import getattr as attrgetter\n\nrun()\n",
    },
    // `One a(1)` and `return {1};` call a constructor that they do not name (ISO/IEC 14882:2017, 11.6).
    Case {
        file: "b.cpp",
        source: "struct ProbeAlias {\n  ProbeAlias(int a) {}\n};\nstruct ProbeBack {\n  ProbeBack(int a) {}\n};\nvoid idle() {}\n\
                 using One = ProbeAlias;\nvoid run() { One a(1); }\nauto make() -> ProbeBack { return {1}; }\n",
    },
    Case {
        file: "a.cpp",
        source: "struct K {\n  static void probe_dot() {}\n  static void probe_arrow() {}\n  static void idle() {}\n};\n\
                 void run(K k, K* p) { auto f = k.probe_dot; f(); f = p->probe_arrow; f(); k.idle = 1; }\n",
    },
];

fn cases() -> impl Iterator<Item = &'static Case> {
    let near = CASES.iter().chain(NEAR_A_BINDING);
    near.chain(BEHIND_ANOTHER_NAME)
}

fn index(dir: &Path, file: &str, source: &str) -> GraphStore {
    let sources = dir.join("src");
    std::fs::create_dir_all(&sources).expect("sources");
    std::fs::write(sources.join(file), source).expect("source");
    let graph = dir.join("graph");
    indexer::index_codebase(&sources, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    store
}

/// `(name, id)` of the functions and methods whose name starts with `prefix`, in any case.
fn named(store: &GraphStore, prefix: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for label in ["Function", "Method"] {
        let query = format!("MATCH (n:{label}) RETURN n.name, n.id ORDER BY n.id");
        for row in store.execute_query(&query).expect("symbols").rows {
            if row[0].to_lowercase().starts_with(prefix) {
                found.push((row[0].clone(), row[1].clone()));
            }
        }
    }
    found
}

fn impact(store: &GraphStore, id: &str) -> ImpactResult {
    get_impact(store, id).expect("impact")
}

fn is_told_as_a_value(impact: &ImpactResult) -> bool {
    let mut reasons = impact.epistemic_reasons.iter();
    reasons.any(|reason| reason.contains("read this name as a value"))
}

#[test]
fn a_function_that_a_call_reaches_unnamed_is_never_exact() {
    let (mut wrong, mut bound) = (Vec::new(), 0);
    for case in cases() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = index(dir.path(), case.file, case.source);
        let probes = named(&store, "probe");
        let written = case.source.to_lowercase().matches("probe").count();
        assert!(probes.len() >= 2 && written > probes.len(), "{}", case.file);
        for (name, id) in probes {
            let found = impact(&store, &id);
            // The engine of Java binds `A::probeRef` as a call of `start` (ADR-0067); the name stays a doubt (ADR-0068).
            let forms = [
                format!("::{name}"),
                format!("::<String>{name}"),
                format!("{name}::new"),
            ];
            let is_bound = case.file == "A.java" && forms.iter().any(|it| case.source.contains(it));
            let is_start = |it: &ImpactNode| is_bound && it.id.contains("::start#");
            assert!(found.callers.iter().all(is_start), "{}: {name}", case.file);
            bound += found.callers.len();
            if found.epistemic != Boundary::LowerBound || !is_told_as_a_value(&found) {
                wrong.push((case.file, name));
            }
        }
    }
    assert_eq!(wrong, []);
    assert!(bound > 0, "no reference of Java is bound");
}

/// A parameter, a local variable, a field or a key of the same name is another thing.
#[test]
fn a_function_whose_name_no_file_reads_as_a_value_keeps_its_exact_answer() {
    let mut wrong = Vec::new();
    for case in cases() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = index(dir.path(), case.file, case.source);
        let idle = named(&store, "idle");
        assert!(!idle.is_empty(), "{}", case.file);
        for (name, id) in idle {
            let found = impact(&store, &id);
            if found.epistemic != Boundary::NoKnownGap {
                wrong.push((case.file, name, found.epistemic_reasons));
            }
        }
    }
    assert_eq!(wrong, []);
}

/// The type before the name says which method is meant, and which language reads it says whether it can be.
#[test]
fn a_name_read_of_another_type_or_in_another_language_is_not_the_function() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sources = dir.path().join("src");
    std::fs::create_dir_all(&sources).expect("sources");
    std::fs::write(sources.join("b.py"), "TABLE = [other, make]\n").expect("source");
    let source = "struct A;\nstruct B;\nimpl A { fn make() {} }\nimpl B { fn make() {} }\nfn make() {}\nfn other() {}\n\
                  fn run(v: Option<i32>) { v.map(|_| ()).map_or_else(B::make, |_| ()); }\n";
    let store = index(dir.path(), "a.rs", source);
    let boundary = |id: &str| impact(&store, id).epistemic;
    assert!(is_told_as_a_value(&impact(&store, "a.rs::B::make")));
    assert_eq!(boundary("a.rs::A::make"), Boundary::NoKnownGap);
    assert_eq!(boundary("a.rs::make"), Boundary::NoKnownGap);
    assert_eq!(boundary("a.rs::other"), Boundary::NoKnownGap);
}

#[test]
fn a_graph_that_does_not_keep_the_names_read_as_values_is_never_exact_about_a_function() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = index(dir.path(), "a.py", "def idle(): pass\nclass K: pass\n");
    assert_eq!(impact(&store, "a.py::idle").epistemic, Boundary::NoKnownGap);
    store
        .execute_query("MATCH (m:GraphMarker {id: 'value_reads_form'}) DELETE m")
        .expect("a graph of an earlier release");
    let older = impact(&store, "a.py::idle");
    assert_eq!(older.epistemic, Boundary::LowerBound);
    assert!(older.epistemic_reasons[0].contains("full: true"));
    assert_eq!(impact(&store, "a.py::K").epistemic, Boundary::NoKnownGap);
}

#[test]
fn a_refresh_forgets_a_name_that_is_no_longer_read_and_learns_a_new_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let both = "def first(): pass\ndef second(): pass\n";
    drop(index(
        dir.path(),
        "a.py",
        &format!("{both}TABLE = [first]\n"),
    ));
    let (sources, graph) = (dir.path().join("src"), dir.path().join("graph"));
    let manifest = dir.path().join("manifest.json");
    indexer::write_full_manifest(&sources, &manifest, &indexer::IndexOptions::default())
        .expect("manifest");
    std::fs::write(
        sources.join("a.py"),
        format!("{both}LONGER_TABLE = [second]\n"),
    )
    .expect("edit");
    let prior = indexer::manifest::load(&manifest).expect("prior manifest");
    let options = indexer::IndexOptions::default();
    indexer::index_incremental(&sources, &graph, &manifest, &options, &prior).expect("refresh");
    let store = GraphStore::open_or_create(&graph).expect("open");
    assert_eq!(
        impact(&store, "a.py::first").epistemic,
        Boundary::NoKnownGap
    );
    assert_eq!(
        impact(&store, "a.py::second").epistemic,
        Boundary::LowerBound
    );
}

/// Java leaves the arguments of the type in the call site (`new Foo<>()`), which then named no class.
#[test]
fn an_open_construction_with_type_arguments_names_its_class() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = "class Box<T> {\n  Box(T one) {}\n  Box(T one, T two) {}\n}\nclass Lid<T> {}\n\
                  class Shop {\n  Object sell(Object o) { return new Box<>(o, o); }\n}\n";
    let store = index(dir.path(), "Shop.java", source);
    let found = impact(&store, "Shop.java::Box");
    let known = found.users.len() as u64 + found.unresolved_callsites_naming_target;
    assert!(known > 0, "{:?}", found.epistemic_reasons);
    assert_eq!(
        impact(&store, "Shop.java::Lid").epistemic,
        Boundary::NoKnownGap
    );
}

/// The call of a constructor that the source declares goes to its method; the class has that dependent too (ADR-0067).
#[test]
fn a_class_of_java_with_a_constructor_keeps_those_who_make_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = "class One {\n  One(int a) {}\n}\nclass Sub extends One {\n  Sub() { super(1); }\n}\n\
                  interface Maker { One make(int a); }\nclass Shop {\n  One sell() { return new One(1); }\n\
                  \x20 Maker maker() { return One::new; }\n  void idle() {}\n}\n";
    let store = index(dir.path(), "Shop.java", source);
    let found = impact(&store, "Shop.java::One");
    let mut users: Vec<&str> = found.users.iter().map(|it| it.id.as_str()).collect();
    users.sort_unstable();
    assert_eq!(
        users,
        [
            "Shop.java::Shop::maker#7",
            "Shop.java::Shop::sell#5",
            "Shop.java::Sub::Sub#2"
        ]
    );
}

/// A selector that Objective-C spells whole reaches the method of Swift that has its first word as a name.
#[test]
fn a_selector_of_objective_c_reaches_a_method_of_swift() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sources = dir.path().join("src");
    std::fs::create_dir_all(&sources).expect("sources");
    let swift = "class K {\n  @objc func probe(_ a: Int, with b: Int) {}\n  @objc func idle(_ a: Int) {}\n}\n";
    std::fs::write(sources.join("K.swift"), swift).expect("source");
    let store = index(
        dir.path(),
        "a.m",
        "@implementation L\n- (void)probe { }\n- (void)start { [k go:@selector(probe:with:)]; }\n@end\n",
    );
    let told = |(_, id): &(String, String)| (id.clone(), is_told_as_a_value(&impact(&store, id)));
    let found: Vec<_> = named(&store, "probe").iter().map(told).collect();
    assert_eq!(found.len(), 2);
    for (id, is_told) in found {
        assert_eq!(is_told, id.starts_with("K.swift"), "{id}");
    }
    let (_, idle) = named(&store, "idle").remove(0);
    assert!(!is_told_as_a_value(&impact(&store, &idle)));
}

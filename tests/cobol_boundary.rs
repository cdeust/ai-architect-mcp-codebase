//! No answer on a COBOL symbol is `exact` (ADR-0070): a job, a transaction or the content of a file can name a program
//! where no source of the graph says it.

use ai_architect_mcp::clustering::{get_impact, ImpactResult};
use ai_architect_mcp::epistemic::Boundary;
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::{indexer, resolver};

fn graph_of(dir: &std::path::Path, files: &[(&str, &str)]) -> GraphStore {
    let (sources, graph) = (dir.join("src"), dir.join("graph"));
    std::fs::create_dir(&sources).expect("mkdir");
    for (name, text) in files {
        std::fs::write(sources.join(name), text).expect("write");
    }
    indexer::index_codebase(&sources, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    store
}

fn is_told_as_a_value(impact: &ImpactResult) -> bool {
    let mut reasons = impact.epistemic_reasons.iter();
    reasons.any(|reason| reason.contains("read this name as a value"))
}

/// The program that calls: the name comes from its own literals, or from a record that no source holds.
const CALLER: &str = "identification division. program-id. caller.
data division.
file section.
fd names-file.
01 name-record pic x(8).
working-storage section.
01 ws-pgm pic x(8) value 'VALUED'.
01 ws-table. 05 filler pic x(8) value 'LISTED  '. 05 filler pic x(8) value 'moved-by'.
01 ws-prefix pic x(4) value 'JOIN'.
procedure division.
main.
  call ws-pgm.
  move 'MOVED' to ws-pgm. call ws-pgm.
  read names-file into ws-pgm. call ws-pgm.
  string ws-prefix 'ED' delimited by size into ws-pgm. call ws-pgm.
  exec sql select pgm into :ws-pgm from routes where id = 1 end-exec. call ws-pgm.
  exec cics link program('LINKED') end-exec.
  exec cics xctl program(ws-pgm) end-exec.
  goback.
";

const JOB: &str = "//NIGHT JOB (ACCT)\n//STEP1 EXEC PGM=BATCHED\n";
const TRANSACTIONS: &str = "DEFINE TRANSACTION(TR01) GROUP(APP) PROGRAM(STARTED)\n";

/// The programs that a literal of the graph names, which the names read as values show (ADR-0068).
const NAMED: [&str; 5] = ["VALUED", "LISTED", "MOVED-BY", "MOVED", "LINKED"];
/// Those that nothing the graph reads can show.
const UNNAMED: [&str; 5] = ["READ-IN", "JOINED", "ROUTED", "BATCHED", "STARTED"];

#[test]
fn a_program_that_a_value_a_job_or_a_transaction_can_name_is_never_exact() {
    let programs = NAMED.iter().chain(&UNNAMED).map(|name| {
        let text = format!(
            "identification division. program-id. {name}.\nprocedure division.\nm. entry 'E-{name}'. goback.\n"
        );
        (format!("{name}.cbl"), text)
    });
    let programs: Vec<(String, String)> = programs.collect();
    let mut files = vec![
        ("caller.cbl", CALLER),
        ("night.jcl", JOB),
        ("app.csd", TRANSACTIONS),
    ];
    files.extend(
        programs
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str())),
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let store = graph_of(dir.path(), &files);

    for name in NAMED.iter().chain(&UNNAMED) {
        for id in [
            format!("{name}.cbl::{name}"),
            format!("{name}.cbl::{name}::E-{name}"),
        ] {
            let found = get_impact(&store, &id).expect("impact");
            assert!(found.callers.is_empty(), "{id}");
            assert_eq!(found.epistemic, Boundary::LowerBound, "{id}");
            assert!(!found.epistemic_reasons.is_empty(), "{id}");
        }
        let program = get_impact(&store, &format!("{name}.cbl::{name}")).expect("impact");
        assert_eq!(is_told_as_a_value(&program), NAMED.contains(name), "{name}");
    }
}

/// `CALL 'name'` runs a C function whose name has that case, and no edge says it.
#[test]
fn a_c_function_that_a_cobol_program_calls_is_not_exact() {
    let program = "identification division. program-id. p.\nprocedure division.\nm. call 'read_all'. call 'WRITE_ALL'.\n";
    let c = "void read_all(void) {}\nvoid WRITE_ALL(void) {}\nvoid read_ALL(void) {}\n";
    let dir = tempfile::tempdir().expect("tempdir");
    let store = graph_of(dir.path(), &[("p.cbl", program), ("lib.c", c)]);
    let boundary = |name: &str| {
        let found = get_impact(&store, &format!("lib.c::{name}")).expect("impact");
        found.epistemic
    };
    assert_eq!(boundary("read_all#1"), Boundary::LowerBound);
    assert_eq!(boundary("WRITE_ALL#2"), Boundary::LowerBound);
    assert_eq!(boundary("read_ALL#3"), Boundary::Exact);
}

/// The name comes from a record, so no literal of the graph says which function runs.
#[test]
fn a_function_that_a_variable_of_cobol_can_name_is_not_exact() {
    let program = "identification division. program-id. p.
data division.
working-storage section.
01 ws-pgm pic x(8).
procedure division.
m. accept ws-pgm. call ws-pgm.
";
    let others = [
        ("lib.c", "void idle(void) {}\n"),
        ("lib.rs", "#[no_mangle]\npub extern \"C\" fn spare() {}\n"),
        ("lib.go", "package lib\n\nfunc Lone() {}\n"),
        ("a.py", "def alone(): pass\n"),
    ];
    let boundaries = |cobol: &str| {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut files = others.to_vec();
        files.push(("p.cbl", cobol));
        let store = graph_of(dir.path(), &files);
        [
            "lib.c::idle#1",
            "lib.rs::spare",
            "lib.go::Lone#1",
            "a.py::alone",
        ]
        .map(|id| {
            let found = get_impact(&store, id).expect("impact");
            (found.epistemic, found.epistemic_reasons)
        })
    };
    let (lower, exact) = (Boundary::LowerBound, Boundary::Exact);
    let named = boundaries(program);
    let kinds = named.each_ref().map(|(boundary, _)| *boundary);
    assert_eq!(kinds, [lower, lower, lower, exact], "{named:?}");
    let unnamed = boundaries(&program.replace("call ws-pgm", "goback"));
    let kinds = unnamed.each_ref().map(|(boundary, _)| *boundary);
    assert_eq!(kinds, [exact; 4], "{unnamed:?}");
}

/// Whatever the symbol is, and whatever the graph holds beside it.
#[test]
fn no_cobol_symbol_is_exact_and_the_other_languages_keep_theirs() {
    let program = "identification division. program-id. p.
procedure division.
main. perform used. goback.
used. exit.
unused. exit.
apart section.
inside. exit.
";
    let dir = tempfile::tempdir().expect("tempdir");
    let store = graph_of(
        dir.path(),
        &[
            ("P.CBL", program),
            (
                "f.cob",
                "identification division. function-id. f.\nprocedure division.\nm. goback.\n",
            ),
            ("UNCOPIED.cpy", "       PART. EXIT.\n"),
            ("a.py", "def idle(): pass\n"),
        ],
    );
    let ids = store
        .execute_query("MATCH (f:Function) WHERE f.language = 'cobol' RETURN f.id ORDER BY f.id")
        .expect("functions");
    let mut ids: Vec<String> = ids.rows.into_iter().flatten().collect();
    assert_eq!(ids.len(), 9, "{ids:?}");
    ids.extend(["P.CBL", "UNCOPIED.cpy"].map(String::from));
    for id in ids {
        let found = get_impact(&store, &id).expect("impact");
        assert_eq!(found.epistemic, Boundary::LowerBound, "{id}");
    }
    let python = get_impact(&store, "a.py::idle").expect("impact");
    assert_eq!(python.epistemic, Boundary::Exact);
}

#[test]
fn a_change_of_a_cobol_paragraph_is_a_lower_bound() {
    let program = "program-id. p.\nprocedure division.\nidle.\n    goback.\n";
    let dir = tempfile::tempdir().expect("tempdir");
    let store = graph_of(dir.path(), &[("p.cbl", program)]);
    let diff =
        "diff --git a/p.cbl b/p.cbl\n--- a/p.cbl\n+++ b/p.cbl\n@@ -4,1 +4,1 @@\n-old\n+new\n";
    let change = ai_architect_mcp::git_diff::analyze_diff(&store, diff).expect("the diff");
    let mut changed = change.symbols_affected.iter();
    assert!(changed.any(|it| it.name == "IDLE"), "the paragraph");
    assert_eq!(change.epistemic, "lower-bound");
    let reasons = &change.epistemic_reasons;
    assert!(reasons.iter().any(|it| it.contains("COBOL")), "{reasons:?}");
}

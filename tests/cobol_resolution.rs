//! What each COBOL statement runs, and what each `COPY` names (ADR-0070). The answers follow ISO/IEC 1989 and what
//! GnuCOBOL does with the same sources.

use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::{indexer, resolver};
use std::path::Path;

fn write(sources: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = sources.join(name);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }
}

fn graph_of(dir: &Path, files: &[(&str, &str)]) -> GraphStore {
    let (sources, graph) = (dir.join("src"), dir.join("graph"));
    write(&sources, files);
    indexer::index_codebase(&sources, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    store
}

fn rows(store: &GraphStore, query: &str) -> Vec<Vec<String>> {
    store.execute_query(query).expect("the graph").rows
}

/// `caller -> target` of each call, `~>` when the statement runs through the target without naming it.
fn calls(store: &GraphStore) -> Vec<String> {
    let query = "MATCH (a:Function)-[r:Calls_Function_Function]->(b:Function) \
                 RETURN a.id, b.id, r.resolution_method ORDER BY a.id, b.id";
    let edge = |row: &Vec<String>| {
        let arrow = if row[2] == "run-through" { "~>" } else { "->" };
        format!("{} {arrow} {}", row[0], row[1])
    };
    rows(store, query).iter().map(edge).collect()
}

/// `name: reason detail` of each open site.
fn open(store: &GraphStore) -> Vec<String> {
    let query = "MATCH (s:CallSite) WHERE s.is_resolved = false \
                 RETURN s.callee_name, s.unresolved_reason, s.unresolved_detail ORDER BY s.id";
    let told = |row: &Vec<String>| format!("{}: {} {}", row[0], row[1], row[2]);
    rows(store, query).iter().map(told).collect()
}

fn check(files: &[(&str, &str)], expected: &[&str], left_open: &[&str]) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = graph_of(dir.path(), files);
    assert_eq!(calls(&store), expected);
    assert_eq!(open(&store), left_open);
}

#[test]
fn a_label_is_of_its_program_and_of_its_section() {
    let source = "program-id. one. procedure division.
main section.
begin. perform work. perform step of other. perform twice. goback.
work. exit.
other section.
step. go to work.
work. exit.
program-id. two. procedure division.
main. perform work.
twice. exit.
twice. exit.
again. perform twice.
";
    check(
        &[("a.cbl", source)],
        &[
            "a.cbl::ONE -> a.cbl::ONE::MAIN",
            "a.cbl::ONE ~> a.cbl::ONE::MAIN::BEGIN",
            "a.cbl::ONE ~> a.cbl::ONE::MAIN::WORK",
            "a.cbl::ONE::MAIN::BEGIN -> a.cbl::ONE::MAIN::WORK",
            "a.cbl::ONE::MAIN::BEGIN -> a.cbl::ONE::OTHER::STEP",
            "a.cbl::ONE::OTHER::STEP -> a.cbl::ONE::OTHER::WORK",
            "a.cbl::TWO -> a.cbl::TWO::MAIN",
        ],
        &[
            "TWICE: not_found ",
            "TWICE: ambiguous_candidates 2",
            "WORK: not_found ",
        ],
    );
}

#[test]
fn a_range_runs_what_stands_between_its_ends() {
    let source = "program-id. p. procedure division.
main. perform a thru a-exit. perform s. go to z.
a. continue.
between. continue.
a-exit. exit.
s section.
s1. exit.
s2. exit.
t section.
z. exit.
";
    check(
        &[("a.cbl", source)],
        &[
            "a.cbl::P -> a.cbl::P::MAIN",
            "a.cbl::P::MAIN -> a.cbl::P::A",
            "a.cbl::P::MAIN -> a.cbl::P::A-EXIT",
            "a.cbl::P::MAIN ~> a.cbl::P::BETWEEN",
            "a.cbl::P::MAIN -> a.cbl::P::S",
            "a.cbl::P::MAIN ~> a.cbl::P::S::S1",
            "a.cbl::P::MAIN ~> a.cbl::P::S::S2",
            "a.cbl::P::MAIN -> a.cbl::P::T::Z",
        ],
        &[],
    );
}

#[test]
fn a_call_finds_the_program_of_that_name() {
    let caller = "program-id. main. procedure division.
start-it. call 'NESTED'. call 'shared'. call 'Other'. call 'OTHER-ENTRY'. call 'TWICE'.
  call 'NOWHERE'. call 'CEEDAYS'. call ws-pgm.
program-id. nested. procedure division.
n. call 'SHARED'. call 'NESTED'.
end program nested.
program-id. shared common. procedure division.
s. goback.
end program shared.
end program main.
";
    let other = "       PROGRAM-ID. OTHER.
       PROCEDURE DIVISION.
       O.  GOBACK.
       P.  ENTRY 'OTHER-ENTRY'.
           GOBACK.
";
    let twice = "       PROGRAM-ID. TWICE.\n";
    // The name of another language that a COBOL program has too.
    let python = "def NOWHERE():\n    pass\n\ndef go():\n    OTHER()\n";
    check(
        &[
            ("a.cbl", caller),
            ("lib/OTHER.CBL", other),
            ("x/t1.cob", twice),
            ("y/t2.cob", twice),
            ("z.py", python),
        ],
        &[
            "a.cbl::MAIN -> a.cbl::MAIN::START-IT",
            "a.cbl::MAIN::NESTED -> a.cbl::MAIN::NESTED::N",
            "a.cbl::MAIN::NESTED::N -> a.cbl::MAIN::SHARED",
            "a.cbl::MAIN::SHARED -> a.cbl::MAIN::SHARED::S",
            "a.cbl::MAIN::START-IT -> a.cbl::MAIN::NESTED",
            "a.cbl::MAIN::START-IT -> a.cbl::MAIN::SHARED",
            "a.cbl::MAIN::START-IT -> lib/OTHER.CBL::OTHER",
            "a.cbl::MAIN::START-IT -> lib/OTHER.CBL::OTHER::OTHER-ENTRY",
            "lib/OTHER.CBL::OTHER -> lib/OTHER.CBL::OTHER::O",
            "lib/OTHER.CBL::OTHER::OTHER-ENTRY -> lib/OTHER.CBL::OTHER::P",
        ],
        &[
            "NESTED: unknown_callee ",
            "TWICE: ambiguous_candidates 2",
            "CEEDAYS: external_callee system_program",
            "WS-PGM: indirect_call program_name_in_a_value",
            "NOWHERE: unknown_callee ",
            "OTHER: unknown_callee ",
        ],
    );
}

#[test]
fn a_function_of_the_user_is_found_by_its_name() {
    let source = "program-id. p.
environment division. configuration section. repository. function twice function all intrinsic.
procedure division.
main. compute x = twice(y).
end program p.
function-id. twice. procedure division.
t. goback.
end function twice.
";
    check(
        &[("a.cbl", source)],
        &[
            "a.cbl::P -> a.cbl::P::MAIN",
            "a.cbl::P::MAIN -> a.cbl::TWICE",
            "a.cbl::TWICE -> a.cbl::TWICE::T",
        ],
        &[],
    );
}

/// The copied file is one text and several programs: its labels and its statements are of each of them.
#[test]
fn a_copied_label_is_of_every_program_that_copies_it() {
    let one = "program-id. one. procedure division.
main. perform load-it. perform ws-init. perform read-it of files.
own-one. exit.
copy LOADER.
copy INIT replacing ==:tag:== by ==ws==.
files section.
copy READER.
";
    let two = "program-id. two. procedure division.
main. copy 'COPYLIB/inline.cpy'. goback.
load-end. exit.
copy LOADER replacing own-one by own-two.
own-two. exit.
";
    let loader = "       LOAD-IT.\n           PERFORM LOAD-END. PERFORM OWN-ONE.\n";
    let loader = format!("{loader}           PERFORM LOAD-MORE.\n       LOAD-MORE. EXIT.\n");
    check(
        &[
            ("one.cbl", one),
            ("two.cbl", two),
            ("copylib/LOADER.cpy", &loader),
            ("copylib/INIT.cpy", "       :TAG:-INIT. EXIT.\n"),
            ("copylib/READER.cpy", "           COPY DEEPER.\n"),
            ("copylib/DEEPER.cpy", "       READ-IT. EXIT.\n"),
            ("copylib/INLINE.cpy", "           PERFORM LOAD-IT.\n"),
        ],
        &[
            "copylib/LOADER.cpy::LOAD-IT -> copylib/LOADER.cpy::LOAD-MORE",
            "copylib/LOADER.cpy::LOAD-IT -> one.cbl::ONE::OWN-ONE",
            "copylib/LOADER.cpy::LOAD-IT -> two.cbl::TWO::LOAD-END",
            "copylib/LOADER.cpy::LOAD-IT -> two.cbl::TWO::OWN-TWO",
            "one.cbl::ONE -> one.cbl::ONE::MAIN",
            "one.cbl::ONE::MAIN -> copylib/DEEPER.cpy::READ-IT",
            "one.cbl::ONE::MAIN -> copylib/INIT.cpy::(TAG)-INIT",
            "one.cbl::ONE::MAIN -> copylib/LOADER.cpy::LOAD-IT",
            "two.cbl::TWO -> two.cbl::TWO::MAIN",
            "two.cbl::TWO::MAIN -> copylib/LOADER.cpy::LOAD-IT",
        ],
        // ONE has no such label.
        &["LOAD-END: not_found "],
    );
}

#[test]
fn a_copy_names_the_nearest_file_of_its_name() {
    let source = "program-id. p.\ndata division.\nworking-storage section.
copy REC. copy BOTH. copy TWINS. copy 'b/twins.cpy'. copy SQLCA. copy NOWHERE. copy PROG.
";
    let data = "       01  REC PIC X.\n";
    let dir = tempfile::tempdir().expect("tempdir");
    let store = graph_of(
        dir.path(),
        &[
            ("app/src/p.cbl", source),
            ("REC.CPY", data),
            ("app/copy/both.cpy", data),
            ("other/copy/both.cpy", data),
            ("a/twins.cpy", data),
            ("b/twins.cpy", data),
            ("app/src/prog.cbl", "       PROGRAM-ID. PROG.\n"),
            ("REC.txt", "not COBOL"),
        ],
    );
    let copied = rows(
        &store,
        "MATCH (:File)-[r:Imports_File_File]->(f:File) RETURN f.id, r.resolution_method ORDER BY f.id",
    );
    assert_eq!(
        copied,
        [
            ["REC.CPY", "import-scope-lookup"],
            ["app/copy/both.cpy", "package-proximity"],
            ["app/src/prog.cbl", "import-scope-lookup"],
            ["b/twins.cpy", "import-scope-lookup"],
        ]
    );
    let left = rows(
        &store,
        "MATCH (i:Import) WHERE i.is_resolved = false RETURN i.path ORDER BY i.path",
    );
    assert_eq!(left, [["NOWHERE"], ["SQLCA"], ["TWINS"]]);
}

/// Files that copy each other end, and so do labels in no program.
#[test]
fn copies_that_lead_back_are_followed_once() {
    check(
        &[
            (
                "p.cbl",
                "program-id. p. procedure division.\nm. perform a. perform b.\ncopy ONE.\n",
            ),
            ("one.cpy", "       A. EXIT.\n           COPY TWO.\n"),
            ("two.cpy", "       B. EXIT.\n           COPY ONE.\n"),
            ("alone.cpy", "       C. PERFORM D.\n       D. EXIT.\n"),
            ("lost.cpy", "           PERFORM E.\n"),
        ],
        &[
            "alone.cpy::C -> alone.cpy::D",
            "p.cbl::P -> p.cbl::P::M",
            "p.cbl::P::M -> one.cpy::A",
            "p.cbl::P::M -> two.cpy::B",
        ],
        &["E: not_found no program of the graph copies this file"],
    );
}

/// The edit of a copied file changes what the files that copy it run, although their text did not change.
#[test]
fn a_refresh_of_a_copied_file_reaches_the_programs_that_copy_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let program = "program-id. p. procedure division.\nmain. perform a.\ncopy PARTS.\n";
    drop(graph_of(
        dir.path(),
        &[("p.cbl", program), ("PARTS.cpy", "       A. EXIT.\n")],
    ));
    let (sources, graph) = (dir.path().join("src"), dir.path().join("graph"));
    let manifest = dir.path().join("manifest.json");
    let options = indexer::IndexOptions::default();
    indexer::write_full_manifest(&sources, &manifest, &options).expect("manifest");
    let refresh = |text: &str| {
        write(&sources, &[("PARTS.cpy", text)]);
        let prior = indexer::manifest::load(&manifest).expect("prior manifest");
        indexer::index_incremental(&sources, &graph, &manifest, &options, &prior).expect("refresh");
        let store = GraphStore::open_or_create(&graph).expect("open");
        resolver::resolve_graph(&store).expect("resolve");
        (calls(&store), open(&store))
    };
    let start = "p.cbl::P -> p.cbl::P::MAIN".to_string();
    let (edges, left) = refresh("       ANOTHER-NAME. EXIT.\n");
    assert_eq!(edges, std::slice::from_ref(&start));
    assert_eq!(left, ["A: not_found "]);
    let (edges, left) = refresh("       B. EXIT.\n       A. EXIT.\n       C. EXIT.\n");
    assert_eq!(edges, [start, "p.cbl::P::MAIN -> PARTS.cpy::A".to_string()]);
    assert_eq!(left, [""; 0]);
}

/// A refresh passes over what did not change, so the COBOL files of a graph from before this language would stay
/// without symbols: it is refused, and `analyze_codebase` then reads everything.
#[test]
fn a_graph_from_before_cobol_is_not_refreshed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let program = "program-id. p. procedure division.\nmain. goback.\n";
    let store = graph_of(dir.path(), &[("p.cbl", program)]);
    let older = "MATCH (m:GraphMarker {id: 'value_reads_form'}) SET m.value = '1'";
    store.execute_query(older).expect("an earlier form");
    drop(store);
    let (sources, graph) = (dir.path().join("src"), dir.path().join("graph"));
    let manifest = dir.path().join("manifest.json");
    let options = indexer::IndexOptions::default();
    indexer::write_full_manifest(&sources, &manifest, &options).expect("manifest");
    let prior = indexer::manifest::load(&manifest).expect("prior manifest");
    let refused = indexer::index_incremental(&sources, &graph, &manifest, &options, &prior);
    let refusal = refused.map(|_| ()).expect_err("a refusal");
    assert!(refusal.contains("full reindex required"), "{refusal}");
}

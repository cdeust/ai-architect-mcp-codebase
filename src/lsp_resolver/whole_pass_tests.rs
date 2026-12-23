//! What ends a pass: the last site, or a server that no longer answers. Never the clock of a whole pass, which left
//! most sites of a large repository out. Driven against `tests/fixtures/lsp/fake_server_timed.py`.

use super::outside_targets_tests::insert_caller_and_site;
use super::*;
use crate::lsp_client::{ReadinessOutcome, ServerHealth};

const FILES: usize = 40;

struct Server {
    load_steps: usize,
    answers: usize,
    delay_ms: usize,
    timeout: Duration,
}

/// The result of a pass over `FILES` files of one site each, the health of the server, and what the server was sent.
fn pass_against(server: &Server) -> Option<(LspResolutionResult, ServerHealth, Vec<String>)> {
    if !lsp_client::is_command_available("python3") {
        eprintln!("skipping: python3 is needed by this fixture");
        return None;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let root = std::fs::canonicalize(dir.path()).expect("canonicalize");
    let store = GraphStore::open_or_create(&root.join("db")).expect("open");
    store.create_schema().expect("schema");
    for i in 0..FILES {
        let file = format!("f{i:02}.rs");
        std::fs::write(root.join(&file), "fn f() {}\n").expect("write");
        insert_caller_and_site(&store, &file, "f");
    }
    let unresolved = collect_unresolved_callsites(&store).expect("collect");
    let node_index = build_node_position_index(&store).expect("index");
    let plan = PassPlan {
        codebase_path: &root,
        language: "rust",
        start: Instant::now(),
        ctx: SiteContext {
            node_index: &node_index,
            canonical_root: &root,
            twins: &crate::resolver::cfg_verdict::TwinView::default(),
        },
        target_map: &cargo_targets::discover(&root), // no Cargo.toml: every file may be asked about
    };
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/lsp/fake_server_timed.py"
    );
    let log = root.join("events.log");
    let numbers = [server.load_steps, server.answers, server.delay_ms].map(|n| n.to_string());
    let args = [script, log.to_str().expect("utf8")];
    let args: Vec<&str> = args
        .into_iter()
        .chain(numbers.iter().map(String::as_str))
        .collect();
    let mut client =
        LspClient::start_unchecked("python3", &args, &root, server.timeout).expect("spawn");
    let pass = resolve_with_client(&store, &mut client, &plan, &unresolved).expect("healthy");
    let health = client.server_health().clone();
    let _ = client.shutdown();
    let events = std::fs::read_to_string(&log).expect("read log");
    let events = events.lines().map(String::from).collect();
    Some((pass.into_result(0, health.clone()), health, events))
}

#[test]
fn every_site_is_asked_about_however_long_the_pass_takes() {
    let slow = Server {
        load_steps: 0,
        answers: FILES,
        delay_ms: 50,
        timeout: Duration::from_secs(1), // half of what the answers take together
    };
    let Some((result, _, events)) = pass_against(&slow) else {
        return;
    };
    assert_eq!(
        (result.failed_count, result.skipped_count),
        (FILES as u64, 0)
    );
    assert!(result.skipped_by_reason.is_empty());
    let documents = events.iter().filter(|e| e.starts_with("textDocument/did"));
    let documents: Vec<&str> = documents.map(|e| &e["textDocument/did".len()..]).collect();
    assert_eq!(
        documents,
        ["Open", "Close"].repeat(FILES),
        "one document open at a time"
    );
}

#[test]
fn a_server_that_stops_answering_ends_the_pass_and_the_sites_left_are_counted() {
    let gone = Server {
        load_steps: 0,
        answers: 3,
        delay_ms: 0,
        timeout: Duration::from_millis(500),
    };
    let Some((result, _, events)) = pass_against(&gone) else {
        return;
    };
    assert_eq!(result.failed_count, 3);
    let left = [("no_answer", 2), ("not_asked", FILES as u64 - 5)];
    assert_eq!(
        result.skipped_by_reason,
        left.map(|(why, n)| (why.to_string(), n)).into()
    );
    let asked = events.iter().filter(|e| *e == "textDocument/definition");
    assert_eq!(asked.count(), 5);
}

#[test]
fn a_workspace_loads_for_as_long_as_the_server_says_that_it_does() {
    let loading = Server {
        load_steps: 15,
        answers: FILES,
        delay_ms: 0,
        timeout: Duration::from_secs(1), // two thirds of what the load takes
    };
    let Some((result, health, _)) = pass_against(&loading) else {
        return;
    };
    assert_eq!(health.readiness, ReadinessOutcome::ServerReportedQuiescent);
    assert_eq!(result.failed_count, FILES as u64);
}

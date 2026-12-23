//! Tests of the tally: every site is counted once, whatever became of it.

use super::*;
use crate::graph_store::NODE_FUNCTION;
use std::collections::HashMap;

fn site(id: &str) -> UnresolvedCallSite {
    UnresolvedCallSite {
        id: id.to_string(),
        caller_qn: "src/a.rs::caller".to_string(),
        caller_label: "Function".to_string(),
        callee_name: "x".to_string(),
        file_path: "src/a.rs".to_string(),
        line: 1,
        col: 1,
    }
}

#[test]
fn skipped_accounts_for_every_site_that_got_no_answer() {
    // Review finding 7 (regression). The pass used to ADD, on budget
    // exhaustion, `sites.len() - (resolved + failed)` — the CURRENT
    // file's site count against counters accumulated over ALL files. Once
    // a second file was reached that subtraction saturated to zero, so a
    // truncated pass reported `skipped_count: 0`, indistinguishable from
    // an exhaustive one. A caller had no way to know the answer was
    // partial. `skipped` is now the identity `total - resolved - failed`.
    let dir = tempfile::Builder::new()
        .prefix("lsp_pass_counts")
        .tempdir()
        .expect("tempdir");
    let store = GraphStore::open_or_create(&dir.path().join("db")).expect("open");
    store.create_schema().expect("schema");
    let index = HashMap::new();
    let root = dir.path().to_path_buf();
    let ctx = SiteContext {
        node_index: &index,
        canonical_root: &root,
        twins: &crate::resolver::cfg_verdict::TwinView::default(),
    };

    // Ten sites in the pass; only four ever get an answer.
    let mut pass = LspPass::new(10, false);
    pass.record(&store, &site("s1"), Ok(None), &ctx);
    pass.record(&store, &site("s2"), Ok(None), &ctx);
    pass.record(&store, &site("s3"), Err("broken pipe".to_string()), &ctx);
    // A timed-out request produced no answer at all: neither resolved nor
    // failed, so the identity counts it as skipped. Uses the sentinel
    // `lsp_client` actually raises rather than a hand-written string that
    // merely contains the word.
    pass.record(
        &store,
        &site("s4"),
        Err(format!(
            "{} reading LSP header",
            lsp_client::LSP_TIMEOUT_PREFIX
        )),
        &ctx,
    );

    let out = pass.into_result(0, ServerHealth::not_probed());
    assert_eq!(out.resolved_count, 0);
    assert_eq!(out.failed_count, 3, "three sites were answered negatively");
    assert_eq!(
        out.skipped_count, 7,
        "the six sites never reached plus the timed-out one are skipped"
    );
    let why = [("no_answer".to_string(), 1), ("not_asked".to_string(), 6)];
    assert_eq!(out.skipped_by_reason, why.into());
    assert_eq!(
        out.resolved_count + out.failed_count + out.skipped_count,
        10,
        "the three counters must partition the pass"
    );
}

/// Issue #284 (lot 5), plan `tasks/plan-issues-282-283-284.md` line 238:
/// ten sites, three of which sit in a file outside every compiled Cargo
/// target. Those three must never touch `failed` — no
/// `textDocument/definition` request was ever issued for them, so "the
/// server said no" would misdescribe it — and the four-way partition
/// must still account for the whole pass.
#[test]
fn outside_target_sites_are_excluded_from_failed_and_covered_by_the_identity() {
    let dir = tempfile::Builder::new()
        .prefix("lsp_pass_outside_targets")
        .tempdir()
        .expect("tempdir");
    let store = GraphStore::open_or_create(&dir.path().join("db")).expect("open");
    store.create_schema().expect("schema");
    let index = HashMap::new();
    let root = dir.path().to_path_buf();
    let ctx = SiteContext {
        node_index: &index,
        canonical_root: &root,
        twins: &crate::resolver::cfg_verdict::TwinView::default(),
    };

    let mut pass = LspPass::new(10, false);
    // Three sites, one file, attributed without ever calling `record`.
    let outside_sites = [site("o1"), site("o2"), site("o3")];
    let outside_refs: Vec<&UnresolvedCallSite> = outside_sites.iter().collect();
    pass.mark_outside_targets(&outside_refs);

    // The other seven are actually attempted: four negative answers
    // (failed), three that never get an answer at all (skipped).
    for i in 0..4 {
        pass.record(&store, &site(&format!("f{i}")), Ok(None), &ctx);
    }
    // The remaining three sites are simply never `record`ed — the
    // identity below accounts for them as skipped without a counter.

    let out = pass.into_result(0, ServerHealth::not_probed());
    assert_eq!(out.outside_targets_count, 3);
    assert_eq!(
        out.failed_count, 4,
        "outside-target sites must not inflate failed_count"
    );
    assert_eq!(out.skipped_count, 3);
    assert_eq!(
        out.resolved_count + out.failed_count + out.skipped_count + out.outside_targets_count,
        10,
        "the four counters must partition the pass"
    );
}

/// A store holding one caller Function and one unresolved CallSite on it.
fn store_with_one_unresolved_site(root: &std::path::Path) -> GraphStore {
    let store = GraphStore::open_or_create(&root.join("db")).expect("open");
    store.create_schema().expect("schema");
    store
        .insert_node(
            NODE_FUNCTION,
            &[
                ("id", "'src/a.rs::caller'"),
                ("name", "'caller'"),
                ("qualified_name", "'src/a.rs::caller'"),
                ("start_line", "1"),
                ("end_line", "3"),
                ("visibility", "'pub'"),
                ("is_async", "false"),
            ],
        )
        .expect("insert caller");
    store
        .insert_node(
            crate::graph_store::NODE_CALL_SITE,
            &[
                ("id", "'src/a.rs::caller::call@1:1'"),
                ("callee_name", "'x'"),
                ("line", "1"),
                ("col", "1"),
                ("is_resolved", "false"),
                ("language", "'rust'"),
            ],
        )
        .expect("insert site");
    store
}

#[test]
fn an_unmapped_definition_leaves_the_site_unresolved() {
    // §10.4: `is_resolved` flips for whichever pass found the callee, and
    // only then — a definition that maps onto no indexed node is a
    // failure, so a later pass must still see the site as open.
    let dir = tempfile::Builder::new()
        .prefix("lsp_pass_mark")
        .tempdir()
        .expect("tempdir");
    let root = std::fs::canonicalize(dir.path()).expect("canonicalize");
    std::fs::create_dir_all(root.join("src")).expect("mkdir");
    std::fs::write(root.join("src/b.rs"), "pub fn target() {}").expect("write");
    let store = store_with_one_unresolved_site(&root);

    let index = super::super::sites::build_node_position_index(&store).expect("index");
    let ctx = SiteContext {
        node_index: &index,
        canonical_root: &root,
        twins: &crate::resolver::cfg_verdict::TwinView::default(),
    };
    let mut pass = LspPass::new(1, false);
    let def = lsp_client::DefinitionResult {
        uri: lsp_client::path_to_file_uri(&root.join("src/b.rs")),
        start_line: 0,
        start_col: 0,
    };
    pass.record(
        &store,
        &site("src/a.rs::caller::call@1:1"),
        Ok(Some(def)),
        &ctx,
    );
    pass.mark_resolved(&store).expect("mark");
    let still_unresolved = store
        .execute_query("MATCH (cs:CallSite) WHERE cs.is_resolved = false RETURN cs.id")
        .expect("query");
    assert_eq!(
        still_unresolved.rows.len(),
        1,
        "an unmapped definition is a failure, not a resolution"
    );
}

/// Issue #393: a definition outside the analyzed root proves the callee
/// external; the site's gap reason becomes `external_callee`, and each
/// failure is counted under what the answer lacked.
#[test]
fn an_out_of_root_definition_makes_a_gap_site_external() {
    let dir = tempfile::Builder::new()
        .prefix("lsp_pass_external")
        .tempdir()
        .expect("tempdir");
    let root = std::fs::canonicalize(dir.path()).expect("canonicalize");
    let store = store_with_one_unresolved_site(&root);
    let id = "src/a.rs::caller::call@1:1";
    store
        .write_callsite_reasons(&[(
            id.to_string(),
            crate::graph_store::callsite_reasons::REASON_NO_RECEIVER_TYPE,
            String::new(),
        )])
        .expect("static reason");
    let index = super::super::sites::build_node_position_index(&store).expect("index");
    let ctx = SiteContext {
        node_index: &index,
        canonical_root: &root,
        twins: &crate::resolver::cfg_verdict::TwinView::default(),
    };
    let mut pass = LspPass::new(2, false);
    let def = lsp_client::DefinitionResult {
        uri: lsp_client::path_to_file_uri(std::path::Path::new("/elsewhere/core/num.rs")),
        start_line: 0,
        start_col: 0,
    };
    pass.record(&store, &site(id), Ok(Some(def)), &ctx);
    pass.record(&store, &site("s2"), Ok(None), &ctx);
    pass.mark_resolved(&store).expect("mark");
    let rows = store
        .execute_query(&format!(
            "MATCH (cs:CallSite {{id: '{id}'}}) RETURN cs.unresolved_reason, cs.unresolved_detail"
        ))
        .expect("query");
    assert_eq!(rows.rows[0], ["external_callee", "lsp_definition"]);
    let out = pass.into_result(0, ServerHealth::not_probed());
    assert_eq!(out.failed_by_reason["external_definition"], 1);
    assert_eq!(out.failed_by_reason["no_definition"], 1);
    assert_eq!(out.failed_by_reason.values().sum::<u64>(), out.failed_count);
}

/// B.6. `skipped` used to be decided by `e.contains("timeout")`, so any
/// server error whose text merely mentioned the word — a symbol named
/// `timeout`, a message quoting one — was moved out of `failed_count` and
/// into `skipped`, hiding a real failure. Classification is now an exact
/// match on the sentinel `lsp_client` raises.
#[test]
fn only_a_real_timeout_counts_as_skipped() {
    let dir = tempfile::Builder::new()
        .prefix("lsp_pass_timeout_classification")
        .tempdir()
        .expect("tempdir");
    let store = GraphStore::open_or_create(&dir.path().join("db")).expect("open");
    store.create_schema().expect("schema");
    let index = HashMap::new();
    let root = dir.path().to_path_buf();
    let ctx = SiteContext {
        node_index: &index,
        canonical_root: &root,
        twins: &crate::resolver::cfg_verdict::TwinView::default(),
    };

    let mut pass = LspPass::new(2, false);
    // Mentions the word, is NOT a timeout: a genuine failure.
    pass.record(
        &store,
        &site("s1"),
        Err("no definition for symbol `timeout`".to_string()),
        &ctx,
    );
    // The real thing.
    pass.record(
        &store,
        &site("s2"),
        Err(format!(
            "{} reading LSP header",
            lsp_client::LSP_TIMEOUT_PREFIX
        )),
        &ctx,
    );

    let out = pass.into_result(0, ServerHealth::not_probed());
    assert_eq!(
        out.failed_count, 1,
        "an error that merely mentions the word must stay a failure"
    );
    assert_eq!(out.skipped_count, 1, "only the sentinel counts as skipped");
}

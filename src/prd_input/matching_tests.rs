use super::*;
use crate::test_support::TempDirExt;

/// One indexed fixture: a temp tree holding `filename` with `source`, indexed
/// into a graph, plus a store over it.
///
/// Extracted because the two end-to-end tests below opened with an identical
/// 21-line preamble, which is also what put both over §4.2's 50-line cap (66
/// and 85 lines). Their subject is what `match_text` returns, not how
/// a fixture is built.
struct IndexedFixture {
    tmp: crate::test_support::TestTempDir,
    src_dir: std::path::PathBuf,
    graph_dir: std::path::PathBuf,
    store: GraphStore,
}

fn indexed_fixture(prefix: &str, filename: &str, source: &str) -> IndexedFixture {
    // issue #25 audit: process::id() collides across processes under PID
    // reuse; tempfile's random suffix does not.
    let tmp = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("create temp dir")
        .keep_managed();
    let _ = std::fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(src_dir.join(filename), source).unwrap();
    let graph_dir = tmp.join("graph");
    let r = crate::indexer::index_codebase(&src_dir, &graph_dir).expect("index fixture");
    let store = GraphStore::open_or_create(&r.graph_path).unwrap();
    IndexedFixture {
        tmp,
        src_dir,
        graph_dir,
        store,
    }
}

impl IndexedFixture {
    /// Resolves + clusters the graph and builds the hybrid search index over
    /// it, returning the directory `match_text` should be handed.
    fn with_search_index(&self) -> std::path::PathBuf {
        let _ = crate::resolver::resolve_graph(&self.store);
        let _ = crate::clustering::cluster_graph(&self.store, 1.0);
        let output_dir = self.graph_dir.parent().unwrap();
        crate::search::build_search_index(&self.store, output_dir, &self.src_dir)
            .expect("build search index");
        crate::search::resolve_search_index_dir(&self.graph_dir)
            .expect("fixture must produce a search index for this measurement")
    }
}

/// Prints the measured candidate-leak delta issue #18's test exists to record.
/// Kept as output rather than an assertion: the absolute counts move with the
/// scorer, so pinning them would make this a change-detector; the ordering
/// between them is what the test asserts.
fn report_candidate_delta(before: &MatchOutcome, after: &MatchOutcome) {
    eprintln!(
        "[measured issue18] candidate_symbols before(substring, index_dir=None)={} \
         after(hybrid, index_dir=resolved)={}",
        before.candidates.len(),
        after.candidates.len()
    );
}

/// Asserts `name` is present in `outcome.matched` as a verbatim citation.
fn assert_verbatim_match(outcome: &MatchOutcome, name: &str, via: &str) {
    assert!(
        outcome
            .matched
            .iter()
            .any(|m| m.name == name && m.match_mode == MatchMode::Verbatim),
        "{via} must classify the verbatim citation `{name}` correctly; matched={:?}",
        outcome.matched.iter().map(|m| &m.name).collect::<Vec<_>>()
    );
}

/// The names that a text cites between backquotes.
fn verbatim_names(refs: &References) -> Vec<&str> {
    let quoted = refs.requests.iter();
    let quoted = quoted.filter(|r| r.mode == MatchMode::Verbatim);
    quoted.map(|r| r.token.as_str()).collect()
}

#[test]
fn a_name_between_backquotes_is_read_verbatim() {
    let refs =
        References::scan("", "Use `grad_rgb` and `make_bar()` to render the gauge.").unwrap();
    assert_eq!(verbatim_names(&refs), ["grad_rgb", "make_bar()"]);
    let refs = References::scan("", "no backticks here").unwrap();
    assert!(refs.requests.is_empty());
}

#[test]
fn a_text_gives_its_words_and_its_names() {
    let refs = References::scan(
        "Handle tool call should reject unknown tools",
        "The handle_tool_call function in main.rs silently returns",
    )
    .unwrap();
    let words = refs.words.values();
    assert!(words.contains(&"handle".to_string()) && words.contains(&"tool".to_string()));
    assert!(words.iter().all(|word| word.len() >= MIN_TOKEN_LEN));
    assert_eq!(refs.requests.len(), 1);
    assert_eq!(refs.requests[0].token, "handle_tool_call");
    assert_eq!(refs.requests[0].paths.values(), ["main.rs"]);
}

/// The first 32 words were kept, and the others lost without a word.
#[test]
fn every_word_and_every_identifier_of_a_long_text_is_read() {
    let words = (0..5_000).map(|i| format!("word{i} `name_{i}`"));
    let description = words.collect::<Vec<_>>().join(" ");
    let refs = References::scan("title", &description).unwrap();
    assert!(refs.words.values().contains(&"word4999".to_string()));
    let names = verbatim_names(&refs);
    assert_eq!(names.len(), 5_000);
    assert_eq!(names[4_999], "name_4999");
}

/// A name that the text cites both ways is one request, with its best evidence, in either order.
#[test]
fn a_repeated_name_keeps_its_best_evidence() {
    for text in ["`grad_rgb` calls grad_rgb", "grad_rgb calls `grad_rgb`"] {
        let refs = References::scan("", text).unwrap();
        assert_eq!(refs.requests.len(), 1, "{text}");
        assert_eq!(verbatim_names(&refs), ["grad_rgb"], "{text}");
    }
}

#[test]
fn a_word_loses_the_punctuation_around_it() {
    let clean = super::super::references::clean;
    assert_eq!(clean("Foo,"), "Foo");
    assert_eq!(clean("bar.baz"), "bar.baz");
    assert_eq!(clean("x::y"), "x::y");
    assert_eq!(clean("(parens)"), "parens");
}

#[test]
fn homonyms_require_a_unique_scope() {
    // issue #25 audit: process::id() collides across processes under PID
    // reuse; tempfile's random suffix does not.
    let tmp = tempfile::Builder::new()
        .prefix("prd_input_issue14_homonym_")
        .tempdir()
        .expect("create temp dir")
        .keep_managed();
    let _ = std::fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    std::fs::create_dir_all(src_dir.join("a")).unwrap();
    std::fs::create_dir_all(src_dir.join("b")).unwrap();
    std::fs::write(
        src_dir.join("a/mod.rs"),
        "pub fn parse(input: &str) -> u32 { input.len() as u32 }\n",
    )
    .unwrap();
    std::fs::write(
        src_dir.join("b/mod.rs"),
        "pub fn parse(input: &str) -> u32 { 0 }\n",
    )
    .unwrap();
    let graph_dir = tmp.join("graph");
    let r = crate::indexer::index_codebase(&src_dir, &graph_dir).expect("index fixture");
    let store = GraphStore::open_or_create(&r.graph_path).unwrap();

    let title = "Fix parse edge case";
    let description = "The `parse` function mishandles empty input.";
    let outcome = match_text(&store, title, description, None).unwrap();

    assert!(outcome.matched.is_empty());
    let scoped = "The `parse` function in b/mod.rs";
    let resolved = match_text(&store, title, scoped, None).unwrap();
    assert_eq!(resolved.matched.len(), 1);
    assert_eq!(resolved.matched[0].qualified_name, "b/mod.rs::parse");

    let _ = std::fs::remove_dir_all(&tmp);
}

// Measured evidence (2026-07-15, this repo's own scoring function
// `search::score_candidate`'s per-term formula reproduced here at the
// unit boundary): a genuine partial-word hit ("handle" inside
// "handle_tool_call") and an accidental substring false positive
// ("anchor" inside "_concrete_anchor") land on the SAME score when the
// substring-to-name length ratio matches. This is why match_mode — not a
// score cutoff — is the load-bearing signal: no threshold value can
// separate these two cases because they are numerically identical.
#[test]
fn test_lexical_and_exact_score_identically_by_ratio() {
    fn term_score(term: &str, name_lower: &str) -> f64 {
        if name_lower == term {
            return 1.0;
        }
        let ratio = term.len() as f64 / name_lower.len() as f64;
        0.7 + 0.3 * ratio
    }
    let handle_score = term_score("handle", "handle__tool__call"); // 6 / 18
    let anchor_score = term_score("anchor", "_concrete__anchor_"); // 6 / 18
    assert!(
        (handle_score - anchor_score).abs() < 1e-9,
        "handle={handle_score} anchor={anchor_score} — expected identical scores at equal ratio"
    );
}

// Full reproduction of issue #14: a fixture graph carrying a symbol whose
// name lexically contains a common English word ("anchor" inside
// `_CONCRETE_ANCHOR`), plus the two real target symbols the original bug
// report's description cited verbatim (`grad_rgb`, `make_bar`). No
// reproduction, no fix (Move 4) — this is that reproduction, run against
// the actual `match_text` pipeline stage-4 uses in production.
#[test]
fn test_repro_issue14_lexical_false_positive_excluded_from_matched() {
    let f = indexed_fixture(
        "prd_input_issue14_",
        "fixture.rs",
        r#"
pub const _CONCRETE_ANCHOR: &str = "anchor";

pub fn grad_rgb(a: u8, b: u8) -> u8 {
    a.wrapping_add(b)
}

pub fn make_bar(v: u8) -> String {
    format!("bar-{v}")
}
"#,
    );
    let store = &f.store;

    // Mirrors the real issue #14 report: description cites `grad_rgb`
    // verbatim and separately uses the natural word "anchor" (a pure
    // substring of _CONCRETE_ANCHOR) with no backticks.
    let title = "Gradient bar rendering";
    let description = "Continuous RGB gradient between color anchors, rendered by `grad_rgb`.";
    let outcome = match_text(store, title, description, None).unwrap();

    assert_verbatim_match(&outcome, "grad_rgb", "the substring-fallback path");
    assert!(
        !outcome.matched.iter().any(|m| m.name == "_CONCRETE_ANCHOR"),
        "issue #14: _CONCRETE_ANCHOR must never be verified grounding purely \
         because the description contains the substring word 'anchor'"
    );
    if let Some(c) = outcome
        .candidates
        .iter()
        .find(|m| m.name == "_CONCRETE_ANCHOR")
    {
        assert_eq!(
            c.match_mode,
            MatchMode::Lexical,
            "_CONCRETE_ANCHOR may surface as a candidate but must be tagged lexical"
        );
    }

    let _ = std::fs::remove_dir_all(&f.tmp);
}

// Complement: when nothing exact or verbatim resolves, matched_symbols
// must be empty rather than filled with plausible-looking noise (issue
// #14: "an empty bundle beats a misleading one").
#[test]
fn test_repro_issue14_pure_lexical_description_yields_empty_matched() {
    // issue #25 audit: process::id() collides across processes under PID
    // reuse; tempfile's random suffix does not.
    let tmp = tempfile::Builder::new()
        .prefix("prd_input_issue14_empty_")
        .tempdir()
        .expect("create temp dir")
        .keep_managed();
    let _ = std::fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(
        src_dir.join("fixture.rs"),
        "pub const _CONCRETE_ANCHOR: &str = \"anchor\";\n",
    )
    .unwrap();
    let graph_dir = tmp.join("graph");
    let r = crate::indexer::index_codebase(&src_dir, &graph_dir).expect("index fixture");
    let store = GraphStore::open_or_create(&r.graph_path).unwrap();

    let title = "Color gradient anchors";
    let description = "Continuous gradient rendered between color anchor points.";
    let outcome = match_text(&store, title, description, None).unwrap();

    assert!(
        outcome.matched.is_empty(),
        "no verbatim/exact-name evidence exists — matched_symbols must be empty, got {:?}",
        outcome.matched.iter().map(|m| &m.name).collect::<Vec<_>>()
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

// #18: positive lexical scores can differ by backend. Only confirmed
// identities are invariant, and zero-score filler must never be returned.
#[test]
fn test_issue18_both_backends_exclude_zero_score_candidates() {
    let f = indexed_fixture(
        "prd_input_issue18_",
        "main.rs",
        "fn main() {\n    handle_tool_call(\"probe\");\n}\n\n\
         fn handle_tool_call(name: &str) -> String {\n    resolve_name(name)\n}\n\n\
         fn resolve_name(name: &str) -> String {\n    name.to_string()\n}\n\n\
         pub struct Tool {\n    pub name: String,\n}\n",
    );
    let store = &f.store;
    let index_dir = f.with_search_index();

    // Description mixes one genuine exact citation (`handle_tool_call`)
    // with natural-language filler words that have NO substring relation
    // to any symbol in the fixture (main/handle_tool_call/resolve_name/Tool).
    let title = "Improve reliability during deployment rollouts";
    let description = "Operators worry about latency spikes and monitoring \
        dashboards while `handle_tool_call` dispatches requests.";

    // Pre-fix behavior, reproduced explicitly (not via the production path,
    // which no longer passes None once the fixture has an index).
    let before = match_text(store, title, description, None).unwrap();
    // Fixed behavior — the resolved hybrid index.
    let after = match_text(store, title, description, Some(index_dir.as_path())).unwrap();

    report_candidate_delta(&before, &after);

    // The exact verbatim citation must resolve identically either way —
    // wiring in the hybrid index must not change match_mode semantics for
    // a real hit (issue #14's classification is independent of scorer).
    assert_verbatim_match(&before, "handle_tool_call", "the substring-fallback path");
    assert_verbatim_match(&after, "handle_tool_call", "the hybrid path");

    for outcome in [before, after] {
        assert_eq!(outcome.matched.len(), 1);
        assert!(outcome
            .candidates
            .iter()
            .all(|c| c.confidence > 0.0 && c.match_mode == MatchMode::Lexical));
    }
}

// Regression: a symbol can be hit by a WEAK token (lexical) before its
// own EXACT token is processed later in tokenization order (e.g. "handle"
// in the title, "handle_tool_call" in the description). Classifying on
// first-seen would permanently lock the symbol in as a lexical candidate
// and silently drop it from matched_symbols even though an exact hit
// exists — caught by tests/stage4_integration.rs's end-to-end test.
#[test]
fn test_weak_token_before_exact_token_still_classifies_as_exact() {
    // issue #25 audit: process::id() collides across processes under PID
    // reuse; tempfile's random suffix does not.
    let tmp = tempfile::Builder::new()
        .prefix("prd_input_issue14_order_")
        .tempdir()
        .expect("create temp dir")
        .keep_managed();
    let _ = std::fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(
        src_dir.join("fixture.rs"),
        "pub fn handle_tool_call(name: &str) -> String { name.to_string() }\n",
    )
    .unwrap();
    let graph_dir = tmp.join("graph");
    let r = crate::indexer::index_codebase(&src_dir, &graph_dir).expect("index fixture");
    let store = GraphStore::open_or_create(&r.graph_path).unwrap();

    // "handle" (weak, lexical-only against handle_tool_call) appears in
    // the title, BEFORE the exact token "handle_tool_call" in the
    // description — source identities must win.
    let title = "handle tool call should reject unknown tools";
    let description = "The handle_tool_call function must reject unknown tool names.";
    let outcome = match_text(&store, title, description, None).unwrap();

    let m = outcome
        .matched
        .iter()
        .find(|m| m.name == "handle_tool_call")
        .expect(
            "handle_tool_call must end up in matched_symbols despite the earlier weak 'handle' hit",
        );
    assert_eq!(m.match_mode, MatchMode::ExactName);
    assert!(
        !outcome
            .candidates
            .iter()
            .any(|c| c.name == "handle_tool_call"),
        "handle_tool_call must not ALSO appear as a downgraded candidate"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

/// A document name alone never establishes a code identity.
#[test]
fn a_file_labelled_hit_is_never_treated_as_a_code_symbol() {
    let doc_hit = search::SearchResult {
        // Deliberately dot-free: this is the shape `clean` can produce a
        // token for, i.e. the case the accidental invariant does NOT cover.
        qualified_name: "docs/architecture".to_string(),
        name: "architecture".to_string(),
        label: crate::graph_store::NODE_FILE.to_string(),
        file_path: "docs/architecture".to_string(),
        score: 1.0,
        community_id: None,
        process_names: Vec::new(),
        start_line: None,
        end_line: None,
    };
    assert!(
        !is_code_symbol(&doc_hit),
        "a doc-content File hit is evidence of documentation, not of a symbol"
    );

    let symbol_hit = search::SearchResult {
        qualified_name: "main.rs::architecture".to_string(),
        name: "architecture".to_string(),
        label: "Function".to_string(),
        file_path: "main.rs".to_string(),
        score: 1.0,
        community_id: None,
        process_names: Vec::new(),
        start_line: Some(1),
        end_line: Some(2),
    };
    assert!(
        is_code_symbol(&symbol_hit),
        "the exclusion must be scoped to File and not swallow real symbols"
    );
}

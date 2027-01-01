use super::*;

/// A Go source large enough that tree-sitter consults the progress
/// callback at least once while parsing it. The callback fires only
/// periodically, so a few-line file completes before it is ever called —
/// which would make both polarity tests below vacuously pass.
fn progress_checked_source() -> String {
    let mut src = String::from("package main\n");
    for i in 0..20000 {
        src.push_str(&format!("func f{i}() int {{ return {i} }}\n"));
    }
    src
}

/// Pins the parse-cancel POLARITY of the progress callback.
///
/// tree-sitter 0.26 changed the callback's return type from `bool` to
/// `ControlFlow<()>`. Nothing exercised the cancel path before, so a
/// reversed mapping would have compiled, passed every existing test, and
/// silently either disabled the per-file parse timeout or cancelled every
/// parse — the kind of defect this repo has already paid for once (a
/// degraded path with no signal).
///
/// A deadline already in the past forces the callback to fire on its first
/// invocation, so the cancel path is reached deterministically instead of
/// waiting out `PARSE_TIMEOUT_MICROS`.
#[test]
fn parse_cancels_when_the_deadline_has_already_passed() {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .expect("set go language");
    let past = Instant::now() - Duration::from_secs(1);
    let result = parse_with_deadline(&mut parser, &progress_checked_source(), past);
    assert!(
        result.is_err(),
        "a deadline in the past must CANCEL the parse; \
         Ok here means ControlFlow::Break no longer cancels"
    );
}

/// The positive control for the test above. Without it, a callback that
/// cancelled unconditionally would also make that test pass — so this pins
/// that `ControlFlow::Continue` really does keep parsing.
#[test]
fn parse_succeeds_when_the_deadline_is_in_the_future() {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .expect("set go language");
    let future = Instant::now() + Duration::from_secs(60);
    // Deliberately the SAME large source as the cancel test: a small file
    // never reaches a progress check, so it would pass even with the
    // polarity inverted. With this source, an inverted mapping returns
    // Break before the deadline and this parse would be cancelled.
    let tree = parse_with_deadline(&mut parser, &progress_checked_source(), future)
        .expect("a future deadline must NOT cancel the parse");
    assert_eq!(tree.root_node().kind(), "source_file");
}

#[test]
fn test_language_from_extension() {
    assert_eq!(Language::from_extension("rs"), Some(Language::Rust));
    assert_eq!(Language::from_extension("py"), Some(Language::Python));
    assert_eq!(Language::from_extension("ts"), Some(Language::TypeScript));
    assert_eq!(Language::from_extension("tsx"), Some(Language::TypeScript));
    assert_eq!(Language::from_extension("java"), Some(Language::Java));
    assert_eq!(Language::from_extension("go"), Some(Language::Go));
    // JS family is parsed with the TypeScript grammar (JS ⊂ TS).
    assert_eq!(Language::from_extension("js"), Some(Language::TypeScript));
    assert_eq!(Language::from_extension("jsx"), Some(Language::TypeScript));
    assert_eq!(Language::from_extension("mjs"), Some(Language::TypeScript));
}

#[test]
fn test_language_from_str() {
    assert_eq!(Language::from_str_opt("rust"), Some(Language::Rust));
    assert_eq!(Language::from_str_opt("python"), Some(Language::Python));
    assert_eq!(
        Language::from_str_opt("typescript"),
        Some(Language::TypeScript)
    );
    assert_eq!(Language::from_str_opt("java"), Some(Language::Java));
    assert_eq!(Language::from_str_opt("go"), Some(Language::Go));
    // "auto" is not a concrete language — detection happens by extension.
    assert_eq!(Language::from_str_opt("auto"), None);
}

#[test]
fn test_qual() {
    assert_eq!(qual("src/main.rs", "foo"), "src/main.rs::foo");
}

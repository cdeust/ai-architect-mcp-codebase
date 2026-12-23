use super::*;
use crate::decisions::doc_claims::Ruling;

fn exactly(number: u64) -> Claimed {
    Claimed {
        at_least: false,
        number,
    }
}

fn at_least(number: u64) -> Claimed {
    Claimed {
        at_least: true,
        number,
    }
}

#[test]
fn expected_counts_parse_exact_and_at_least_only() {
    assert_eq!(parse_expected(" 26 "), Some(exactly(26)));
    assert_eq!(parse_expected(">=8"), Some(at_least(8)));
    assert_eq!(parse_expected(">= 8"), Some(at_least(8)));
    assert_eq!(parse_expected("eight"), None);
    assert_eq!(parse_expected("-1"), None);
    assert_eq!(parse_expected(""), None);
}

#[test]
fn a_scope_is_everything_a_directory_or_one_file() {
    assert_eq!(scope_prefix(""), None);
    assert_eq!(scope_prefix("."), None);
    assert_eq!(scope_prefix("tests/"), Some("tests/".into()));
    assert_eq!(scope_prefix("./src/lib.rs"), Some("src/lib.rs::".into()));
}

fn gate(line: u64, gate: &str) -> FunctionGate {
    FunctionGate {
        line,
        gate: gate.into(),
        cfg_attr: false,
        nested: false,
    }
}

fn exclusion(gates: &[FunctionGate], line: u64, harness: &Harness) -> Option<String> {
    let (answer, detail) = look_at_function(gates, line, harness).expect("a row");
    word_exclusion(answer, detail)
}

#[test]
fn only_the_harness_option_may_gate_a_floor_function() {
    let gates = vec![
        gate(1, ""),
        gate(2, "test"),
        gate(3, "unix"),
        gate(4, "kani"),
    ];
    assert_eq!(exclusion(&gates, 1, &TESTS), None);
    assert_eq!(exclusion(&gates, 2, &TESTS), None);
    assert_eq!(exclusion(&gates, 3, &TESTS), Some("gated(unix)".into()));
    assert_eq!(exclusion(&gates, 4, &TESTS), Some("gated(kani)".into()));
    assert_eq!(exclusion(&gates, 4, &PROOFS), None);
    assert_eq!(
        exclusion(&gates, 9, &TESTS),
        Some("not_at_graph_line".into())
    );
}

#[test]
fn nested_and_cfg_attr_functions_leave_the_floor() {
    let mut nested = gate(1, "");
    nested.nested = true;
    let mut attr = gate(2, "");
    attr.cfg_attr = true;
    let gates = vec![nested, attr];
    assert_eq!(exclusion(&gates, 1, &TESTS), Some("nested_function".into()));
    assert_eq!(exclusion(&gates, 2, &TESTS), Some("cfg_attr".into()));
}

#[test]
fn a_bad_expected_value_is_not_verifiable_with_the_syntax() {
    let o = bad_expected("many");
    assert_eq!(o.verdict, crate::doc_claims::Verdict::NotVerifiable);
    assert!(o.reason.expect("reason").contains(">=N"));
}

#[test]
fn a_variant_count_is_contradicted_only_outside_ungated_to_declared() {
    let ruling = |claimed, gated| {
        let source = Source::Agrees { gated };
        rule_on_variants(claimed, 3, &source).expect("a row").0
    };
    assert_eq!(ruling(exactly(3), 0), Ruling::Supported);
    assert_eq!(ruling(exactly(2), 0), Ruling::Contradicted);
    assert_eq!(ruling(exactly(4), 0), Ruling::Contradicted);
    // One of three under its own cfg: every build has 2 or 3.
    assert_eq!(ruling(exactly(2), 1), Ruling::BuildDependent);
    assert_eq!(ruling(exactly(3), 1), Ruling::BuildDependent);
    assert_eq!(ruling(exactly(1), 1), Ruling::Contradicted);
    assert_eq!(ruling(at_least(2), 1), Ruling::Supported);
    assert_eq!(ruling(at_least(3), 1), Ruling::BuildDependent);
    assert_eq!(ruling(at_least(4), 1), Ruling::Contradicted);
}

#[test]
fn an_enum_of_an_unread_language_can_be_supported_never_contradicted() {
    let rule = |claimed| {
        let source = Source::Unread("ts".into());
        rule_on_variants(claimed, 2, &source).expect("a row")
    };
    assert_eq!(rule(exactly(2)).0, Ruling::Supported);
    assert_eq!(rule(at_least(1)).0, Ruling::Supported);
    for claimed in [exactly(3), exactly(1), at_least(3)] {
        let (ruling, reason) = rule(claimed);
        assert_eq!(ruling, Ruling::Unestablished);
        assert!(reason
            .expect("reason")
            .starts_with("variant_completeness_not_established"));
    }
}

#[test]
fn a_source_that_changed_decides_nothing() {
    for claimed in [exactly(3), exactly(1), at_least(4)] {
        let source = Source::Disagrees("source_changed_since_indexing: no enum".into());
        let (ruling, reason) = rule_on_variants(claimed, 3, &source).expect("a row");
        assert_eq!(ruling, Ruling::SourceDisagrees);
        assert!(reason.expect("reason").starts_with("source_changed"));
    }
}

#[test]
fn a_harness_count_is_contradicted_only_when_the_floor_exceeds_it() {
    let rule = |claimed, declared, floor| {
        let (ruling, reason) = rule_on_count(claimed, declared, floor).expect("a row");
        (ruling, reason.unwrap_or_default())
    };
    let supported = (Ruling::Supported, String::new());
    assert_eq!(rule(exactly(4), 4, 4), supported);
    assert_eq!(rule(at_least(4), 5, 4), supported);
    let (ruling, reason) = rule(exactly(3), 5, 4);
    assert_eq!(ruling, Ruling::Contradicted);
    assert_eq!(
        reason,
        "floor_exceeds_claim: declared 5, compiled floor 4, claimed 3"
    );
    for claimed in [exactly(9), at_least(9)] {
        let (ruling, reason) = rule(claimed, 5, 4);
        assert_eq!(ruling, Ruling::MoreMayExist);
        assert!(reason.starts_with("lower_bound"));
    }
    for claimed in [exactly(5), at_least(5)] {
        let (ruling, reason) = rule(claimed, 5, 4);
        assert_eq!(ruling, Ruling::BuildDependent);
        assert!(reason.starts_with("build_dependent"));
    }
}

#[test]
fn the_source_must_still_hold_the_indexed_enum() {
    let tmp = tempfile::tempdir().expect("tmp");
    std::fs::create_dir_all(tmp.path().join("src")).expect("src");
    std::fs::write(
        tmp.path().join("src/lib.rs"),
        "pub enum E {\n    A,\n    #[cfg(unix)]\n    B,\n}\n",
    )
    .expect("lib");
    let mut files = RepoFiles::new(tmp.path()).expect("root");
    let gated = rust_gated_variants(&mut files, "src/lib.rs::E", 1, 2).expect("shape");
    assert_eq!(gated, (1, "src/lib.rs:1".to_string()));
    let err = |id, line, declared| {
        rust_gated_variants(
            &mut RepoFiles::new(tmp.path()).expect("root"),
            id,
            line,
            declared,
        )
        .unwrap_err()
    };
    assert!(err("src/gone.rs::E", 1, 2).starts_with("source_unreadable"));
    assert!(err("src/lib.rs::E", 3, 2).starts_with("source_changed_since_indexing"));
    assert!(err("src/lib.rs::E", 1, 3).starts_with("graph_and_source_disagree"));
}

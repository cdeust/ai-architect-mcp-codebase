//! Regression coverage for #646 and #14. The expected paths and symbols come from the source fixtures, independently
//! of the retriever. The same contract applies with and without a search index.
use crate::common;
use ai_architect_mcp::{
    graph_store::GraphStore,
    indexer,
    prd_input::{prepare, PrdInputArgs},
    search,
};
use common::TempDirExt;
use serde_json::Value;
use std::{fs, path::Path};

fn packet(dir: &Path, text: &str) -> Value {
    let args = PrdInputArgs {
        run_id: "feature".into(),
        finding_id: None,
        feature_description: Some(text.into()),
        output_dir: dir.join("out"),
        graph_path: dir.join("graph"),
    };
    prepare(&args, "2026-12-21".into()).unwrap().prd_context
}

fn matches(ctx: &Value) -> Vec<&str> {
    ctx["matched_symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["qualified_name"].as_str().unwrap())
        .collect()
}

fn fixture() -> common::TestTempDir {
    let dir = tempfile::tempdir().unwrap().keep_managed();
    let src = dir.join("src");
    fs::create_dir_all(src.join("lib")).unwrap();
    fs::write(
        src.join("lib/entry.ts"),
        "export const PROJECT_ROOT = resolve('a');\nexport function ready() {}",
    )
    .unwrap();
    fs::write(src.join("lib/lookup.ts"),"import { locatePackage } from 'external';\nexport const BASE = dirname(locatePackage(import.meta.url)!);").unwrap();
    fs::write(src.join("noise.ts"),"export function ready() {}\nexport const PROJECT_ROOT = 0;\nexport const BASE = 1;\nexport function from() {}\nexport function module() {}").unwrap();
    fs::write(
        src.join("lib/mixed.ts"),
        concat!(
            "import { locatePackage } from 'external';\n",
            "export const BASE = dirname(locatePackage(import.meta.url)!);\n",
            "export class Other { locatePackage() {} }\n",
        ),
    )
    .unwrap();
    fs::write(
        src.join("lib/several.ts"),
        concat!(
            "import { locatePackage } from 'external';\n",
            "export const A = locatePackage(url);\n",
            "export const B = locatePackage(other);\n",
            "export class Other { locatePackage() {} }\n",
        ),
    )
    .unwrap();
    for n in 0..=ai_architect_mcp::prd_input::matching::MATCHES_PER_TOKEN {
        fs::write(src.join(format!("a{n}.ts")), "export function ready() {}").unwrap();
    }
    indexer::index_codebase(&src, &dir.join("graph")).unwrap();
    dir
}

#[test]
fn long_intent_uses_cited_files_and_real_declarations() {
    let dir = fixture();
    let prefix = (0..1_000).map(|i| format!("word{i} ")).collect::<String>();
    let text=format!("Status: ready\n{prefix}From the module in ./lib/entry.ts fix PROJECT_ROOT. Use locatePackage(import.meta.url) in lib/lookup.ts. PROJECT_ROOT. Add tests/future.ts.");
    for backend in ["substring_fallback", "hybrid"] {
        if backend == "hybrid" {
            let store = GraphStore::open_or_create(&dir.join("graph")).unwrap();
            search::build_search_index(&store, &dir, &dir.join("src")).unwrap();
        }
        let ctx = packet(&dir, &text);
        assert_eq!(ctx["search_backend"], backend);
        assert_eq!(
            matches(&ctx),
            ["lib/entry.ts::PROJECT_ROOT", "lib/lookup.ts::BASE"]
        );
        assert!(ctx["candidate_symbols"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["match_mode"] == "lexical"
                && !matches(&ctx).contains(&s["qualified_name"].as_str().unwrap())));
    }
}

#[test]
fn prose_and_unresolved_references_cannot_claim_impact() {
    let dir = fixture();
    for text in [
        "From the module. Status: ready",
        "From the module (optional) before deployment.",
        "Change PROJECT_ROOT in missing.ts, see noise.ts for examples.",
        "Change PROJECT_ROOT in missing.ts and refer to noise.ts for examples.",
        "Make `ready` faster",
        "See missing.ts for PROJECT_ROOT",
        "Change PROJECT_ROOT in missing.ts. See noise.ts for examples.",
        "Change `module` in missing.ts. See noise.ts for examples.",
        "Use locatePackage(url) in noise.ts. See lib/lookup.ts for examples.",
        "Use locatePackage(import.meta.url) in lib/mixed.ts.",
        "Use locatePackage(url) in lib/several.ts.",
        "Use `project_root` in lib/entry.ts",
        "Add tests/future.ts and use unknownLibrary(url)",
    ] {
        let ctx = packet(&dir, text);
        assert!(matches(&ctx).is_empty(), "{text}: {:?}", matches(&ctx));
        for key in ["impacted_communities", "impacted_processes"] {
            assert_eq!(ctx[key], serde_json::json!([]));
        }
    }
    for text in [
        "Fix `ready` in lib/entry.ts",
        "Change ./lib/entry.ts::ready()",
        "Use ready(arg) in lib/entry.ts.",
        "Use ready( arg ) in lib/entry.ts.",
        "Use `ready` (arg) in lib/entry.ts.",
    ] {
        assert_eq!(
            matches(&packet(&dir, text)),
            ["lib/entry.ts::ready"],
            "{text}"
        );
    }
}

fn unresolved(ctx: &Value) -> Vec<(&str, &str)> {
    ctx["unresolved_references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| {
            (
                u["reference"].as_str().unwrap(),
                u["reason"].as_str().unwrap(),
            )
        })
        .collect()
}

/// An empty list of matches must say which reference proves nothing, and why.
#[test]
fn each_reference_that_proves_nothing_is_named_with_its_reason() {
    let dir = fixture();
    for (text, expected) in [
        ("Make it faster", vec![]),
        ("Fix `ready` in lib/entry.ts", vec![]),
        (
            "Make `ready` faster",
            vec![("ready", "several_declarations")],
        ),
        (
            "Use `project_root` in lib/entry.ts",
            vec![("project_root", "no_declaration")],
        ),
        (
            "Use locatePackage(url) in lib/several.ts.",
            vec![("locatePackage()", "several_declarations")],
        ),
        (
            "Add tests/future.ts and use unknownLibrary(url)",
            vec![
                ("tests/future.ts", "no_path"),
                ("unknownLibrary()", "no_declaration"),
            ],
        ),
        (
            "Change PROJECT_ROOT, see lib/entry.ts and noise.ts",
            vec![("PROJECT_ROOT", "several_files")],
        ),
        (
            "Load it with @scope/package and process.execArgv",
            vec![
                ("@scope/package", "not_a_name"),
                ("process.execArgv", "not_a_name"),
            ],
        ),
    ] {
        let ctx = packet(&dir, text);
        assert_eq!(unresolved(&ctx), expected, "{text}");
        let files = ["lib/entry.ts", "lib/several.ts", "noise.ts"];
        let cited: Vec<_> = files.into_iter().filter(|f| text.contains(f)).collect();
        assert_eq!(ctx["matched_paths"], serde_json::json!(cited), "{text}");
    }
}

/// A file name alone, a directory and an expression beside the path: each used to lose the declaration.
#[test]
fn a_name_resolves_in_the_file_or_directory_the_text_means() {
    let dir = fixture();
    for (text, paths) in [
        ("Fix `ready` in entry.ts", ["lib/entry.ts"]),
        ("Fix `ready` in lib/", ["lib/"]),
        ("Fix `ready` in ./lib/.", ["lib/"]),
        (
            "Fix `ready` in lib/entry.ts with process.execArgv",
            ["lib/entry.ts"],
        ),
        ("Fix `ready` in lib/entry.ts, no .test.ts", ["lib/entry.ts"]),
        (
            "Fix `ready` of @scope/package in lib/entry.ts",
            ["lib/entry.ts"],
        ),
    ] {
        let ctx = packet(&dir, text);
        assert_eq!(ctx["matched_paths"], serde_json::json!(paths), "{text}");
        assert_eq!(matches(&ctx), ["lib/entry.ts::ready"], "{text}");
    }
    // A plain word is no directory, and two files of one name leave the choice to the author.
    assert!(matches(&packet(&dir, "Fix `ready` in lib")).is_empty());
}

/// More references than any bound this tool ever had (32, then 256).
const MANY: usize = 1_000;

/// `count` functions named `step_{i}` in one file, indexed.
fn steps(count: usize) -> common::TestTempDir {
    let dir = tempfile::tempdir().unwrap().keep_managed();
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let code = (0..count)
        .map(|i| format!("export function step_{i}() {{}}\n"))
        .collect::<String>();
    fs::write(src.join("steps.ts"), code).unwrap();
    indexer::index_codebase(&src, &dir.join("graph")).unwrap();
    dir
}

/// A text of more than 256 references resolved none of them, and one of more than 32 left the others out.
#[test]
fn a_thousand_references_each_get_their_answer() {
    let dir = steps(MANY);
    let present = (0..MANY)
        .map(|i| format!("`step_{i}` "))
        .collect::<String>();
    let absent = (0..MANY)
        .map(|i| format!("`gone_{i}` "))
        .collect::<String>();
    let ctx = packet(&dir, &format!("{present}{absent}"));
    let expected: Vec<String> = (0..MANY).map(|i| format!("steps.ts::step_{i}")).collect();
    assert_eq!(matches(&ctx), expected);
    let gone: Vec<String> = (0..MANY).map(|i| format!("gone_{i}")).collect();
    let answers = |why| gone.iter().map(move |name| (name.as_str(), why));
    assert!(unresolved(&ctx).into_iter().eq(answers("no_declaration")));

    let paths: Vec<String> = (0..MANY).map(|i| format!("x{i}.ts")).collect();
    let ctx = packet(&dir, &format!("See {}", paths.join(" ")));
    let answers = paths.iter().map(|path| (path.as_str(), "no_path"));
    assert!(unresolved(&ctx).into_iter().eq(answers));
}

#[test]
fn references_past_a_thousand_absent_ones_still_resolve() {
    let dir = fixture();
    let absent = (0..MANY)
        .map(|i| format!("`gone_{i}` "))
        .collect::<String>();
    let ctx = packet(&dir, &format!("{absent}. Fix `ready` in lib/entry.ts."));
    assert_eq!(matches(&ctx), ["lib/entry.ts::ready"]);
    assert_eq!(unresolved(&ctx).len(), MANY);
    assert!(unresolved(&ctx).iter().all(|(_, r)| *r == "no_declaration"));
}

/// The candidates are the best three of a term. The others are counted, not lost.
#[test]
fn a_term_says_how_many_symbols_match_it() {
    let dir = steps(MANY);
    for backend in ["substring_fallback", "hybrid"] {
        if backend == "hybrid" {
            let store = GraphStore::open_or_create(&dir.join("graph")).unwrap();
            search::build_search_index(&store, &dir, &dir.join("src")).unwrap();
        }
        let ctx = packet(&dir, "Make every step faster");
        assert_eq!(ctx["search_backend"], backend);
        let terms = ctx["candidate_terms"].as_array().unwrap();
        let step = terms.iter().find(|t| t["term"] == "step").unwrap();
        assert_eq!(step["listed"], 3, "{backend}");
        assert_eq!(step["total"], MANY, "{backend}");
    }
}

#[test]
fn many_paths_cannot_detach_an_identifier_from_its_file() {
    let dir = fixture();
    let paths = (0..MANY).map(|i| format!("x{i}.ts ")).collect::<String>();
    assert!(matches(&packet(&dir, &format!("`module` in missing.ts. {paths}"))).is_empty());
    assert_eq!(
        matches(&packet(&dir, "Fix `module` for v1.2")),
        ["noise.ts::module"]
    );
}

/// Eight times the references cost less than sixteen times the time: a cost by pairs would take 64 times more.
#[test]
fn the_cost_of_the_references_is_not_quadratic() {
    let dir = steps(MANY);
    let time = |n: usize| {
        let text = (0..n)
            .map(|i| format!("`step_{i}` `gone_{i}` y{i}.ts "))
            .collect::<String>();
        let runs = (0..3).map(|_| {
            let start = std::time::Instant::now();
            packet(&dir, &text);
            start.elapsed()
        });
        runs.min().unwrap()
    };
    let (few, many) = (time(MANY / 2), time(MANY * 4));
    assert!(many < few * 16, "{few:?} then {many:?}");
}

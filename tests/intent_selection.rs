//! Regression coverage for #646 and #14. The expected paths and symbols come from the source fixtures, independently
//! of the retriever. The same contract applies with and without a search index.
mod common;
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
    let prefix = (0..=ai_architect_mcp::prd_input::matching::MAX_TOKENS)
        .map(|i| format!("word{i} "))
        .collect::<String>();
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

#[test]
fn overflow_cannot_detach_an_identifier_from_its_file() {
    use ai_architect_mcp::prd_input::matching::MAX_TOKENS;
    let dir = fixture();
    let paths = (0..MAX_TOKENS)
        .map(|i| format!("x{i}.ts "))
        .collect::<String>();
    assert!(matches(&packet(&dir, &format!("`module` in missing.ts. {paths}"))).is_empty());
    assert_eq!(
        matches(&packet(&dir, "Fix `module` for v1.2")),
        ["noise.ts::module"]
    );
}

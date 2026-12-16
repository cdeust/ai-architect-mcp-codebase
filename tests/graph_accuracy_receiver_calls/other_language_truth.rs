use crate::common::TempDirExt;
use crate::graph_accuracy_calls_scoring::collect_per_site_calls;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::collections::BTreeSet;

fn deordinal(name: &str) -> &str {
    name.rsplit_once('#')
        .filter(|(_, suffix)| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(core, _)| core)
}

fn assert_truth(files: &[(&str, &str)], expected: (&str, u64, &str), unbound: (&str, u64, &str)) {
    let tmp = tempfile::tempdir().expect("create fixture").keep_managed();
    let source = tmp.join("source");
    for (name, body) in files {
        let path = source.join(name);
        std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("create parent");
        std::fs::write(path, body).expect("write fixture");
    }
    let graph = tmp.join("graph");
    indexer::index_codebase(&source, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open graph");
    resolver::resolve_graph(&store).expect("resolve");

    let observed = collect_per_site_calls(&store);
    let actual: BTreeSet<_> = observed
        .iter()
        .map(|(from, line, to)| (deordinal(from), *line, deordinal(to)))
        .collect();
    assert_eq!(actual, BTreeSet::from([expected]), "exact call targets");
    assert_eq!(observed.len(), 1, "no additional target at a resolved site");

    let (caller, line, selector) = unbound;
    let syntax = store
        .execute_query("MATCH (cs:CallSite) RETURN cs.id, cs.callee_name")
        .expect("query syntax sites");
    let count = syntax
        .rows
        .iter()
        .filter(|row| {
            row[0].rsplit_once("::call@").is_some_and(|(owner, at)| {
                deordinal(owner) == caller
                    && at.split(':').next().and_then(|n| n.parse().ok()) == Some(line)
                    && row[1].ends_with(selector)
            })
        })
        .count();
    assert_eq!(count, 1, "unresolved case must still have a syntax site");
}

#[test]
fn kotlin_explicit_import_truth() {
    // The chosen package competes with a same-name function in another package.
    assert_truth(&[
        ("pricing/live/Active.kt", "package pricing.live\nfun tariff(): Int = 1\n"),
        ("pricing/legacy/Legacy.kt", "package pricing.legacy\nfun tariff(): Int = 2\n"),
        ("checkout/View.kt", "package checkout\nimport pricing.live.tariff\nfun render(): Int = tariff()\nfun enrich(): Int = unindexedTariff()\n"),
    ], ("checkout/View.kt::render", 3, "pricing/live/Active.kt::tariff"), ("checkout/View.kt::enrich", 4, "unindexedTariff"));
}

#[test]
fn swift_cross_file_function_truth() {
    assert_truth(&[
        ("Pricing.swift", "func digits() -> Int { return 7 }\n"),
        ("Display.swift", "func render() -> Int { return digits() }\nfunc enrich() -> Int { return unindexedDigits() }\n"),
    ], ("Display.swift::render", 1, "Pricing.swift::digits"), ("Display.swift::enrich", 2, "unindexedDigits"));
}

#[test]
fn go_same_package_function_truth() {
    assert_truth(&[
        ("pricing.go", "package checkout\nfunc digits() int { return 7 }\n"),
        ("display.go", "package checkout\nfunc Render() int { return digits() }\nfunc Enrich() int { return unindexedDigits() }\n"),
    ], ("display.go::Render", 2, "pricing.go::digits"), ("display.go::Enrich", 3, "unindexedDigits"));
}

#[test]
fn ruby_shallow_function_truth() {
    assert_truth(
        &[
            ("pricing.rb", "def digits()\n  7\nend\n"),
            (
                "display.rb",
                "def render()\n  digits()\nend\ndef enrich()\n  unindexed_digits()\nend\n",
            ),
        ],
        ("display.rb::render", 2, "pricing.rb::digits"),
        ("display.rb::enrich", 5, "unindexed_digits"),
    );
}

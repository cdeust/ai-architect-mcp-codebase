use crate::common::TempDirExt;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::collections::BTreeSet;

fn truth(files: &[(&str, &str)], expected: &[(&str, u64, &str)], unbound: (&str, u64, &str)) {
    let tmp = tempfile::tempdir().expect("create fixture").keep_managed();
    let source = tmp.join("source");
    for (path, body) in files {
        let path = source.join(path);
        std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("create parent");
        std::fs::write(path, body).expect("write fixture");
    }
    let graph = tmp.join("graph");
    indexer::index_codebase(&source, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open graph");
    resolver::resolve_graph(&store).expect("resolve");

    // Compare each source line and full target, not owner/selector counts.
    // The shared collector includes ordinary methods, functions and stdlib.
    let sites = crate::graph_accuracy_calls_scoring::collect_per_site_calls(&store);
    let actual: BTreeSet<_> = sites
        .iter()
        .map(|(caller, line, target)| (without_ordinal(caller), *line, without_ordinal(target)))
        .collect();
    let (caller, line, callee) = unbound;
    let sites_at_negative = store
        .execute_query("MATCH (cs:CallSite) RETURN cs.id, cs.callee_name")
        .expect("query syntax sites")
        .rows
        .iter()
        .filter(|row| {
            row[0].rsplit_once("::call@").is_some_and(|(owner, at)| {
                without_ordinal(owner) == caller
                    && at.split(':').next().and_then(|n| n.parse().ok()) == Some(line)
                    && row[1].ends_with(callee)
            })
        })
        .count();
    assert_eq!(sites_at_negative, 1, "negative control must remain indexed");
    let expected: BTreeSet<_> = expected.iter().copied().collect();
    let missing: Vec<_> = expected.difference(&actual).collect();
    let spurious: Vec<_> = actual.difference(&expected).collect();
    assert!(
        missing.is_empty() && spurious.is_empty() && sites.len() == expected.len(),
        "missing={missing:?}; spurious={spurious:?}; {} observed edges",
        sites.len()
    );
}

fn without_ordinal(name: &str) -> &str {
    name.rsplit_once('#')
        .filter(|(_, suffix)| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(core, _)| core)
}

#[test]
fn rust_local_receiver_truth() {
    // Constructor region and out-of-scope homonym adapted from
    // tests/constructed_receiver_355.rs. Check the entire fixture edge set.
    truth(&[
        ("src/lib.rs", "mod other;\npub struct Tier(pub u8);\nimpl Tier { pub fn get(&self) -> u8 { self.0 } }\npub struct Solo(pub u8);\npub fn known() -> u8 { let t = Tier(1); t.get() }\npub fn unknown() -> u8 { Solo(1).get() }\n"),
        ("src/other.rs", "pub struct Solo(pub u8);\nimpl Solo { pub fn get(&self) -> u8 { self.0 } }\n"),
    ], &[("src/lib.rs::known", 5, "src/lib.rs::Tier::get")], ("src/lib.rs::unknown", 6, "get"));
}

#[test]
fn c_cross_file_definition_truth() {
    // The declaration-only negative and cross-file target follow issue #400.
    truth(
        &[
            ("api.h", "int ready(int n);\nint only_declared(void);\n"),
            (
                "api.c",
                "#include \"api.h\"\nint ready(int n) { return n; }\n",
            ),
            (
                "caller.c",
                "#include \"api.h\"\nint task(void) { only_declared(); return ready(4); }\n",
            ),
        ],
        &[("caller.c::task", 2, "api.c::ready")],
        ("caller.c::task", 2, "only_declared"),
    );
}

#[test]
fn cpp_typed_receiver_truth() {
    // Same-name methods, declared receiver types, and unknown auto receiver
    // follow the cases in tests/cpp_member_calls_406.rs.
    truth(&[
        ("dispatch.hpp", "namespace freight {\nclass Van { public: bool empty() const { return false; } };\nclass Bike { public:\n  bool empty() const { return true; }\n  bool known(Van* van, Bike& bike) { return van->empty()\n      && bike.empty(); }\n  bool unknown(int k) { auto item = &slots[k]; return item->empty(); }\n  int slots[4];\n};\n}\n"),
    ], &[
        ("dispatch.hpp::freight::Bike::known", 6, "dispatch.hpp::freight::Bike::empty"),
        ("dispatch.hpp::freight::Bike::known", 5, "dispatch.hpp::freight::Van::empty"),
    ], ("dispatch.hpp::freight::Bike::unknown", 7, "empty"));
}

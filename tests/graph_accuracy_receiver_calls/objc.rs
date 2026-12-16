use crate::common::TempDirExt;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};

#[test]
fn objective_c_ordinary_receiver_truth() {
    let tmp = tempfile::tempdir().expect("fixture tempdir").keep_managed();
    let source = tmp.join("source");
    std::fs::create_dir(&source).expect("create source");
    std::fs::write(
        source.join("delivery.m"),
        include_str!("../fixtures/graph_accuracy/objc/delivery.m"),
    )
    .expect("copy fixture");
    let graph = tmp.join("graph");
    indexer::index_codebase(&source, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("graph");
    resolver::resolve_graph(&store).expect("resolve");
    let mut actual = std::collections::BTreeSet::new();
    for kind in [
        "Calls_Function_Function",
        "Calls_Function_Method",
        "Calls_Method_Method",
    ] {
        let q = format!("MATCH (a)-[:{kind}]->(b) RETURN a.qualified_name, b.qualified_name, to_string(b.start_line)");
        let rows = store.execute_query(&q).expect("query").rows;
        let without_seq = |name: &str| {
            name.rsplit_once('#')
                .expect("C-family ordinal")
                .0
                .to_owned()
        };
        actual.extend(rows.iter().map(|row| {
            let from = without_seq(&row[0]);
            let mut to = without_seq(&row[1]);
            if matches!(
                to.as_str(),
                "delivery.m::Depot::load"
                    | "delivery.m::Base::inheritedValue"
                    | "delivery.m::Base::sharedValue"
            ) {
                to = format!("{to}@{}", row[2]);
            }
            (from, to)
        }));
    }
    let expected = std::collections::BTreeSet::from([
        (
            "delivery.m::Child::readInherited".to_owned(),
            "delivery.m::Base::inheritedValue@34".to_owned(),
        ),
        (
            "delivery.m::Child::readShared".to_owned(),
            "delivery.m::Base::sharedValue@35".to_owned(),
        ),
        (
            "delivery.m::Depot::classDeliver".to_owned(),
            "delivery.m::Depot::load@17".to_owned(),
        ),
        (
            "delivery.m::Depot::instanceDeliver".to_owned(),
            "delivery.m::Depot::load@18".to_owned(),
        ),
        (
            "delivery.m::inventory".to_owned(),
            "delivery.m::baseUnits".to_owned(),
        ),
        (
            "delivery.m::Van::deliver".to_owned(),
            "delivery.m::Van::load".to_owned(),
        ),
        (
            "delivery.m::Van::deliverTo:".to_owned(),
            "delivery.m::Van::route:".to_owned(),
        ),
    ]);
    let missing: Vec<_> = expected.difference(&actual).collect();
    let spurious: Vec<_> = actual.difference(&expected).collect();
    eprintln!(
        "Objective-C: {}/{} justified; {} spurious",
        expected.len() - missing.len(),
        expected.len(),
        spurious.len()
    );
    assert!(
        missing.is_empty() && spurious.is_empty(),
        "missing={missing:?}; spurious={spurious:?}"
    );
}

//! Every entry of a verification report can be read, however many there are (ADR-0061).

use super::*;

/// The report repeats the names it was asked about: thousands of them alone were longer than a response.
#[test]
fn the_pages_of_the_security_gates_hold_every_name_and_none_is_longer_than_a_response() {
    let (_guard, graph) = build_fixture("gates_pages");
    let names: Vec<String> = (0..3_000)
        .map(|i| format!("src/absent/module.rs::name_{i:05}"))
        .collect();
    let (mut seen, mut offset) = (Vec::new(), Some(0));
    while let Some(at) = offset {
        let page = run_check_security_gates(
            &json!({ "graph_path": graph, "changed_symbols": names, "offset": at }),
        );
        assert_eq!(page["status"], "ok");
        assert!(page.to_string().len() <= response_budget::MAX_RESPONSE_CHARS);
        let part = page["report"]["changed_symbols"].as_array().unwrap();
        seen.extend(part.iter().map(|name| name.as_str().unwrap().to_string()));
        offset = page["next_offset"].as_u64();
    }
    assert_eq!(seen, names);
}

use super::*;
use crate::response_budget::MAX_RESPONSE_CHARS;

fn context(matched: usize, callers: usize) -> Value {
    let symbol = |i: usize| {
        json!({
            "qualified_name": format!("src/a.ts::s{i}"),
            "calls": [], "uses": [], "processes": [],
            "called_by": (0..callers).map(|c| format!("caller_{c}")).collect::<Vec<_>>(),
        })
    };
    json!({
        "finding_summary": "a text",
        "matched_symbols": (0..matched).map(symbol).collect::<Vec<_>>(),
        "matched_paths": ["src/a.ts"],
        "candidate_symbols": [],
    })
}

/// Before the pages, an answer over the limit of the host was refused whole.
#[test]
fn the_pages_of_a_large_bundle_hold_each_entry_once_and_each_fits_an_answer() {
    let context = context(4_000, 3);
    let (mut offset, mut names, mut paths, mut pages) = (0, Vec::new(), 0, 0);
    loop {
        let page = page(&context, offset).unwrap();
        assert!(page.prd_context.to_string().len() <= MAX_RESPONSE_CHARS);
        assert_eq!(page.total_count, 4_001);
        let symbols = page.prd_context["matched_symbols"].as_array().unwrap();
        names.extend(symbols.iter().map(|s| s["qualified_name"].to_string()));
        paths += page.prd_context["matched_paths"].as_array().unwrap().len();
        pages += 1;
        match page.next_offset {
            Some(next) => offset = next,
            None => break,
        }
    }
    let expected: Vec<String> = context["matched_symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["qualified_name"].to_string())
        .collect();
    assert_eq!((names, paths), (expected, 1));
    assert!(pages > 1);
}

#[test]
fn a_symbol_larger_than_a_page_says_how_many_callers_it_has() {
    let page = page(&context(1, 50_000), 1).unwrap();
    let symbol = &page.prd_context["matched_symbols"][0];
    assert!(page.prd_context.to_string().len() <= MAX_RESPONSE_CHARS);
    assert!(!symbol["called_by"].as_array().unwrap().is_empty());
    assert_eq!(
        symbol["relationships_truncated"],
        json!({ "called_by": 50_000 })
    );
    assert_eq!(page.next_offset, None);
}

#[test]
fn a_text_larger_than_its_share_leaves_room_for_the_entries() {
    let mut context = context(10, 1);
    context["finding_summary"] = "é".repeat(200_000).into();
    let page = page(&context, 0).unwrap();
    assert!(page.prd_context.to_string().len() <= MAX_RESPONSE_CHARS);
    assert_eq!(page.prd_context["finding_summary_total_bytes"], 400_000);
    assert_eq!(page.next_offset, None);
}

use ai_architect_mcp::parser::{parse_file, Language, ParseResult};

#[test]
fn public_parse_result_preserves_construction_and_exhaustive_destructuring() {
    let source = "export function greet() { return 'hello'; }";
    let ParseResult {
        nodes,
        refs,
        parse_errors,
        error_ranges,
    } = parse_file(source, "greeting.ts", Language::TypeScript).expect("parse TypeScript");

    let rebuilt = ParseResult {
        nodes,
        refs,
        parse_errors,
        error_ranges,
    };
    assert!(rebuilt.nodes.iter().any(|node| node.name == "greet"));
    assert_eq!(rebuilt.parse_errors, 0);
    assert!(rebuilt.error_ranges.is_empty());
}

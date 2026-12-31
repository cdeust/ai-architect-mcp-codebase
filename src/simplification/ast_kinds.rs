//! Tree-sitter AST node-kind predicates across all 12 supported languages
//! (Rust, Python, TypeScript/JS, Java, Kotlin, Swift, Objective-C, C, C++, Go, Ruby, C#).

use tree_sitter::Node;

pub(super) fn is_callable_definition(kind: &str) -> bool {
    is_standalone_function_item(kind) || is_nested_callable(kind)
}

pub(super) fn is_nesting_branch(kind: &str) -> bool {
    matches!(
        kind,
        "if_expression"
            | "if_statement"
            | "if"
            | "if_modifier"
            | "unless"
            | "unless_modifier"
            | "guard_statement"
            | "for_expression"
            | "for_statement"
            | "for_in_statement"
            | "for_range_loop"
            | "enhanced_for_statement"
            | "foreach_statement"
            | "for"
            | "while_expression"
            | "while_statement"
            | "while"
            | "while_modifier"
            | "until"
            | "until_modifier"
            | "do_statement"
            | "do_while_statement"
            | "repeat_while_statement"
            | "loop_expression"
            | "match_expression"
            | "switch_expression"
            | "switch_statement"
            | "expression_switch_statement"
            | "type_switch_statement"
            | "select_statement"
            | "when_expression"
            | "case"
            | "case_match"
            | "try_statement"
            | "try_expression"
            | "catch_clause"
            | "catch_block"
            | "catch_statement"
            | "except_clause"
            | "conditional_expression"
            | "ternary_expression"
            | "conditional"
    )
}

pub(super) fn is_flat_branch(kind: &str) -> bool {
    matches!(
        kind,
        "else_clause"
            | "elif_clause"
            | "elsif"
            | "else"
            | "match_arm"
            | "switch_case"
            | "switch_entry"
            | "expression_case"
            | "type_case"
            | "default_case"
            | "case_statement"
            | "switch_label"
            | "switch_section"
            | "switch_expression_arm"
            | "case_clause"
            | "communication_case"
            | "when_entry"
            | "when"
            | "in_clause"
            | "rescue"
    )
}

/// Whether a node is a word of the one above it, and no construct. Swift's
/// `else` has a name, and is a word all the same. After an `if` it counts,
/// but a `guard` has no other branch than its `else`.
pub(super) fn is_word(node: Node, above: &str) -> bool {
    !node.is_named() || (node.kind(), above) == ("else", "guard_statement")
}

/// Whether a keyword is a branch of its own. In a syntax tree the word `if` is
/// a node below that of its statement, which counts already. These are the
/// places where no node of the lists above stands for the branch.
// source: the rules that hold these words in the `src/grammar.json` of each
// tree-sitter grammar of Cargo.lock, read on 23 December 2026.
pub(super) fn is_lone_branch(keyword: &str, above: &str) -> bool {
    matches!(
        (keyword, above),
        ("else", "if_statement" | "if_expression" | "let_declaration")
            | (
                "if",
                "if_clause" | "if_guard" | "match_pattern" | "token_tree"
            )
            | ("unless", "unless_guard")
            | ("for", "for_in_clause" | "token_tree")
            | ("while", "token_tree")
            | ("when", "guard")
            | ("rescue", "rescue_modifier")
    )
}

pub(super) fn is_logical_binary(kind: &str, node: Node, source: &str) -> bool {
    if matches!(kind, "conjunction_expression" | "disjunction_expression") {
        return true;
    }
    if !matches!(
        kind,
        "binary_expression" | "boolean_operator" | "logical_expression" | "binary"
    ) {
        return false;
    }
    if let Some(op) = node.child_by_field_name("operator") {
        let text = source.get(op.byte_range()).unwrap_or("");
        return matches!(text, "&&" | "||" | "and" | "or");
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if !child.is_named() {
            let text = source.get(child.byte_range()).unwrap_or("");
            if matches!(text, "&&" | "||" | "and" | "or") {
                return true;
            }
        }
    }
    false
}

pub(super) fn is_nested_callable(kind: &str) -> bool {
    matches!(
        kind,
        "closure_expression"
            | "arrow_function"
            | "lambda"
            | "lambda_expression"
            | "lambda_literal"
            | "anonymous_function"
            | "func_literal"
            | "function_expression"
            | "do_block"
            | "anonymous_method_expression"
    )
}

pub(super) fn is_standalone_function_item(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "function_definition"
            | "function_declaration"
            | "method_declaration"
            | "method_definition"
            | "constructor_declaration"
            | "init_declaration"
            | "method"
            | "singleton_method"
            | "local_function_statement"
            | "destructor_declaration"
            | "operator_declaration"
            | "conversion_operator_declaration"
    )
}

pub(super) fn is_comment_kind(kind: &str) -> bool {
    kind.contains("comment")
}

pub(super) fn is_clone_candidate_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "function_definition"
            | "function_declaration"
            | "method_declaration"
            | "method_definition"
            | "method"
            | "singleton_method"
            | "block"
            | "body_statement"
            | "statement_block"
            | "compound_statement"
            | "if_expression"
            | "if_statement"
            | "if"
            | "match_expression"
            | "for_expression"
            | "for_statement"
            | "while_expression"
            | "while_statement"
    )
}

pub(super) fn normalized_kind(kind: &str) -> &str {
    if kind.contains("identifier") || kind == "field_identifier" || kind == "type_identifier" {
        "ID"
    } else if kind.contains("literal") || kind == "string" || kind == "integer" || kind == "float" {
        "LIT"
    } else {
        kind
    }
}

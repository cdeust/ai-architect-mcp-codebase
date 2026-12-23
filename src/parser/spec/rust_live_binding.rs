// parser::spec::rust_live_binding: which of the several bindings of one name
// is live at a call (issue #350).
//
// A receiver hint needs the type of the binding the call names. A name bound
// once has one candidate. A name bound more than once (`let s = a(); let s =
// b();`) has the one that is lexically live at the call: the binding whose
// scope holds the call and whose binding point ends before the call starts,
// the latest such point winning. Every other case is declined, never guessed:
// a form this module does not cover, no binding reaching the call, or (in the
// callers) a live binding with no type.
//
// The scope of each form follows the Rust reference (patterns and scopes,
// https://doc.rust-lang.org/reference/names/scopes.html) as read on
// tree-sitter-rust 0.24.2 src/node-types.json:
//   let           the enclosing block, after the whole declaration
//   fn parameter  the body, after the parameter list
//   closure param the closure body, after the parameter list
//   for           the loop body, after the iterated value
//   if/while let  the condition after the pattern, and the consequence or the
//                 body, never the `else`
//   match arm     the whole arm (guard included), after the arm's pattern

use tree_sitter::Node;

use super::rust_scope::is_ancestor;

const BODY_FIELD: &str = "body";
const CONDITION_FIELD: &str = "condition";
const CONSEQUENCE_FIELD: &str = "consequence";
const VALUE_FIELD: &str = "value";
const PATTERN_FIELD: &str = "pattern";

/// Where a binding is live: in the bytes of its scope, after its binding point.
#[derive(Clone, Copy)]
pub(super) struct Reach {
    start: usize,
    end: usize,
    pub(super) point: usize,
}

impl Reach {
    fn new(scope: Node, point: usize) -> Self {
        Reach {
            start: scope.start_byte(),
            end: scope.end_byte(),
            point,
        }
    }

    /// True when the binding is in scope at `call`. A node whose bytes the scope
    /// holds is a node inside it: two nodes of one tree are nested or apart.
    pub(super) fn holds(&self, call: Node) -> bool {
        self.start <= call.start_byte()
            && call.end_byte() <= self.end
            && self.point <= call.start_byte()
    }
}

/// Where the binding `declaration` makes is live, or `None` for a form this
/// module does not cover.
pub(super) fn reach_of(declaration: Node) -> Option<Reach> {
    match declaration.kind() {
        "let_declaration" => {
            let block = declaration.parent().filter(|p| p.kind() == "block")?;
            Some(Reach::new(block, declaration.end_byte()))
        }
        "for_expression" => {
            let body = declaration.child_by_field_name(BODY_FIELD)?;
            let point = declaration.child_by_field_name(VALUE_FIELD)?.end_byte();
            Some(Reach::new(body, point))
        }
        "let_condition" => {
            let owner = condition_owner(declaration)?;
            let condition = owner.child_by_field_name(CONDITION_FIELD)?;
            if !is_ancestor(condition, declaration) {
                return None;
            }
            let then_field = if owner.kind() == "if_expression" {
                CONSEQUENCE_FIELD
            } else {
                BODY_FIELD
            };
            // From the condition to the end of the branch it guards.
            Some(Reach {
                start: condition.start_byte(),
                end: owner.child_by_field_name(then_field)?.end_byte(),
                point: declaration.end_byte(),
            })
        }
        "match_arm" => {
            let pattern = declaration.child_by_field_name(PATTERN_FIELD)?;
            let inner = pattern.named_child(0).unwrap_or(pattern);
            Some(Reach::new(declaration, inner.end_byte()))
        }
        _ => parameter_reach(declaration),
    }
}

/// A function parameter or a closure parameter (typed or not): scope is the
/// body of the function or closure, after its parameter list.
fn parameter_reach(declaration: Node) -> Option<Reach> {
    let list = declaration.parent()?;
    let owner = list.parent()?;
    if !matches!(
        (list.kind(), owner.kind()),
        ("parameters", "function_item") | ("closure_parameters", "closure_expression")
    ) {
        return None;
    }
    let body = owner.child_by_field_name(BODY_FIELD)?;
    Some(Reach::new(body, list.end_byte()))
}

/// The `if` or `while` expression a `let` condition belongs to.
fn condition_owner(condition: Node) -> Option<Node> {
    let mut current = condition.parent();
    while let Some(node) = current {
        if matches!(node.kind(), "if_expression" | "while_expression") {
            return Some(node);
        }
        current = node.parent();
    }
    None
}

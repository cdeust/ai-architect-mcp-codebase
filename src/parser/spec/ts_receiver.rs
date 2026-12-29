// parser::spec::ts_receiver — the type of a TypeScript/JavaScript local receiver
// that the enclosing function states by construction (issue #444, first slice).
//
// `const w = new Worker(); w.run()`: the callee reaches the resolver as `w.run`,
// and before this module no TypeScript call site carried the receiver's type, so
// `w.run` was bound by name only — or not at all when two classes own `run`. The
// Rust walkers (`rust_receiver`) and the C++ walkers (`cpp_receiver`) already
// attach a `receiver_hint`; this is the same contract for the TS family, limited
// to what the source proves on its own:
//
// - the receiver is a plain identifier `x` (not `this`, not a chain);
// - in the call's nearest enclosing function, `x` is declared exactly once, by a
//   `const`/`let`/`var` declarator whose value is optionally parenthesized
//   `new T(..)` with `T` a plain
//   identifier, written before the call, in a block that contains the call;
// - nothing else in that function binds or writes `x`: no second declarator, no
//   assignment (also through `(x)`, `x!`, `x as T`, `x satisfies T`, `<T>x`), no
//   `++`/`--`, no parameter (bare arrow parameters included), no destructuring
//   pattern, no `catch` or `for .. in/of` binding, no function declaration or
//   named function expression, no class declaration or named class expression
//   of that name;
// - no assignment, update or deletion can overwrite the called member where
//   the function can see it. An unknown subscript is a write to any member;
// - `T` itself is not rebound on the way to the program: no function scope that
//   encloses the call binds or writes `T` (`function f(Worker: typeof Other)`,
//   `const g = function Worker() {..}`), and the program holds at most one
//   binding of `T` (its class declaration);
// - `new T(..)` is an instance of `T` whose `m` is an instance method: when the
//   file declares `T`, `T` has no `static` member `m` (the instance call would
//   reach an inherited `m`, not `static m`), and no constructor on its `extends`
//   chain returns a value (`constructor() { return new Other(); }` replaces the
//   instance). A base the file does not declare (imported, or not a plain
//   identifier) cannot be checked, so it declines. For a chain of plain local
//   class declarations, the nearest base with one ordinary instance method
//   supplies the owner hint if the constructed class does not declare it.
//
// Cost: ONE depth-first pass over the tree, on the first query (`FileFacts`,
// cached in the walk context). Each frame carries its parent, its two next
// ancestors and its enclosing function spans down the stack, so no node climbs
// with `Node::parent()` (which tree-sitter answers by descending from the root,
// review of PR #479), and no scope is rescanned for a nested one. A query is two
// hash lookups and binary searches over the occurrences of the relevant names.
//
// Anything else yields no hint, so the resolver keeps its by-name path. A hint
// that is wrong would bind a call to a method it does not reach (a wrong single
// edge is worse than none), which is why a shadowed or reassigned name declines
// even when a finer scope analysis could type it.
//
// source: tree-sitter-typescript 0.23.2 node-types.json — `call_expression.function`,
// `member_expression.object`/`property`, `variable_declarator.name`/`value`,
// `new_expression.constructor`, `assignment_expression.left`,
// `augmented_assignment_expression.left`, `update_expression.argument`,
// `arrow_function.parameter`, `function_expression.name` (an `identifier`),
// `class_declaration.name` and `class.name` (a `type_identifier`), `class.body`,
// `class_heritage` > `extends_clause.value`, `type_assertion` (children
// `type_arguments` then the operand), `method_definition.name`/`body`,
// `public_field_definition.name`.

use tree_sitter::Node;

use crate::graph_store::RECEIVER_HINT_VIA_CONSTRUCTED;

mod binding;
mod class_facts;
mod facts;
mod field_chain;
mod member_write;
mod named_import;
mod pass;
mod prototype;
mod syntax;

use class_facts::Base;
use facts::{within, Declared, FileFacts};
use member_write::identifier_key;
use named_import::plain_word;
use pass::build_facts;
use syntax::text;

/// Per-tree cache of the facts the hint reads, built in one pass on the first
/// query. Valid for ONE tree only: node ids are unique within a tree, not
/// across trees.
#[derive(Default)]
pub(crate) struct ReceiverScopes {
    facts: Option<FileFacts>,
    /// Number of passes over a tree (one per `ReceiverScopes`).
    #[cfg(test)]
    builds: usize,
    /// Nodes visited by those passes.
    #[cfg(test)]
    visits: usize,
}

impl ReceiverScopes {
    /// The `receiver_hint` and `receiver_hint_via` properties of the call
    /// `call_node`, or none. See the module header for the rule.
    ///
    /// postcondition: empty unless the receiver's type is a `new T(..)` the
    /// enclosing function proves; otherwise exactly
    /// `[("receiver_hint", T), ("receiver_hint_via", "constructed")]`.
    pub(crate) fn constructed_receiver_properties(
        &mut self,
        source: &str,
        call_node: Node,
    ) -> Vec<(String, String)> {
        match self.constructed_receiver_type(source, call_node) {
            Some((ty, provenance)) => vec![
                ("receiver_hint".to_string(), ty),
                ("receiver_hint_via".to_string(), provenance.to_string()),
            ],
            None => Vec::new(),
        }
    }

    /// The class name `T` of `x` in `x.m(..)` when the enclosing function binds
    /// `x` once to `new T(..)`, no scope on the way to the program rebinds `T`,
    /// and `m` is not a static member of `T`; `None` otherwise.
    fn constructed_receiver_type(
        &mut self,
        source: &str,
        call_node: Node,
    ) -> Option<(String, &'static str)> {
        let function = call_node.child_by_field_name("function")?;
        if function.kind() != "member_expression" {
            return None;
        }
        let object = function.child_by_field_name("object")?;
        if object.kind() != "identifier" {
            return None;
        }
        let method = text(source, function.child_by_field_name("property")?);
        let name = identifier_key(text(source, object))?;
        let facts = self.facts(source, call_node);
        let &(inner, outer) = facts.calls.get(&call_node.id())?;
        let [only] = within(facts.names.get(name.as_ref())?, inner) else {
            return None;
        };
        let declared = only.declared.as_ref()?;
        if !declaration_reaches(declared, call_node) {
            return None;
        }
        let ty = declared.constructor.as_deref()?;
        if facts.rebound(ty, outer)
            || facts
                .member_writes
                .may_replace(name.as_ref(), method, inner)
            || !facts.instance_method_of(ty, method)
        {
            return None;
        }
        if let Some((offset, evidence)) = facts.imports.get(ty) {
            let [binding] = facts.names.get(ty)?.as_slice() else {
                return None;
            };
            if binding.start == *offset && !facts.prototype_observed && plain_word(method) {
                return Some((
                    evidence.clone(),
                    crate::graph_store::RECEIVER_HINT_VIA_TS_DIRECT_IMPORT,
                ));
            }
            return None;
        }
        Some((
            facts
                .inherited_owner(ty, method)
                .unwrap_or_else(|| facts.graph_class_name(ty))
                .to_string(),
            RECEIVER_HINT_VIA_CONSTRUCTED,
        ))
    }

    /// The imported target must be an ordinary method actually exported by a
    /// plain module-level class, not an accessor, inherited method or field.
    pub(crate) fn proves_imported_target(
        &mut self,
        source: &str,
        node: Node,
        class: &str,
        method: &str,
    ) -> bool {
        let facts = self.facts(source, node);
        !facts.prototype_observed
            && !facts.unknown_binding
            && facts.exported_classes.contains(class)
            && facts
                .names
                .get(class)
                .is_some_and(|bindings| bindings.len() == 1)
            && facts
                .classes
                .get(class)
                .is_some_and(|classes| match classes.as_slice() {
                    [own] => {
                        own.plain_for_inheritance
                            && matches!(own.base, Base::None)
                            && own.methods.get(method) == Some(&true)
                            && !own.statics.contains(method)
                    }
                    _ => false,
                })
    }

    /// Any visible write to `this.<field>` inside the consumer class makes
    /// its readonly injection non-definitive, even in a legal constructor.
    /// A dynamic subscript is conservative evidence for all fields.
    pub(crate) fn this_member_may_be_written(
        &mut self,
        source: &str,
        class: Node<'_>,
        field: &str,
    ) -> bool {
        self.facts(source, class)
            .member_writes
            .class_may_replace(class.id(), field)
    }

    fn facts(&mut self, source: &str, call_node: Node) -> &FileFacts {
        if self.facts.is_none() {
            // Once per tree: the climb to the root is paid on the first query
            // only.
            let mut root = call_node;
            while let Some(p) = root.parent() {
                root = p;
            }
            let (facts, visits) = build_facts(source, root);
            #[cfg(test)]
            {
                self.builds += 1;
                self.visits += visits;
            }
            #[cfg(not(test))]
            let _ = visits;
            self.facts = Some(facts);
        }
        self.facts.get_or_insert_with(FileFacts::default)
    }
}

/// True when the declarator ends before `call` starts and the declaration's
/// own block contains `call`: the name `call` reads is this declaration's.
fn declaration_reaches(declared: &Declared, call: Node) -> bool {
    if declared.end_byte > call.start_byte() {
        return false;
    }
    let Some((start, end)) = declared.block else {
        return false;
    };
    start <= call.start_byte() && call.end_byte() <= end
}

#[cfg(test)]
mod tests;

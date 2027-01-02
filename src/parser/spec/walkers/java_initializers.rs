//! The code of a Java class that no method holds: the initializers of its fields, its blocks and the arguments of its
//! enum constants. The compiler puts it in the class initializer or in every constructor (JLS §8.3.2, §8.6, §8.7,
//! §8.9.3), so the graph gives it two callers of its own, under the names of the class file format (JVMS §2.9).
use tree_sitter::Node;

use super::super::lang_spec::LangSpec;
use super::{calls, end_line_of, kind_in, line_of, WalkCtx};
use crate::parser::{ExtractedNode, ExtractedRef, LABEL_METHOD};

const CLASS_INITIALIZER: &str = "<clinit>";
const INSTANCE_INITIALIZER: &str = "<init>";

/// precondition: `body` is the body of the type `class_qn`, whose members are already walked, so that this changes the
/// number of none of them.
pub(super) fn walk(spec: &LangSpec, ctx: &mut WalkCtx, body: Node, class_qn: &str) {
    let in_interface = body.kind() == "interface_body" || body.kind() == "annotation_type_body";
    let (mut of_class, mut of_instance) = (Vec::new(), Vec::new());
    let mut members = vec![body];
    while let Some(holder) = members.pop() {
        let mut cursor = holder.walk();
        for member in holder.named_children(&mut cursor) {
            match member.kind() {
                "enum_body_declarations" => members.push(member),
                "enum_constant" | "static_initializer" | "constant_declaration" => {
                    of_class.push(member);
                }
                "field_declaration" if in_interface || is_static(member) => of_class.push(member),
                "field_declaration" | "block" => of_instance.push(member),
                _ => {}
            }
        }
    }
    emit(spec, ctx, (class_qn, CLASS_INITIALIZER), &of_class);
    emit(spec, ctx, (class_qn, INSTANCE_INITIALIZER), &of_instance);
}

fn is_static(member: Node) -> bool {
    let mut cursor = member.walk();
    let mods = member
        .children(&mut cursor)
        .find(|it| it.kind() == "modifiers");
    mods.is_some_and(|mods| {
        let mut cursor = mods.walk();
        let found = mods.children(&mut cursor).any(|it| it.kind() == "static");
        found
    })
}

/// One caller for `parts`, when a call stands in them.
fn emit(spec: &LangSpec, ctx: &mut WalkCtx, (class_qn, name): (&str, &str), parts: &[Node]) {
    let mut calling = parts.iter().filter(|it| holds_a_call(spec, **it));
    let Some(first) = calling.next() else {
        return;
    };
    let last = calling.next_back().unwrap_or(first);
    let (start_line, end_line) = (line_of(*first), end_line_of(*last));
    let seq = ctx.next_seq();
    let qn = spec.conventions.def_qn(class_qn, name, seq);
    ctx.nodes.push(ExtractedNode {
        label: LABEL_METHOD.to_string(),
        name: name.to_string(),
        qualified_name: qn.clone(),
        start_line,
        end_line,
        visibility: "private".to_string(),
        properties: vec![("receiver_type".to_string(), class_qn.to_string())],
    });
    ctx.refs.push(ExtractedRef {
        kind: "HasMethod".to_string(),
        from_qualified_name: class_qn.to_string(),
        to_qualified_name: qn.clone(),
    });
    for part in parts {
        calls::walk_calls(spec, ctx, *part, &qn);
    }
}

fn holds_a_call(spec: &LangSpec, root: Node) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if kind_in(spec.call_node_kinds, node.kind()) {
            return true;
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    false
}

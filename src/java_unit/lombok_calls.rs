//! The methods of a source that the code of Lombok calls. The answer about one of them names no such caller, and thus
//! cannot be exact.
//! source: projectlombok.org/features, read as of Lombok 1.18 (EqualsAndHashCode and ToString: "will call the getter";
//! Builder on a constructor or a method; With: "requires a constructor for all fields"; Delegate; Cleanup;
//! experimental/StandardException).
use super::lombok::{prefixed, Annotations, Read};
use super::lower::{child, children, Lower};
use super::{Method, Mods, TypeId, TypeRef, CONSTRUCTOR};
use std::collections::HashSet;
use tree_sitter::Node;

/// The annotations that write `equals`, `hashCode` or `toString`, which read each field by its getter.
const READERS: [&str; 4] = ["Data", "Value", "EqualsAndHashCode", "ToString"];
/// Those that write a call of the constructor of every field.
const MAKERS: [&str; 4] = ["Builder", "SuperBuilder", "With", "Wither"];

/// Marks those of the type `id`, which `node` declares.
pub(super) fn mark(lower: &mut Lower, id: TypeId, node: Node, marks: &Annotations, read: &[Read]) {
    let written = members(node);
    let named: Vec<&Read> = if marks.any(&READERS) {
        read.iter().filter(|it| !it.is_static).collect()
    } else {
        Vec::new()
    };
    let names: HashSet<String> = named.iter().flat_map(|it| getters(it, marks)).collect();
    let is_made = marks.any(&MAKERS) || read.iter().any(|it| it.marks.any(&MAKERS));
    let count = read.iter().filter(|it| it.is_a_parameter(marks)).count();
    let nodes: HashSet<_> = written
        .iter()
        .filter(|it| lower.annotations(**it).any(&["Include", "Builder"]))
        .filter_map(|it| lower.ids.declarations.get(&it.id()).cloned())
        .collect();
    let is_called = |it: &Method| {
        let is_getter = it.params.is_empty() && names.contains(&*it.name);
        let is_maker = is_made && *it.name == *CONSTRUCTOR && it.params.len() == count;
        is_getter || is_maker || it.node.as_ref().is_some_and(|it| nodes.contains(it))
    };
    for it in &mut lower.unit.types[id as usize].methods {
        it.mods = it.mods.when(is_called(it), Mods::MARKED);
    }
    named_types(lower, id, marks, &written);
}

/// Every method of these types may be called: that of a field or of a method that Lombok delegates to, and the
/// superclass of an exception whose constructors it writes.
fn named_types(lower: &mut Lower, id: TypeId, marks: &Annotations, written: &[Node]) {
    let mut found: Vec<TypeRef> = Vec::new();
    for it in written {
        if lower.annotations(*it).has("Delegate") {
            let ty = it.child_by_field_name("type");
            found.extend(ty.map(|it| lower.type_ref(it)));
        }
    }
    if marks.has("StandardException") {
        found.extend(lower.unit.types[id as usize].extends.iter().cloned());
    }
    let found = found.into_iter().map(|it| (Some(id), it));
    lower.unit.named_by_annotations.extend(found);
}

fn members(node: Node) -> Vec<Node> {
    let Some(body) = node.child_by_field_name("body") else {
        return Vec::new();
    };
    let mut all = children(body);
    if let Some(more) = child(body, "enum_body_declarations") {
        all.extend(children(more));
    }
    all
}

/// The names under which Lombok looks for the getter of a field, whatever its `@Accessors` say of new ones.
fn getters(it: &Read, on_type: &Annotations) -> Vec<String> {
    let Some(base) = it.base(on_type) else {
        return Vec::new();
    };
    let named = |prefix, is_boolean| prefixed(prefix, (&base, is_boolean), false);
    let all = [
        named("get", false),
        named("get", true),
        named("is", true),
        named("is", false),
        base.clone(),
    ];
    all.into()
}

impl Lower<'_> {
    /// `@Cleanup T it = ..;` calls `it.close()`, or the method that the annotation names, where the block ends.
    pub(super) fn cleanup(&mut self, declaration: Node) {
        let marks = self.annotations(declaration);
        let Some(args) = marks.get("Cleanup") else {
            return;
        };
        let name = args.split('"').nth(1).unwrap_or("close");
        self.unit.mentions.push(name.into());
    }
}

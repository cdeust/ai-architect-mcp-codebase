//! The functions that find a member by its name (`getattr`, `getMethod`, `NSSelectorFromString`).

use tree_sitter::Node;

use super::grammars::{Names, Where};
use super::{Name, Role, Stand, Walk};

/// The list of what a call is given: a field of it, or, in Kotlin and Swift, a child or the first child of one. One pass:
/// a comment is a child as well, and to ask for each child by its number would walk again those before it.
fn arguments(call: Node) -> Option<Node> {
    if let Some(list) = call.child_by_field_name("arguments") {
        return Some(list);
    }
    let mut cursor = call.walk();
    let mut children = call.named_children(&mut cursor);
    children.find_map(|child| {
        let mut both = [Some(child), child.named_child(0)].into_iter().flatten();
        both.find(|node| node.kind() == "value_arguments")
    })
}

/// `add(_:to:)` in Swift: the labels alone, without a value, name the function and do not call it.
pub(super) fn is_named_by_its_labels(call: Node) -> bool {
    let first = arguments(call).and_then(|list| list.named_child(0));
    first.is_some_and(|it| it.child_by_field_name("reference_specifier").is_some())
}

impl Walk<'_> {
    /// `getattr(o, "m")`: the string given to a function that finds a member by its name, where it takes the name.
    pub(super) fn looked_up_by_name(&mut self, call: Node) {
        if self.grammar.finders.is_empty() {
            return;
        }
        let rows = self.grammar.roles.iter().copied().flatten();
        let mut callee = rows.filter_map(|(kind, place, role)| match place {
            Where::Field(field) if *kind == call.kind() && *role == Role::Callee => {
                call.child_by_field_name(field)
            }
            Where::First if *kind == call.kind() && *role == Role::Callee => call.named_child(0),
            _ => None,
        });
        let Some(callee) = callee.next() else {
            return;
        };
        let spelled = self.text(callee);
        let name = spelled.rsplit(|c: char| c != '_' && !c.is_alphanumeric());
        let name = name.take(1).next();
        let is_named = |finder: &str| {
            let is_alias = |name: &str| self.renames.holds(name, finder);
            name == Some(finder) || name.is_some_and(is_alias)
        };
        // An alias counts in the whole file, so one word can stand for two finders: what either takes is read.
        let finders = self.grammar.finders.iter();
        let taken: Vec<&Names> = finders
            .filter(|(finder, _)| is_named(finder))
            .map(|(_, names)| names)
            .collect();
        if taken.is_empty() {
            return;
        }
        let Some(list) = arguments(call) else {
            return;
        };
        let mut cursor = list.walk();
        let given = list.named_children(&mut cursor).filter(|c| !c.is_extra());
        for (index, argument) in given.enumerate() {
            let is_taken = |names: &&Names| match names {
                Names::Every => true,
                Names::At(at) => *at == index,
            };
            if taken.iter().any(is_taken) {
                // The argument, then its string, then the parts of that.
                self.strings_below(argument, 2);
            }
        }
    }

    /// `std::thread t(run);` and `static Registrar r(run);` in C++ build a variable from `run`. The grammar takes each for
    /// the declaration of a function with a parameter of the type `run`, which it can be too. One that gives back a type
    /// of the language itself (`void f(run);`, `unsigned f(run);`) builds nothing that calls.
    pub(super) fn built_from(&mut self, node: Node) {
        if !self.grammar.builds_by_declaration || node.kind() != "declaration" {
            return;
        }
        let of = node.child_by_field_name("type");
        // `sized_type_specifier`: `unsigned`, `long long`.
        if of.is_none_or(|of| matches!(of.kind(), "primitive_type" | "sized_type_specifier")) {
            return;
        }
        let mut cursor = node.walk();
        for built in node.children_by_field_name("declarator", &mut cursor) {
            if let Some(list) = built.child_by_field_name("parameters") {
                self.given_to_build(list);
            }
        }
    }

    fn given_to_build(&mut self, list: Node) {
        let mut cursor = list.walk();
        for given in list.named_children(&mut cursor) {
            let name = given.child_by_field_name("type");
            let name = name.filter(|_| given.named_child_count() == 1);
            match name.map(|name| (name, name.kind())) {
                Some((name, "type_identifier")) => self.bare(self.text(name)),
                Some((name, "qualified_identifier")) => self.visit(Stand::root(name), Role::Read),
                _ => {}
            }
        }
    }

    fn strings_below(&mut self, node: Node, levels: usize) {
        if self.grammar.strings.contains(&node.kind()) {
            return self.looked_up(self.text(node));
        }
        if levels == 0 {
            return;
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.strings_below(child, levels - 1);
        }
    }

    /// What a finder is given: a name, a path of them (`attrgetter("a.b")`), or a selector of Objective-C, which is the
    /// whole name of a method there and holds, for Swift, the name before its first colon.
    pub(super) fn looked_up(&mut self, text: &str) {
        let text: String = text.split_whitespace().collect();
        if let Some((first, _)) = text.split_once(':') {
            self.record(Name::SwiftMember(first.to_string()));
        }
        for name in text.split('.') {
            self.both(name);
        }
    }
}

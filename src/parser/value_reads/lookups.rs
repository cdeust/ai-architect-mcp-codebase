//! The functions that find a member by its name (`getattr`, `getMethod`, `NSSelectorFromString`).

use tree_sitter::Node;

use super::grammars::{Names, Where};
use super::{Name, Role, Stand, Walk};

/// The list of what a call is given: a field of it, or, in Kotlin and Swift, a child or a child of its suffix.
fn arguments(call: Node) -> Option<Node> {
    let list = |node: Node<'_>| (node.kind() == "value_arguments").then_some(node.id());
    call.child_by_field_name("arguments").or_else(|| {
        let count = call.named_child_count() as u32;
        let children = (0..count).filter_map(|i| call.named_child(i));
        let mut lists = children.flat_map(|c| [Some(c), c.named_child(0)]);
        lists.find_map(|c| c.filter(|c| list(*c).is_some()))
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
        let mut finders = self.grammar.finders.iter();
        let is_named = |finder: &str| {
            let imported = |alias: &str| (alias.to_string(), finder.to_string());
            let is_alias =
                |name| !self.renames.is_empty() && self.renames.contains(&imported(name));
            name == Some(finder) || name.is_some_and(is_alias)
        };
        let Some((_, names)) = finders.find(|(finder, _)| is_named(finder)) else {
            return;
        };
        let Some(list) = arguments(call) else {
            return;
        };
        let mut cursor = list.walk();
        let given = list.named_children(&mut cursor).filter(|c| !c.is_extra());
        for (index, argument) in given.enumerate() {
            if matches!(names, Names::Every) || matches!(names, Names::At(at) if *at == index) {
                // The argument, then its string, then the parts of that.
                self.strings_below(argument, 2);
            }
        }
    }

    /// `std::thread t(run);` in a body builds a variable from `run`. The grammar takes it for the declaration of a function
    /// with a parameter of the type `run`, which it is outside of a body.
    pub(super) fn built_from(&mut self, declaration: Stand) {
        let node = declaration.node;
        if node.kind() != "declaration" || !declaration.is_in("compound_statement") {
            return;
        }
        let built = node.child_by_field_name("declarator");
        let Some(list) = built.and_then(|it| it.child_by_field_name("parameters")) else {
            return;
        };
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

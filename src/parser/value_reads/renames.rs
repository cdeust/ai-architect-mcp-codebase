//! The names that a file gives to what it imports (`from a import save as keep`): `keep` read as a value is `save`.

use std::collections::BTreeSet;

use tree_sitter::Node;

use super::{Name, Walk};

/// The words of Rust for a module: this one, the one around it, and the root.
const MODULE_WORDS: &[&str] = &["self", "super", "crate"];

impl Walk<'_> {
    /// Keeps the names that `import`, a statement of the kinds that rename, gives.
    pub(super) fn renamed_in(&mut self, import: Node) {
        let mut rows = self.grammar.renames.iter();
        if let Some((_, clause)) = rows.find(|(kind, _)| *kind == import.kind()) {
            self.renamed_by(import, clause);
        }
    }

    fn renamed_by(&mut self, node: Node, clause: &str) {
        if node.kind() == clause {
            return self.rename(node);
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.renamed_by(child, clause);
        }
    }

    /// `path as alias`: two fields, or two children in a grammar without fields.
    fn rename(&mut self, clause: Node) {
        let two = clause.named_child_count() == 2;
        let alias = clause.child_by_field_name("alias");
        let alias = alias.or_else(|| clause.named_child(1).filter(|_| two));
        let (Some(alias), Some(path)) = (alias, clause.named_child(0)) else {
            return;
        };
        let name = crate::graph_store::last_segment(self.text(path)).to_string();
        self.renames.insert((self.text(alias).to_string(), name));
    }

    /// Adds the imported name of each alias that is read. Two functions of a file can give one alias to two names, and
    /// both count: which of them a read means is not followed.
    pub(super) fn add_imported_names(&mut self) {
        let read = |name: &Name| match name {
            Name::Bare(name) | Name::BareOrMember(name) => Some(name.clone()),
            // Where a function is only handed over behind `::`.
            Name::Member(name) if !self.grammar.reads_bare_names => Some(name.clone()),
            // The import can stand in the module that the word means. Behind the name of a module it is not followed.
            Name::Path(owner, name) if MODULE_WORDS.contains(&owner.as_str()) => Some(name.clone()),
            _ => None,
        };
        let read: BTreeSet<String> = self.found.iter().filter_map(read).collect();
        let renames = std::mem::take(&mut self.renames).into_iter();
        let names: Vec<String> = renames
            .filter(|(alias, _)| read.contains(alias))
            .map(|(_, name)| name)
            .collect();
        for name in names {
            self.found.insert(Name::Bare(name.clone()));
            self.found.insert(Name::Member(name));
        }
    }
}

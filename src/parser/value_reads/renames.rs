//! The names that a file gives to what it imports (`from a import save as keep`): `keep` read as a value is `save`.

use std::collections::HashMap;

use tree_sitter::Node;

use super::{Name, Walk};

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
        let name = crate::bridge::last_segment(self.text(path)).to_string();
        self.renames.insert(self.text(alias).to_string(), name);
    }

    /// Adds the imported name of each alias that is read.
    pub(super) fn add_imported_names(&mut self) {
        let renames: HashMap<String, String> = std::mem::take(&mut self.renames);
        let imported = |name: &Name| match name {
            Name::Bare(name) | Name::BareOrMember(name) => renames.get(name),
            // Where a function is only handed over behind `::`.
            Name::Member(name) if !self.grammar.reads_bare_names => renames.get(name),
            _ => None,
        };
        let names: Vec<String> = self.found.iter().filter_map(imported).cloned().collect();
        for name in names {
            self.found.insert(Name::Bare(name.clone()));
            self.found.insert(Name::Member(name));
        }
    }
}

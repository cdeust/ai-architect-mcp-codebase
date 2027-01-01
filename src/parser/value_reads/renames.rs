//! The names that a file gives to what it imports (`from a import save as keep`): `keep` read as a value is `save`.

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use super::{Name, Walk};

/// The names that each alias of a file stands for.
#[derive(Default)]
pub(super) struct Renames(BTreeMap<String, BTreeSet<Renamed>>);

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Renamed {
    name: String,
    /// The path names something of this file, which can be an alias too (`use self::first as second`).
    is_here: bool,
}

impl Renames {
    /// Whether `alias` stands for `name`.
    pub(super) fn holds(&self, alias: &str, name: &str) -> bool {
        let renamed = |is_here| Renamed {
            name: name.to_string(),
            is_here,
        };
        let names = self.0.get(alias);
        names.is_some_and(|names| {
            [true, false]
                .map(renamed)
                .iter()
                .any(|it| names.contains(it))
        })
    }

    /// Every name that `aliases` stand for, through the aliases of aliases. Each alias is followed once.
    fn behind(&self, aliases: BTreeSet<String>) -> BTreeSet<String> {
        let mut waiting: Vec<&str> = aliases.iter().map(String::as_str).collect();
        let mut followed: BTreeSet<&str> = waiting.iter().copied().collect();
        let mut names = BTreeSet::new();
        while let Some(alias) = waiting.pop() {
            for renamed in self.0.get(alias).into_iter().flatten() {
                names.insert(renamed.name.clone());
                if renamed.is_here && followed.insert(&renamed.name) {
                    waiting.push(&renamed.name);
                }
            }
        }
        names
    }
}

/// The words of Rust for a module: this one, the one around it, and the root.
const MODULE_WORDS: &[&str] = &["self", "super", "crate"];

/// The one import whose path can name an alias of the same file.
const USE: &str = "use_declaration";

fn is_here(module: &str) -> bool {
    let mut words = module.split("::").map(str::trim);
    words.all(|word| word.is_empty() || MODULE_WORDS.contains(&word))
}

impl Walk<'_> {
    /// Keeps the names that the imports give before the walk starts: a function can call by its alias a finder that the
    /// file imports below it. A file that spells no finder gives none another name, and is not walked twice.
    pub(super) fn renamed_before(&mut self, root: Node) {
        let mut finders = self.grammar.finders.iter();
        if self.grammar.renames.is_empty() || !finders.any(|(name, _)| self.source.contains(name)) {
            return;
        }
        let mut cursor = root.walk();
        loop {
            self.renamed_in(cursor.node());
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return;
                }
            }
        }
    }

    /// Keeps the names that `import`, a statement of the kinds that rename, gives.
    pub(super) fn renamed_in(&mut self, import: Node) {
        let mut rows = self.grammar.renames.iter();
        if let Some((_, clause)) = rows.find(|(kind, _)| *kind == import.kind()) {
            self.renamed_by(import, clause, import.kind() == USE);
        }
    }

    /// `is_in_reach`: the lists around `node` name no other module.
    fn renamed_by(&mut self, node: Node, clause: &str, is_in_reach: bool) {
        if node.kind() == clause {
            return self.rename(node, is_in_reach);
        }
        let module = node.child_by_field_name("path").filter(|_| is_in_reach);
        let is_in_reach = is_in_reach && module.is_none_or(|module| is_here(self.text(module)));
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.renamed_by(child, clause, is_in_reach);
        }
    }

    /// `path as alias`: two fields, or two children in a grammar without fields.
    fn rename(&mut self, clause: Node, is_in_reach: bool) {
        let two = clause.named_child_count() == 2;
        let alias = clause.child_by_field_name("alias");
        let alias = alias.or_else(|| clause.named_child(1).filter(|_| two));
        let (Some(alias), Some(path)) = (alias, clause.named_child(0)) else {
            return;
        };
        let path = self.text(path);
        let name = crate::graph_store::last_segment(path).to_string();
        let renamed = Renamed {
            is_here: is_in_reach && is_here(&path[..path.len() - name.len()]),
            name,
        };
        let names = self.renames.0.entry(self.text(alias).to_string());
        names.or_default().insert(renamed);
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
        let names = self.renames.behind(read);
        for name in names {
            self.found.insert(Name::Bare(name.clone()));
            self.found.insert(Name::Member(name));
        }
    }
}

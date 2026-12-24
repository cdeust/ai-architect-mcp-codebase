//! parser::spec::rust_module_scope: what the direct items of one module body declare and import, read once for the file.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::rust_type_scope::{bindings, wildcards, Shown};
use crate::parser::node_text;

/// What the direct items of one module body declare and import.
#[derive(Default)]
pub(super) struct Module {
    /// Its structs, enums and unions.
    types: HashSet<String>,
    /// The `(root, path)` of its explicit imports, by the name each binds.
    imports: HashMap<String, Vec<(String, String)>>,
    globs_to_parent: bool,
    other_glob: bool,
    /// It holds exactly `use super::*;`.
    pub(super) super_glob: bool,
}

impl Module {
    pub(super) fn of(source: &str, body: Node) -> Self {
        let mut module = Module::default();
        let mut cursor = body.walk();
        for item in body.named_children(&mut cursor) {
            match item.kind() {
                "struct_item" | "enum_item" | "union_item" => {
                    let name = item.child_by_field_name("name");
                    module.types.extend(name.map(|n| node_text(source, n)));
                }
                "use_declaration" => module.read_use(source, item),
                _ => {}
            }
        }
        module
    }

    fn read_use(&mut self, source: &str, item: Node) {
        for binding in bindings(source, item) {
            let imports = self.imports.entry(binding.name).or_default();
            imports.push((binding.root, binding.path));
        }
        for glob in wildcards(item) {
            match node_text(source, glob).replace(' ', "").as_str() {
                "super::*" => self.globs_to_parent = true,
                "self::*" => {}
                _ => self.other_glob = true,
            }
        }
        let text = node_text(source, item);
        let written = text.split_whitespace().collect::<String>();
        self.super_glob |= written == "usesuper::*;";
    }

    /// What this module alone shows, or `None` when only `use super::*;` can show it.
    pub(super) fn shows(&self, ty: &str) -> Option<Shown> {
        if self.types.contains(ty) {
            return Some(Shown::Local);
        }
        let mut imports = self.imports.get(ty).cloned().unwrap_or_default();
        imports.sort();
        imports.dedup();
        let mut roots: Vec<&str> = imports.iter().map(|(root, _)| root.as_str()).collect();
        roots.dedup();
        match (roots.as_slice(), imports.as_slice()) {
            ([], _) => {}
            ([root], [(_, path)]) if ["crate", "self", "super"].contains(root) => {
                return Some(Shown::LocalImport(path.clone()))
            }
            // Two paths of the same crate for one name: in doubt.
            ([root], _) if ["crate", "self", "super"].contains(root) => return Some(Shown::No),
            ([root], _) => return Some(Shown::Import((*root).to_string())),
            // Two explicit imports of the name from different roots: in doubt.
            _ => return Some(Shown::No),
        }
        (self.other_glob || !self.globs_to_parent).then_some(Shown::No)
    }
}

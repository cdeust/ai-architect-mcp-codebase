//! Indexed Python import evidence. The resolver still proves file identity.

use super::{owner::INSTANCE_HOOKS, text, FileFacts, PyReceiverScopes};
use std::collections::HashMap;
use tree_sitter::Node;

pub(super) struct DirectImport {
    module: String,
    imported: String,
    binding_start: usize,
}

impl PyReceiverScopes {
    /// A target-side proof for a directly declared ordinary instance method.
    /// No inherited class member is exported as if it were the class's own.
    pub(crate) fn proves_imported_target(
        &mut self,
        source: &str,
        method_node: Node<'_>,
        class: &str,
        method: &str,
    ) -> bool {
        let facts = self.facts(source, method_node);
        !facts.star_import
            && !facts.import_dispatch_written()
            && !facts.attribute_writes.contains(class)
            && facts.cached_method_owner(class, method).as_deref() == Some(class)
    }
}

impl FileFacts {
    /// Explicit writes can change the class hierarchy or the behavior of
    /// constructing and reading an imported instance. We do not prove which
    /// object an attribute write targets, so refuse even an aliased write.
    fn import_dispatch_written(&self) -> bool {
        INSTANCE_HOOKS
            .iter()
            .chain(["__bases__", "__init__", "__setattr__", "__getattr__"].iter())
            .any(|hook| self.attribute_writes.contains(*hook))
    }

    pub(super) fn direct_import_origin(&self, local: &str, method: &str) -> Option<String> {
        let import = self.direct_imports.get(local)?;
        let [binding] = self.occurrences(local) else {
            return None;
        };
        // Do not export the caller proof if the member or instance class is
        // assigned in this file. No name mangling across class namespaces.
        if binding.start != import.binding_start
            || self.attribute_writes.contains(method)
            || self.attribute_writes.contains("__class__")
            || self.import_dispatch_written()
            || (method.starts_with("__") && !method.ends_with("__"))
        {
            return None;
        }
        // The original export can be overwritten through a module alias,
        // even though the local import binding itself remains unique.
        // A recognized but declined site still must not fall through to a
        // name-only method edge.
        Some(if self.attribute_writes.contains(&import.imported) {
            String::new()
        } else {
            format!("v2::{}::{}", import.module, import.imported)
        })
    }
}

/// Collect name and alias facts for a direct named import. The resolver
/// proves explicit sibling source identity; an absolute import is marked so
/// it can decline without falling through to an unrelated method by name.
/// source: tree-sitter-python 0.25.0 node-types.json,
/// import_from_statement.module_name/name and aliased_import.name/alias.
pub(super) fn record_direct_imports(
    source: &str,
    node: Node<'_>,
    imports: &mut HashMap<String, DirectImport>,
) {
    if node.has_error() {
        return;
    }
    let Some(module_node) = node.child_by_field_name("module_name") else {
        return;
    };
    let module = text(source, module_node);
    if !plain_import_word(module.strip_prefix('.').unwrap_or(module)) {
        return;
    }
    let mut cursor = node.walk();
    for spec in node.children_by_field_name("name", &mut cursor) {
        let (imported, binding) = if spec.kind() == "aliased_import" {
            let (Some(name), Some(alias)) = (
                spec.child_by_field_name("name"),
                spec.child_by_field_name("alias"),
            ) else {
                continue;
            };
            (text(source, name), alias)
        } else {
            let Some(name) = spec.named_child(0) else {
                continue;
            };
            (text(source, spec), name)
        };
        let local = text(source, binding);
        if plain_import_word(imported) && plain_import_word(local) {
            imports.insert(
                local.to_owned(),
                DirectImport {
                    module: module.to_owned(),
                    imported: imported.to_owned(),
                    binding_start: binding.start_byte(),
                },
            );
        }
    }
}

fn plain_import_word(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

//! What an annotation says about the callers of a declaration. A framework, a proxy or an annotation processor finds the
//! declarations that carry its annotations, and calls them from code that no source of the project shows.
use super::lower::{children, Lower};
use tree_sitter::Node;

/// The annotations of the language (JLS §9.6.4) and of the documentation of nullness, after which nobody calls anything.
/// source: java.lang; JSR 305; the nullness annotations of JSpecify, JetBrains, Spring, the Checker Framework.
const INERT: [&str; 13] = [
    "Override",
    "Deprecated",
    "SuppressWarnings",
    "SafeVarargs",
    "FunctionalInterface",
    "Nullable",
    "NonNull",
    "Nonnull",
    "NotNull",
    "NullMarked",
    "NullUnmarked",
    "CheckForNull",
    "CheckReturnValue",
];

impl Lower<'_> {
    /// Whether the modifiers `list` hold an annotation that something outside of the project may read. Those of Lombok
    /// do what `lombok` knows.
    pub(super) fn is_marked(&self, list: Node) -> bool {
        children(list).into_iter().any(|it| {
            let is_one = matches!(it.kind(), "annotation" | "marker_annotation");
            let name = self.field_text(it, "name");
            let simple = name.rsplit('.').next().unwrap_or(&name).trim();
            is_one && !INERT.contains(&simple) && self.lombok_name(&name).is_none()
        })
    }

    /// Notes the types that a class literal names in an annotation: `@Mapper(uses = Dates.class)`.
    pub(super) fn named_by_annotations(&mut self, root: Node) {
        if !self.source.contains(".class") {
            return;
        }
        let mut open = vec![(root, false)];
        while let Some((node, inside)) = open.pop() {
            if inside && node.kind() == "class_literal" {
                if let Some(ty) = children(node).first() {
                    let ty = self.type_ref(*ty);
                    self.unit.named_by_annotations.push(ty);
                }
                continue;
            }
            let inside = inside || node.kind() == "annotation";
            open.extend(children(node).into_iter().map(|it| (it, inside)));
        }
    }
}

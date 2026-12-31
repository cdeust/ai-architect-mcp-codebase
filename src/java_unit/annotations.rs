//! What an annotation says about the callers of a declaration. A framework, a proxy or an annotation processor finds the
//! declarations that carry its annotations, and calls them from code that no source of the project shows.
use super::lower::{children, Lower};
use tree_sitter::Node;

/// The annotations that only say something of the code: those of the language (JLS §9.6.4), of nullness, and of the
/// state of an interface. Nothing calls what bears them.
/// source: java.lang and java.lang.annotation; JSR 305 and JSR 250; the nullness annotations of JSpecify, JetBrains,
/// Spring and the Checker Framework; the documentation annotations of API Guardian, Guava, JCIP, Error Prone, SpotBugs.
const INERT: [&str; 34] = [
    "Override",
    "Deprecated",
    "SuppressWarnings",
    "SafeVarargs",
    "FunctionalInterface",
    "Native",
    "Documented",
    "Inherited",
    "Repeatable",
    "Retention",
    "Target",
    "Nullable",
    "NonNull",
    "Nonnull",
    "NotNull",
    "NonNullApi",
    "NonNullFields",
    "NullMarked",
    "NullUnmarked",
    "ParametersAreNonnullByDefault",
    "ParametersAreNullableByDefault",
    "CheckForNull",
    "CheckReturnValue",
    "CanIgnoreReturnValue",
    "Contract",
    "Generated",
    "API",
    "Beta",
    "VisibleForTesting",
    "GuardedBy",
    "Immutable",
    "ThreadSafe",
    "NotThreadSafe",
    "SuppressFBWarnings",
];

impl Lower<'_> {
    /// Whether the annotation `name` only documents. An `Immutable` that no import takes from elsewhere is the one of the
    /// library Immutables, whose processor writes the class.
    fn is_inert(&self, simple: &str, name: &str) -> bool {
        let is_generator = simple == "Immutable" && {
            let mut imports = self.unit.imports.iter();
            let documents = |path: &str| path.ends_with(".Immutable") && !path.contains(".Value.");
            name != simple || !imports.any(|it| documents(&it.path))
        };
        INERT.contains(&simple) && !is_generator
    }

    /// Whether the modifiers `list` hold an annotation that something outside of the project may read. Those of Lombok
    /// do what `lombok` knows.
    pub(super) fn is_marked(&self, list: Node) -> bool {
        children(list).into_iter().any(|it| {
            let is_one = matches!(it.kind(), "annotation" | "marker_annotation");
            let name = self.field_text(it, "name");
            let simple = name.rsplit('.').next().unwrap_or(&name).trim();
            is_one && !self.is_inert(simple, &name) && self.lombok_name(&name).is_none()
        })
    }

    /// Notes the types that a class literal names in an annotation, `@Mapper(uses = Dates.class)`, and the names in a text
    /// that calls: `expression = "java(Dates.day(it))"`, `@PreAuthorize("@rights.may(#user.name)")`.
    pub(super) fn named_by_annotations(&mut self, root: Node) {
        if !self.source.contains(".class") && !self.source.contains(')') {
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
            if inside && node.kind() == "string_literal" {
                let text = self.text_of(node);
                if text.contains('(') {
                    let mut names = super::mentions::names(text);
                    super::mentions::with_accessors(&mut names);
                    self.unit.mentions.extend(names);
                }
                continue;
            }
            let inside = inside || node.kind() == "annotation";
            open.extend(children(node).into_iter().map(|it| (it, inside)));
        }
    }
}

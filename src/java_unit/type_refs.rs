//! Types as they are written.
use super::lower::{child, children, Lower};
use super::{Name, Prim, TypeParam, TypeRef};
use tree_sitter::Node;

/// How many bytes of text the types of the variables of one declaration may stand for.
/// source: a policy value, far over what a person writes: 65,535 fields, the most of a class (JVMS §4.11), of 64 bytes each.
const OF_ONE_DECLARATION: usize = 4 << 20;

impl Lower<'_> {
    /// The type that `node` writes; what is no type reads as [`TypeRef::Inferred`].
    pub(super) fn type_ref(&self, node: Node) -> TypeRef {
        match node.kind() {
            "integral_type" | "floating_point_type" | "boolean_type" | "void_type" => {
                primitive(self.text_of(node))
            }
            "type_identifier" | "identifier" if self.text_of(node) == "var" => TypeRef::Inferred,
            "type_identifier"
            | "identifier"
            | "scoped_type_identifier"
            | "generic_type"
            | "scoped_identifier" => TypeRef::Named(self.segments(node).into()),
            "array_type" => {
                let element = node.child_by_field_name("element");
                let element = element.map_or(TypeRef::Inferred, |it| self.type_ref(it));
                element.array(dimensions(node.child_by_field_name("dimensions")))
            }
            "annotated_type" | "superclass" => self.first_type(node),
            "wildcard" => self.wildcard(node),
            "catch_type" => TypeRef::OneOf(self.types(node)),
            _ => TypeRef::Inferred,
        }
    }

    fn first_type(&self, node: Node) -> TypeRef {
        self.types(node)
            .into_iter()
            .next()
            .unwrap_or(TypeRef::Inferred)
    }

    /// Every type among the children of `node`.
    pub(super) fn types(&self, node: Node) -> Vec<TypeRef> {
        children(node)
            .into_iter()
            .filter(|it| is_type(it.kind()))
            .map(|it| self.type_ref(it))
            .collect()
    }

    fn wildcard(&self, node: Node) -> TypeRef {
        let bound = self.types(node).into_iter().next().map(Box::new);
        match bound {
            Some(bound) if child(node, "super").is_some() => TypeRef::Super(bound),
            bound => TypeRef::Extends(bound),
        }
    }

    fn segments(&self, node: Node) -> Vec<(Name, Vec<TypeRef>)> {
        match node.kind() {
            "type_identifier" | "identifier" => vec![(self.text(node), Vec::new())],
            "generic_type" => {
                let mut found = Vec::new();
                for part in children(node) {
                    if part.kind() == "type_arguments" {
                        if let Some((_, args)) = found.last_mut() {
                            *args = self.types(part);
                        }
                    } else {
                        found = self.segments(part);
                    }
                }
                found
            }
            "scoped_type_identifier" | "scoped_identifier" => children(node)
                .into_iter()
                .flat_map(|it| self.segments(it))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The type arguments that `node` writes before a method name or a class.
    pub(super) fn type_arguments(&self, node: Node) -> Vec<TypeRef> {
        let args = node.child_by_field_name("type_arguments");
        args.map_or_else(Vec::new, |it| self.types(it))
    }

    /// The type of so many variables of one declaration. Each holds it whole, so that one which would take too much is no
    /// type: unlike `var`, it does not take that of the value.
    pub(super) fn type_of_each(&self, node: Node, count: usize) -> TypeRef {
        if node.byte_range().len().saturating_mul(count) > OF_ONE_DECLARATION {
            return TypeRef::Named(Vec::new().into());
        }
        self.type_ref(node)
    }

    pub(super) fn type_params(&self, node: Node) -> Vec<TypeParam> {
        let Some(list) = node.child_by_field_name("type_parameters") else {
            return Vec::new();
        };
        let params = children(list).into_iter();
        params
            .filter(|it| it.kind() == "type_parameter")
            .map(|it| TypeParam {
                name: child(it, "type_identifier")
                    .map_or_else(Name::default, |name| self.text(name)),
                bounds: child(it, "type_bound").map_or_else(Vec::new, |bound| self.types(bound)),
            })
            .collect()
    }
}

/// How many dimensions an array has at most. `javac` refuses one more, and a source of a few kilobytes writes thousands,
/// each a level of the type that the walks of it descend.
/// source: JVMS §4.3.2, "an array type descriptor is valid only if it represents a type with 255 or fewer dimensions".
pub(super) const MOST_DIMENSIONS: usize = 255;

/// How many parameters a method or a constructor has at most: `javac` refuses one more with "too many parameters".
/// source: JVMS §4.3.3, "a method descriptor is valid only if it represents method parameters with a total length of 255 or
/// less, where that length includes the contribution for `this`".
pub(super) const MOST_PARAMS: usize = 255;

/// The number of `[]` in a `dimensions` node.
pub(super) fn dimensions(node: Option<Node>) -> usize {
    let Some(node) = node else {
        return 0;
    };
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .filter(|it| it.kind() == "[")
        .count();
    found.min(MOST_DIMENSIONS)
}

fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "void_type"
            | "type_identifier"
            | "scoped_type_identifier"
            | "generic_type"
            | "array_type"
            | "annotated_type"
            | "wildcard"
    )
}

fn primitive(text: &str) -> TypeRef {
    TypeRef::Prim(match text {
        "boolean" => Prim::Boolean,
        "byte" => Prim::Byte,
        "short" => Prim::Short,
        "char" => Prim::Char,
        "int" => Prim::Int,
        "long" => Prim::Long,
        "float" => Prim::Float,
        "double" => Prim::Double,
        _ => Prim::Void,
    })
}

/// How many type parameters a class has at most before nothing that it says is sure: the type of its `this` has one part for
/// each, and no type of the resolver has more than 256 (`LARGEST` in `java_types/types.rs`).
/// source: a policy value. `javac` 21 accepts some thousands; a type has 13 parts at most over the sources of twelve public
/// applications (1 January 2027).
pub(super) const MOST_OF_A_CLASS: usize = 255;

//! The C# types of the graph: each one with all its partial declarations, its bases and its members (ADR-0069).

use std::collections::{BTreeMap, HashMap, HashSet};

use super::projects::Projects;

pub(super) type TypeId = usize;
pub(super) type MethodId = usize;
pub(super) type PlaceId = usize;

/// A type, once its name is looked up.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Type {
    /// A type of the repository, with its arguments.
    Known(TypeId, Vec<Type>),
    /// A type the repository does not declare, by its simple name; `[]` is an array and `()` a tuple.
    Foreign(String, Vec<Type>),
    /// A type parameter in scope.
    Parameter(String),
    /// Not decided.
    Open,
}

/// Where a name is written: what decides the types it can mean.
#[derive(Debug, Clone, Default)]
pub(super) struct Place {
    pub(super) file: String,
    pub(super) namespace: String,
    /// The types around it, the innermost first.
    pub(super) types: Vec<TypeId>,
}

/// One type of the repository, whatever the number of its declarations.
#[derive(Debug, Default)]
pub(super) struct Declared {
    pub(super) name: String,
    pub(super) label: String,
    /// The node of each declaration, and where its members are written. The first one stands for the type.
    pub(super) nodes: Vec<(String, PlaceId)>,
    pub(super) namespace: String,
    pub(super) project: usize,
    pub(super) generics: Vec<(String, Vec<Type>)>,
    pub(super) bases: Vec<Type>,
    pub(super) values: HashMap<String, Type>,
    pub(super) methods: HashMap<String, Vec<MethodId>>,
    pub(super) nested: HashMap<(String, usize), TypeId>,
    pub(super) constants: HashSet<String>,
    /// The result of a delegate.
    pub(super) returns: Option<Type>,
    /// The parameters of a delegate.
    pub(super) takes: Option<Vec<Type>>,
    pub(super) is_structure: bool,
}

#[derive(Debug, Clone)]
pub(super) struct Given {
    pub(super) name: String,
    pub(super) of: Type,
    pub(super) is_rest: bool,
    pub(super) is_optional: bool,
}

#[derive(Debug)]
pub(super) struct Method {
    pub(super) id: String,
    /// `.new` for a constructor.
    pub(super) name: String,
    pub(super) owner: TypeId,
    pub(super) generics: Vec<(String, Vec<Type>)>,
    /// The receiver of an extension comes first.
    pub(super) parameters: Vec<Given>,
    /// The type an extension method extends.
    pub(super) extends: Option<Type>,
    pub(super) returns: Type,
    pub(super) is_static: bool,
    pub(super) is_override: bool,
    /// Reached from the code of its own type alone.
    pub(super) is_private: bool,
}

/// `using`, as an `Import` node holds it.
#[derive(Debug, Clone)]
pub(super) struct Using {
    pub(super) id: String,
    /// The namespace that holds it, empty for the file.
    pub(super) within: String,
    pub(super) kind: UsingKind,
    pub(super) path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum UsingKind {
    Namespace,
    Static,
    Alias(String),
}

#[derive(Debug, Default)]
pub(super) struct World {
    pub(super) types: Vec<Declared>,
    pub(super) methods: Vec<Method>,
    pub(super) places: Vec<Place>,
    pub(super) projects: Projects,
    /// The types that no other one holds, by namespace, name and number of type parameters.
    pub(super) top: HashMap<(String, String, usize), Vec<TypeId>>,
    /// Each type name of the repository, with its number of type parameters.
    pub(super) names: HashSet<(String, usize)>,
    /// Each namespace, and each one that holds it.
    pub(super) namespaces: HashSet<String>,
    /// The first `Module` node of a namespace, by project.
    pub(super) modules: BTreeMap<(String, usize), String>,
    pub(super) usings: HashMap<String, Vec<Using>>,
    /// The `global using` of each project.
    pub(super) everywhere: HashMap<usize, Vec<Using>>,
    /// The type a node declares.
    pub(super) by_node: HashMap<String, TypeId>,
    /// The place of the members of a node.
    pub(super) place_of_node: HashMap<String, PlaceId>,
    pub(super) extensions: HashMap<String, Vec<MethodId>>,
    /// The method a node declares.
    pub(super) by_method_node: HashMap<String, MethodId>,
    /// The result of each local function, by its node.
    pub(super) functions: HashMap<String, Type>,
    pub(super) method_names: HashSet<String>,
    /// The implicit conversions that a type writes: from what, to what.
    pub(super) conversions: HashMap<TypeId, Vec<(Type, Type)>>,
    /// Each base a declaration writes: the node, the text, and what it names.
    pub(super) written_bases: Vec<(String, String, Type)>,
}

impl World {
    pub(super) fn is_interface(&self, id: TypeId) -> bool {
        self.types[id].label == "Trait"
    }

    /// The place of the code of `node`: that of the nearest type around it, or its file.
    ///
    /// precondition: `load` was given the file of `node`; the place of the first file answers for any other.
    pub(super) fn place_around(&self, node: &str) -> PlaceId {
        let mut within = node;
        while let Some((outer, _)) = within.rsplit_once("::") {
            if let Some(place) = self.place_of_node.get(outer) {
                return *place;
            }
            within = outer;
        }
        0
    }

    /// The type parameters of the method around `node`.
    pub(super) fn generics_around(&self, node: &str) -> Vec<String> {
        let mut within = Some(node);
        while let Some(at) = within {
            if let Some(method) = self.by_method_node.get(at) {
                let generics = &self.methods[*method].generics;
                return scope_of(generics);
            }
            within = at.rsplit_once("::").map(|(outer, _)| outer);
        }
        Vec::new()
    }
}

/// The names of type parameters, with `T?` beside `T` when it must be a structure: only then are they two types.
pub(super) fn scope_of(generics: &[(String, Vec<Type>)]) -> Vec<String> {
    let is_structure = |it: &Type| matches!(it, Type::Foreign(word, _) if word == "struct");
    let words = generics.iter().flat_map(|(name, bounds)| {
        let maybe = bounds.iter().any(is_structure).then(|| format!("{name}?"));
        std::iter::once(name.clone()).chain(maybe)
    });
    words.collect()
}

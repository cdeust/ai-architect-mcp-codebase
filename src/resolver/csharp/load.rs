//! Reads the types, the members and the usings of a graph into a [`World`] (ADR-0069).

use super::projects::Projects;
use super::world::{
    Declared, Given, Method, Place, PlaceId, Type, TypeId, Using, UsingKind, World,
};
use super::written::{Signature, Written};
use crate::graph_store::GraphStore;
use crate::language_provider::extract_file_prefix_or_self;

/// A type node as the graph holds it.
struct TypeRow {
    id: String,
    name: String,
    label: &'static str,
    bases: String,
    signature: Signature,
    /// The result of a delegate.
    returns: Option<Written>,
}

impl World {
    /// precondition: the graph holds the `signature` columns.
    pub(super) fn load(store: &GraphStore, files: &[String]) -> Result<World, String> {
        let mut world = World {
            projects: Projects::load(store)?,
            ..World::default()
        };
        for file in files {
            world.place_of_node.insert(file.clone(), world.places.len());
            world.places.push(Place {
                file: file.clone(),
                ..Place::default()
            });
        }
        world.read_namespaces(store)?;
        world.read_usings(store)?;
        let rows = type_rows(store)?;
        for row in &rows {
            world.add_type(row);
        }
        world.resolve_headers(&rows);
        world.read_members(store)?;
        world.read_methods(store)?;
        Ok(world)
    }

    fn read_namespaces(&mut self, store: &GraphStore) -> Result<(), String> {
        for row in &store.held_rows("MATCH (m:Module) RETURN m.id ORDER BY m.id", Vec::new())? {
            let file = extract_file_prefix_or_self(&row[0]);
            if !file.ends_with(".cs") {
                continue;
            }
            let name = row[0][file.len()..].trim_start_matches("::").to_string();
            let project = self.projects.of(&file);
            self.modules
                .entry((name.clone(), project))
                .or_insert_with(|| row[0].clone());
            let ends = name
                .match_indices('.')
                .map(|(at, _)| at)
                .chain([name.len()]);
            for end in ends {
                self.namespaces.insert(name[..end].to_string());
            }
        }
        Ok(())
    }

    fn read_usings(&mut self, store: &GraphStore) -> Result<(), String> {
        let query = "MATCH (i:Import) WHERE i.language = 'csharp' RETURN i.id, i.path, i.alias ORDER BY i.id";
        for row in &store.held_rows(query, Vec::new())? {
            let file = extract_file_prefix_or_self(&row[0]);
            let rest = row[0][file.len()..].trim_start_matches("::");
            // `{namespace}::using@3:System.Text`, without a namespace at the top of a file.
            let written = rest.split('@').next().unwrap_or(rest);
            let (within, word) = written.rsplit_once("::").unwrap_or(("", written));
            let using = Using {
                id: row[0].clone(),
                within: within.to_string(),
                kind: match word.trim_start_matches("global-") {
                    "using-alias" => UsingKind::Alias(row[2].clone()),
                    "using-static" => UsingKind::Static,
                    _ => UsingKind::Namespace,
                },
                path: row[1].clone(),
            };
            if word.starts_with("global-") {
                let project = self.projects.of(&file);
                self.everywhere.entry(project).or_default().push(using);
            } else {
                self.usings.entry(file).or_default().push(using);
            }
        }
        for (project, paths) in self.projects.usings() {
            let using = |path: &String| Using {
                id: String::new(),
                within: String::new(),
                kind: UsingKind::Namespace,
                path: path.clone(),
            };
            self.everywhere
                .entry(project)
                .or_default()
                .extend(paths.iter().map(using));
        }
        Ok(())
    }

    /// precondition: the rows come in the order of their ids, so that a type comes after the one that holds it.
    fn add_type(&mut self, row: &TypeRow) {
        let file = extract_file_prefix_or_self(&row.id);
        let parent = row.id.rsplit_once("::").map_or("", |(parent, _)| parent);
        let outer = self.by_node.get(parent).copied();
        let around = outer.and(self.place_of_node.get(parent));
        let mut place = match around {
            Some(around) => self.places[*around].clone(),
            None => {
                let namespace = parent.get(file.len()..).unwrap_or("");
                Place {
                    namespace: namespace.trim_start_matches("::").to_string(),
                    file,
                    types: Vec::new(),
                }
            }
        };
        let id = self.known_or_new(row, outer, &place);
        self.types[id].is_structure |= row.signature.is("struct");
        place.types.insert(0, id);
        let at = self.places.len();
        self.places.push(place);
        self.types[id].nodes.push((row.id.clone(), at));
        self.by_node.insert(row.id.clone(), id);
        self.place_of_node.insert(row.id.clone(), at);
    }

    /// The type that `row` declares: another part of a partial one, or a new one.
    fn known_or_new(&mut self, row: &TypeRow, outer: Option<TypeId>, place: &Place) -> TypeId {
        let project = self.projects.of(&place.file);
        let key = (row.name.clone(), row.signature.generics.len());
        self.names.insert(key.clone());
        let known = match outer {
            Some(outer) => self.types[outer].nested.get(&key).copied(),
            None => {
                let all = self
                    .top
                    .get(&(place.namespace.clone(), key.0.clone(), key.1));
                let mut all = all.into_iter().flatten().copied();
                all.find(|it| self.types[*it].project == project)
            }
        };
        if let Some(known) = known {
            return known;
        }
        let id = self.types.len();
        self.types.push(Declared {
            name: row.name.clone(),
            label: row.label.to_string(),
            namespace: place.namespace.clone(),
            project,
            ..Declared::default()
        });
        match outer {
            Some(outer) => {
                self.types[outer].nested.insert(key, id);
            }
            None => {
                let full = (place.namespace.clone(), key.0, key.1);
                self.top.entry(full).or_default().push(id);
            }
        }
        id
    }

    /// The type parameters and the bases, once each type has its place.
    fn resolve_headers(&mut self, rows: &[TypeRow]) {
        for row in rows {
            let id = self.by_node[&row.id];
            if self.types[id].generics.is_empty() {
                let names = row
                    .signature
                    .generics
                    .iter()
                    .map(|it| (it.name.clone(), Vec::new()));
                self.types[id].generics = names.collect();
            }
        }
        for row in rows {
            self.resolve_header(row);
        }
    }

    fn resolve_header(&mut self, row: &TypeRow) {
        let (id, at) = (self.by_node[&row.id], self.place_of_node[&row.id]);
        for written in super::written::split(&row.bases, ',') {
            let of = self.meaning(at, &[], &Written::parse(written));
            self.written_bases
                .push((row.id.clone(), written.to_string(), of.clone()));
            if !self.types[id].bases.contains(&of) {
                self.types[id].bases.push(of);
            }
        }
        if let Some(returns) = &row.returns {
            let takes = row
                .signature
                .parameters
                .iter()
                .map(|it| self.meaning(at, &[], &it.of));
            self.types[id].takes = Some(takes.collect());
            self.types[id].returns = Some(self.meaning(at, &[], returns));
        }
        for (index, generic) in row.signature.generics.iter().enumerate() {
            let bounds: Vec<Type> = generic
                .bounds
                .iter()
                .map(|it| self.meaning(at, &[], it))
                .collect();
            if let Some((_, known)) = self.types[id].generics.get_mut(index) {
                known.extend(bounds);
            }
        }
        if row.signature.is("primary") {
            let method = self.method(
                &row.id,
                (id, at),
                &Signature {
                    generics: Vec::new(),
                    ..row.signature.clone()
                },
                Type::Open,
            );
            self.types[id]
                .methods
                .entry(".new".to_string())
                .or_default()
                .push(self.methods.len());
            self.methods.push(method);
        }
    }

    /// Fields, and the values of an enumeration.
    fn read_members(&mut self, store: &GraphStore) -> Result<(), String> {
        let query =
            "MATCH (f:Field) WHERE f.language = 'csharp' RETURN f.id, f.name, f.type_annotation";
        for row in &store.held_rows(query, Vec::new())? {
            let Some((owner, at)) = self.owner_of(&row[0]) else {
                continue;
            };
            let of = self.meaning(
                at,
                &[],
                &Written::parse(row[2].trim_start_matches("event ")),
            );
            self.types[owner].values.insert(row[1].clone(), of);
        }
        let query = "MATCH (v:Variant) WHERE v.language = 'csharp' RETURN v.id, v.name";
        for row in &store.held_rows(query, Vec::new())? {
            if let Some((owner, _)) = self.owner_of(&row[0]) {
                self.types[owner].constants.insert(row[1].clone());
            }
        }
        Ok(())
    }

    /// The type that holds the member `node`, and the place of its members.
    fn owner_of(&self, node: &str) -> Option<(TypeId, PlaceId)> {
        let (owner, _) = node.rsplit_once("::")?;
        Some((*self.by_node.get(owner)?, *self.place_of_node.get(owner)?))
    }

    fn read_methods(&mut self, store: &GraphStore) -> Result<(), String> {
        let query = "MATCH (m:Method) WHERE m.language = 'csharp' \
                     RETURN m.id, m.name, m.return_type, m.trait_name, m.signature, m.visibility \
                     ORDER BY m.id";
        for row in &store.held_rows(query, Vec::new())? {
            let Some((owner, at)) = self.owner_of(&row[0]) else {
                continue;
            };
            let signature = Signature::parse(&row[4]);
            let own = signature.scope();
            let returns = self.meaning(at, &own, &Written::parse(&row[2]));
            // A member that implements an interface by name is reached through the interface alone.
            let is_explicit = !row[3].is_empty();
            let is = |word: &str| signature.is(word);
            if is("property") || is("event") || is("indexer") {
                if !is_explicit {
                    let name = if is("indexer") { "[]" } else { &row[1] };
                    self.types[owner].values.insert(name.to_string(), returns);
                }
                continue;
            }
            let name = if is("constructor") { ".new" } else { &row[1] };
            let method = Method {
                name: name.to_string(),
                is_private: row[5] == "private" && !is_explicit && !self.is_interface(owner),
                ..self.method(&row[0], (owner, at), &signature, returns)
            };
            if let Some(to) = row[1].strip_prefix("implicit operator ") {
                let from = method
                    .parameters
                    .first()
                    .map_or(Type::Open, |it| it.of.clone());
                let to = self.meaning(at, &own, &Written::parse(to));
                self.conversions.entry(owner).or_default().push((from, to));
            }
            let is_called_by_name = !is("operator") && !is("destructor") && !is("implicit");
            self.add_method(method, &row[1], is_called_by_name && !is_explicit);
        }
        self.read_functions(store)
    }

    /// `written`: the name as the source has it; a method that is not `reached_by_name` is in no list of names.
    fn add_method(&mut self, method: Method, written: &str, reached_by_name: bool) {
        let id = self.methods.len();
        self.by_method_node.insert(method.id.clone(), id);
        if reached_by_name {
            self.method_names.insert(written.to_string());
            if method.extends.is_some() {
                self.extensions
                    .entry(written.to_string())
                    .or_default()
                    .push(id);
            }
            // The runtime calls a static constructor.
            if method.name != ".new" || !method.is_static {
                let named = self.types[method.owner].methods.entry(method.name.clone());
                named.or_default().push(id);
            }
        }
        self.methods.push(method);
    }

    fn method(
        &self,
        id: &str,
        (owner, at): (TypeId, PlaceId),
        signature: &Signature,
        returns: Type,
    ) -> Method {
        let own = signature.scope();
        let meaning = |it: &Written| self.meaning(at, &own, it);
        let receiver = signature.parameters.iter().find(|it| it.is_receiver);
        Method {
            id: id.to_string(),
            name: ".new".to_string(),
            owner,
            generics: signature
                .generics
                .iter()
                .map(|it| (it.name.clone(), it.bounds.iter().map(meaning).collect()))
                .collect(),
            parameters: signature
                .parameters
                .iter()
                .map(|it| Given {
                    name: it.name.clone(),
                    of: meaning(&it.of),
                    is_rest: it.is_rest,
                    is_optional: it.is_optional,
                })
                .collect(),
            extends: receiver.map(|it| meaning(&it.of)),
            returns,
            is_static: signature.is("static"),
            is_override: signature.is("override"),
            is_private: false,
        }
    }

    /// Local functions, and the entry point of top-level statements.
    fn read_functions(&mut self, store: &GraphStore) -> Result<(), String> {
        let query = "MATCH (f:Function) WHERE f.language = 'csharp' RETURN f.id, f.return_type";
        for row in &store.held_rows(query, Vec::new())? {
            let place = self.place_around(&row[0]);
            let own = self.generics_around(&row[0]);
            let returns = self.meaning(place, &own, &Written::parse(&row[1]));
            self.functions.insert(row[0].clone(), returns);
        }
        Ok(())
    }
}

fn type_rows(store: &GraphStore) -> Result<Vec<TypeRow>, String> {
    let mut rows = Vec::new();
    for label in ["Struct", "Trait", "Enum"] {
        let query = format!("MATCH (t:{label}) WHERE t.language = 'csharp' RETURN t.id, t.name, t.bases, t.signature");
        for row in &store.held_rows(&query, Vec::new())? {
            rows.push(TypeRow {
                id: row[0].clone(),
                name: row[1].clone(),
                label,
                // `enum E : byte` names what holds the values, not a base.
                bases: if label == "Enum" {
                    String::new()
                } else {
                    row[2].clone()
                },
                signature: Signature::parse(&row[3]),
                returns: None,
            });
        }
    }
    let query =
        "MATCH (t:TypeAlias) WHERE t.language = 'csharp' RETURN t.id, t.name, t.target_type";
    for row in &store.held_rows(query, Vec::new())? {
        // `delegate <T>(T it)Task<int>`: the result follows the parameters.
        let written = row[2].trim_start_matches("delegate ");
        let end = end_of_parameters(written);
        rows.push(TypeRow {
            id: row[0].clone(),
            name: row[1].clone(),
            label: "TypeAlias",
            bases: String::new(),
            signature: Signature::parse(&written[..end]),
            returns: Some(Written::parse(&written[end..])),
        });
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(rows)
}

/// The byte after the parenthesis that closes the parameters of a signature.
fn end_of_parameters(signature: &str) -> usize {
    let mut depth = 0i32;
    for (at, c) in signature.char_indices() {
        match c {
            '(' | '<' => depth += 1,
            ')' | '>' => depth -= 1,
            _ => {}
        }
        if c == ')' && depth == 0 {
            return at + 1;
        }
    }
    signature.len()
}

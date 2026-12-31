//! The edges of what a declaration writes: its usings, its bases, the types it names (ADR-0069).

use super::world::{PlaceId, Type, TypeId, Using, UsingKind, World};
use super::written::Written;
use super::{count, Count, Outcome};
use crate::ambiguity_policy::{confidence_for, resolution_label, Evidence};
use crate::graph_store::{is_known_rel_table, GraphStore};
use crate::resolver::retract_edges::{
    METHOD_DECLARED_EXTENDS, METHOD_DECLARED_IMPLEMENTS, METHOD_TYPE_ANNOTATION,
    METHOD_TYPE_REFERENCE,
};
use crate::resolver::{EdgeBuffer, EXTERNAL_UNRESOLVED_REASON};

/// The confidence of a base that the rules of the language decide, as `resolver::implements` gives a declared one.
const DECLARED: f64 = 0.95;

/// The confidence of a type named in a declaration, as in `resolver::uses`.
const NAMED: f64 = 0.9;

const NOT_DECIDED: &str = "the C# rules leave more than one type";

/// `using N;` leads to the namespace, in each project that declares it; `using static T;` and an alias to the type.
pub(super) fn imports(
    store: &GraphStore,
    world: &World,
    buf: &mut EdgeBuffer,
    counted: &mut Count,
) -> Result<(), String> {
    let method = resolution_label(Evidence::ImportMatch);
    let confidence = confidence_for(Evidence::ImportMatch);
    let mut resolved = Vec::new();
    let written = world
        .usings
        .values()
        .chain(world.everywhere.values())
        .flatten();
    // A project file writes a using without a node.
    let mut written: Vec<_> = written.filter(|it| !it.id.is_empty()).collect();
    written.sort_by(|a, b| a.id.cmp(&b.id));
    for using in written {
        let place = world.place_around(&using.id);
        let file = &world.places[place].file;
        let (targets, why) = targets_of(world, place, using);
        for (label, target) in &targets {
            buf.add(
                &format!("Imports_File_{label}"),
                file,
                target,
                confidence,
                method,
            );
        }
        let outcome = if targets.is_empty() {
            Err(why.to_string())
        } else {
            Ok(())
        };
        if outcome.is_ok() {
            resolved.push(using.id.as_str());
        }
        count(counted, ("Imports", &using.id, &using.path), outcome);
    }
    store.mark_nodes_resolved("Import", &resolved)
}

/// The nodes that a using brings, and why there is none.
fn targets_of<'w>(
    world: &'w World,
    place: PlaceId,
    using: &Using,
) -> (Vec<(&'w str, &'w str)>, &'static str) {
    let mut targets = Vec::new();
    let mut why = EXTERNAL_UNRESOLVED_REASON;
    if using.kind != UsingKind::Static {
        let full = world.namespace_from(&using.within, &using.path);
        let modules = full.iter().flat_map(|it| world.modules_of(it));
        targets.extend(modules.map(|it| ("Module", it)));
    }
    if targets.is_empty() && using.kind != UsingKind::Namespace {
        match world.target_of(place, using) {
            Type::Known(id, _) => targets.extend(nodes(world, id)),
            Type::Open => why = NOT_DECIDED,
            _ => {}
        }
    }
    (targets, why)
}

/// Each declaration of the type: a partial one has several.
fn nodes(world: &World, id: TypeId) -> impl Iterator<Item = (&str, &str)> {
    let declared = &world.types[id];
    declared
        .nodes
        .iter()
        .map(|(node, _)| (declared.label.as_str(), node.as_str()))
}

/// The bases that each declaration writes.
pub(super) fn bases(world: &World, buf: &mut EdgeBuffer, outcome: &mut Outcome) {
    for (node, written, of) in &world.written_bases {
        let own = &world.types[world.by_node[node]];
        let target = match of {
            Type::Known(id, _) => Some(*id),
            _ => None,
        };
        let to_interface = target.is_some_and(|it| world.types[it].label == "Trait");
        let (kind, counted, method) = match to_interface && own.label != "Trait" {
            true => (
                "Implements",
                &mut outcome.implements,
                METHOD_DECLARED_IMPLEMENTS,
            ),
            false => ("Extends", &mut outcome.extends, METHOD_DECLARED_EXTENDS),
        };
        let result = match target {
            Some(id) => linked(
                buf,
                (kind, &own.label, node),
                nodes(world, id),
                (DECLARED, method),
            ),
            None => Err(reason(of).to_string()),
        };
        count(counted, (kind, node, written), result);
    }
}

fn reason(of: &Type) -> &'static str {
    match of {
        Type::Open => NOT_DECIDED,
        _ => EXTERNAL_UNRESOLVED_REASON,
    }
}

/// Adds `{kind}_{label}_{target}` from `node` to each target; `Err` when the schema has no such table.
fn linked<'w>(
    buf: &mut EdgeBuffer,
    (kind, label, node): (&str, &str, &str),
    targets: impl Iterator<Item = (&'w str, &'w str)>,
    (confidence, method): (f64, &str),
) -> Result<(), String> {
    let mut missing = None;
    for (target, id) in targets {
        let table = format!("{kind}_{label}_{target}");
        if is_known_rel_table(&table) {
            buf.add(&table, node, id, confidence, method);
        } else {
            missing = Some(table);
        }
    }
    missing.map_or(Ok(()), |table| Err(format!("no_rel_table_for_{table}")))
}

/// The types that a field holds and that a member returns.
pub(super) fn uses(
    store: &GraphStore,
    world: &World,
    buf: &mut EdgeBuffer,
    counted: &mut Count,
) -> Result<(), String> {
    for (label, column, method) in [
        ("Field", "type_annotation", METHOD_TYPE_ANNOTATION),
        ("Method", "return_type", METHOD_TYPE_REFERENCE),
        ("Function", "return_type", METHOD_TYPE_REFERENCE),
    ] {
        let query = format!(
            "MATCH (n:{label}) WHERE n.language = 'csharp' RETURN n.id, n.{column} ORDER BY n.id"
        );
        for row in &store.held_rows(&query, Vec::new())? {
            let (node, text) = (&row[0], row[1].trim_start_matches("event "));
            let place = world.place_around(node);
            let own = world.generics_around(node);
            let mut named = Vec::new();
            let whole = Written::parse(text);
            simple_names(&whole, &mut named);
            for written in named {
                let of = world.meaning(place, &own, written);
                let target = match &of {
                    Type::Known(id, _) => *id,
                    // A type parameter and a keyword name no declaration.
                    Type::Parameter(_) => continue,
                    Type::Foreign(name, _) if super::names::is_keyword(name) => continue,
                    _ => {
                        count(counted, ("Uses", node, text), Err(reason(&of).to_string()));
                        continue;
                    }
                };
                let outcome = linked(
                    buf,
                    ("Uses", label, node),
                    nodes(world, target),
                    (NAMED, method),
                );
                count(counted, ("Uses", node, text), outcome);
            }
        }
    }
    Ok(())
}

/// Each named type that `written` holds: itself, and those of its arguments.
fn simple_names<'w>(written: &'w Written, found: &mut Vec<&'w Written>) {
    match written {
        Written::Named(parts) => {
            found.push(written);
            for (_, arguments) in parts {
                arguments.iter().for_each(|it| simple_names(it, found));
            }
        }
        Written::Array(of) | Written::Nullable(of) => simple_names(of, found),
        Written::Tuple(all) => all.iter().for_each(|it| simple_names(it, found)),
        Written::Unknown => {}
    }
}

impl World {
    /// The full name of the namespace that `written` names inside the namespace `within`.
    pub(super) fn namespace_from(&self, within: &str, written: &str) -> Option<String> {
        let around = super::names::holders(within)
            .into_iter()
            .map(|it| match it.is_empty() {
                true => written.to_string(),
                false => format!("{it}.{written}"),
            });
        let mut around = around;
        around.find(|it| self.namespaces.contains(it))
    }

    /// The first `Module` node of the namespace in each project that declares it.
    pub(super) fn modules_of(&self, namespace: &str) -> impl Iterator<Item = &str> {
        let all = self
            .modules
            .range((namespace.to_string(), 0)..=(namespace.to_string(), usize::MAX));
        all.map(|(_, node)| node.as_str())
    }
}

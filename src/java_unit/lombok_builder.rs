//! The builder classes of Lombok (`@Builder`, `@SuperBuilder`).
use super::generated::method;
use super::lombok::{capitalized, with_parameters, Annotations, Read, MOST_OF_A_CLASS};
use super::lower::{children, Lower, Place};
use super::{Method, Mods, Name, TypeDecl, TypeId, TypeKind, TypeParam, TypeRef};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

/// What one annotation asks for.
struct Asked<'a> {
    marks: &'a Annotations,
    annotation: &'static str,
    /// What `build()` returns, and its simple name.
    built: TypeRef,
    name: String,
    params: Vec<TypeParam>,
    parts: Vec<Part>,
}

/// One value that the builder takes.
struct Part {
    name: Name,
    ty: TypeRef,
    /// `@Singular`: the name of the method that adds one element, "" where Lombok derives it.
    singular: Option<String>,
}

pub(super) fn apply(
    lower: &mut Lower,
    id: TypeId,
    (marks, read): (&Annotations, &[Read]),
    node: Node,
) {
    let annotation = ["Builder", "SuperBuilder"]
        .into_iter()
        .find(|it| marks.has(it));
    if let Some(annotation) = annotation {
        let decl = &lower.unit.types[id as usize];
        let part = |name: &Name, ty: &TypeRef, marks: Option<&Annotations>| Part {
            name: name.clone(),
            ty: ty.clone(),
            singular: marks.and_then(singular),
        };
        let parts = if decl.kind == TypeKind::Record {
            let fields = decl.fields.iter().filter(|it| it.mods.has(Mods::GENERATED));
            fields.map(|it| part(&it.name, &it.ty, None)).collect()
        } else {
            let fields = read.iter().filter(|it| !it.is_static);
            fields
                .map(|it| {
                    let name = it.base(marks).map_or_else(|| it.name.clone(), Into::into);
                    part(&name, &it.ty, Some(&it.marks))
                })
                .collect()
        };
        let asked = Asked {
            marks,
            annotation,
            built: lower.own_type(id),
            name: decl.name.to_string(),
            params: decl.params.clone(),
            parts,
        };
        write(lower, id, &asked);
    }
    for member in node
        .child_by_field_name("body")
        .map_or_else(Vec::new, children)
    {
        on_member(lower, id, member);
    }
}

/// `@Builder` on a constructor or on a static method: its parameters are the parts.
fn on_member(lower: &mut Lower, id: TypeId, node: Node) {
    let is_constructor = node.kind() == "constructor_declaration";
    if !is_constructor && node.kind() != "method_declaration" {
        return;
    }
    let marks = lower.annotations(node);
    if !marks.has("Builder") {
        return;
    }
    let built = if is_constructor {
        lower.own_type(id)
    } else {
        let ty = node.child_by_field_name("type");
        ty.map_or(TypeRef::Inferred, |it| lower.type_ref(it))
    };
    let name = match &built {
        TypeRef::Named(parts) => parts.last().map(|it| it.0.to_string()),
        _ => None,
    };
    let list = node.child_by_field_name("parameters");
    let list = list.map_or_else(Vec::new, children);
    let written = list
        .into_iter()
        .filter(|it| it.kind() == "formal_parameter");
    let parts: Vec<Part> = lower
        .params(node)
        .0
        .into_iter()
        .zip(written)
        .map(|((name, ty), it)| Part {
            name,
            ty,
            singular: singular(&lower.annotations(it)),
        })
        .collect();
    let params = if is_constructor {
        let size = |it: &TypeDecl| it.params.iter().map(TypeParam::size).sum();
        if !lower.may_copy(id, size) {
            return;
        }
        lower.unit.types[id as usize].params.clone()
    } else {
        lower.type_params(node)
    };
    let asked = Asked {
        marks: &marks,
        annotation: "Builder",
        built,
        name: name.unwrap_or_default(),
        params,
        parts,
    };
    write(lower, id, &asked);
}

fn singular(marks: &Annotations) -> Option<String> {
    let args = marks.get("Singular")?;
    let written = args.split('"').nth(1).unwrap_or_default();
    Some(written.to_owned())
}

impl Lower<'_> {
    /// Marks the methods of these names that the source declares: the code of Lombok calls them.
    fn mark_written(&mut self, id: TypeId, names: &HashSet<Name>) {
        let methods = &mut self.unit.types[id as usize].methods;
        // Each `@Builder` of a class may ask the same builder.
        let unmarked = self.unmarked.entry(id).or_insert_with(|| {
            let mut all: HashMap<Name, Vec<usize>> = HashMap::new();
            let written = methods.iter().enumerate();
            for (index, it) in written.filter(|it| !it.1.mods.has(Mods::GENERATED)) {
                all.entry(it.name.clone()).or_default().push(index);
            }
            all
        });
        for index in names.iter().filter_map(|it| unmarked.remove(it)).flatten() {
            methods[index].mods = methods[index].mods.with(Mods::MARKED);
        }
    }
}

/// Writes the builder class, and the method that gives one.
fn write(lower: &mut Lower, id: TypeId, asked: &Asked) {
    // Each setter may have the same prefix.
    if asked.marks.length().saturating_mul(asked.parts.len()) > MOST_OF_A_CLASS {
        let mods = &mut lower.unit.types[id as usize].mods;
        *mods = mods.with(Mods::BROKEN);
        return;
    }
    let text = |name| asked.marks.text(asked.annotation, name);
    let class =
        text("builderClassName").map_or_else(|| asked.name.clone() + "Builder", str::to_owned);
    let is_super = asked.annotation == "SuperBuilder";
    let builder = builder_class(lower, id, asked, &class);
    let more = [TypeRef::Extends(None), TypeRef::Extends(None)];
    let more = if is_super { &more[..] } else { &[] };
    let ty = with_parameters(&class.as_str().into(), &asked.params, more);
    let start = text("builderMethodName").unwrap_or("builder");
    if !start.is_empty() {
        let mut found = method(start, Vec::new(), ty.clone());
        found.mods = found.mods.with(Mods::STATIC);
        found.type_params = asked.params.clone();
        lower.add_generated(id, found);
    }
    let copies = asked.marks.is_set(asked.annotation, "toBuilder");
    if copies {
        lower.add_generated(id, method("toBuilder", Vec::new(), ty.clone()));
    }
    let own = if is_super { TypeRef::named("B") } else { ty };
    let prefix = text("setterPrefix").unwrap_or_default();
    if is_super {
        lower.add_generated(builder, method("self", Vec::new(), own.clone()));
    }
    let parts = asked.parts.iter();
    let setters: Vec<Method> = parts.flat_map(|it| setters(it, &own, prefix)).collect();
    if copies {
        // `toBuilder()` gives each value to the new builder.
        let names = setters.iter().map(|it| it.name.clone()).collect();
        lower.mark_written(builder, &names);
    }
    for found in setters {
        lower.add_generated(builder, found);
    }
    let built = if is_super {
        TypeRef::named("C")
    } else {
        asked.built.clone()
    };
    let end = text("buildMethodName").unwrap_or("build");
    lower.add_generated(builder, method(end, Vec::new(), built));
    let string = TypeRef::qualified("java.lang.String");
    lower.add_generated(builder, method("toString", Vec::new(), string));
}

fn setters(part: &Part, own: &TypeRef, prefix: &str) -> Vec<Method> {
    let named = |name: &str| match prefix {
        "" => name.to_owned(),
        prefix => prefix.to_owned() + &capitalized(name),
    };
    let whole = vec![(part.name.clone(), part.ty.clone())];
    let mut found = vec![method(&named(&part.name), whole, own.clone())];
    let Some(singular) = &part.singular else {
        return found;
    };
    let singular = match singular.as_str() {
        "" => part.name.strip_suffix('s').unwrap_or(&part.name).to_owned(),
        written => written.to_owned(),
    };
    let args = match &part.ty {
        TypeRef::Named(parts) => parts.last().map_or_else(Vec::new, |it| it.1.clone()),
        _ => Vec::new(),
    };
    let one = args.into_iter().map(|ty| ("value".into(), ty)).collect();
    found.push(method(&named(&singular), one, own.clone()));
    let clear = "clear".to_owned() + &capitalized(&part.name);
    found.push(method(&clear, Vec::new(), own.clone()));
    found
}

/// The nested class of that name, which the source may have begun.
fn builder_class(lower: &mut Lower, id: TypeId, asked: &Asked, name: &str) -> TypeId {
    if let Some(written) = lower.members.get(&(id, name.into())) {
        return *written;
    }
    let before = std::mem::replace(
        &mut lower.place,
        Place {
            of: Some(id),
            method: None,
        },
    );
    let mut decl = lower.empty_type(name.into(), TypeKind::Class);
    lower.place = before;
    decl.mods = Mods::PUBLIC.with(Mods::STATIC).with(Mods::GENERATED);
    decl.params = asked.params.clone();
    if asked.annotation == "SuperBuilder" {
        let own = TypeRef::Named(vec![(
            name.into(),
            vec![TypeRef::named("C"), TypeRef::named("B")],
        )]);
        decl.params.push(TypeParam {
            name: "C".into(),
            bounds: vec![asked.built.clone()],
        });
        decl.params.push(TypeParam {
            name: "B".into(),
            bounds: vec![own],
        });
        decl.extends = parent_builder(&lower.unit.types[id as usize].extends);
    }
    lower.push_type(decl)
}

/// `Parent.ParentBuilder<C, B>` for a class that extends `Parent`.
fn parent_builder(extends: &[TypeRef]) -> Vec<TypeRef> {
    let Some(TypeRef::Named(parts)) = extends.first() else {
        return Vec::new();
    };
    let Some((last, _)) = parts.last() else {
        return Vec::new();
    };
    let args = vec![TypeRef::named("C"), TypeRef::named("B")];
    let mut path: Vec<_> = parts.iter().map(|it| (it.0.clone(), Vec::new())).collect();
    path.push((format!("{last}Builder").into(), args));
    vec![TypeRef::Named(path)]
}

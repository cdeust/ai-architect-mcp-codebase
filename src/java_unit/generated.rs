//! The members that the language itself declares without source: the accessors and the canonical constructor of a record
//! (JLS §8.10.3 and §8.10.4), `values()` and `valueOf(String)` of an enum (JLS §8.9.3).
use super::{Field, Method, Mods, Name, Prim, TypeDecl, TypeKind, TypeRef, Unit, CONSTRUCTOR};
use std::collections::HashSet;

pub(super) fn complete(unit: &mut Unit) {
    for decl in &mut unit.types {
        match decl.kind {
            TypeKind::Record => record(decl),
            TypeKind::Enum => enumeration(decl),
            _ => {}
        }
    }
}

/// A public method without source.
pub(super) fn method(name: &str, params: Vec<(Name, TypeRef)>, result: TypeRef) -> Method {
    Method {
        name: name.into(),
        mods: Mods::PUBLIC.with(Mods::GENERATED),
        node: None,
        type_params: Vec::new(),
        result,
        params,
        body: None,
    }
}

pub(super) fn constructor(params: Vec<(Name, TypeRef)>) -> Method {
    method(CONSTRUCTOR, params, TypeRef::Prim(Prim::Void))
}

fn record(decl: &mut TypeDecl) {
    let is_component = |it: &&Field| it.mods.has(Mods::GENERATED);
    let components: Vec<Field> = decl.fields.iter().filter(is_component).cloned().collect();
    let bare = decl.methods.iter().filter(|it| it.params.is_empty());
    let mut written: HashSet<Name> = bare.map(|it| it.name.clone()).collect();
    for it in components
        .iter()
        .filter(|it| written.insert(it.name.clone()))
    {
        let accessor = method(&it.name, Vec::new(), it.ty.clone());
        decl.methods.push(accessor);
    }
    let types: Vec<&TypeRef> = components.iter().map(|it| &it.ty).collect();
    let canonical = |method: &Method| {
        method.name.as_ref() == CONSTRUCTOR
            && method
                .params
                .iter()
                .map(|it| &it.1)
                .eq(types.iter().copied())
    };
    if !decl.methods.iter().any(canonical) {
        let varargs = components
            .last()
            .is_some_and(|it| it.mods.has(Mods::VARARGS));
        let params = components.iter().map(|it| (it.name.clone(), it.ty.clone()));
        let mut found = constructor(params.collect());
        found.mods = found.mods.when(varargs, Mods::VARARGS);
        decl.methods.push(found);
    }
}

fn enumeration(decl: &mut TypeDecl) {
    let own = TypeRef::named(decl.name.clone());
    let mut values = method("values", Vec::new(), own.clone().array(1));
    let name = ("name".into(), TypeRef::qualified("java.lang.String"));
    let mut value_of = method("valueOf", vec![name], own);
    values.mods = values.mods.with(Mods::STATIC);
    value_of.mods = value_of.mods.with(Mods::STATIC);
    decl.methods.extend([values, value_of]);
}

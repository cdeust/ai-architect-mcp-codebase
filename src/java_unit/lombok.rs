//! The members that Lombok writes, from the annotations that the source shows. Lombok is a compiler plugin: a program
//! calls `getName()` where no source declares it, and the type of that call decides the next one. Each such member is
//! marked as generated, so that no answer ever gives it a source.
//! source: projectlombok.org/features, read as of Lombok 1.18 (GetterSetter, Constructor, Data, Value, Builder, With,
//! Log, Accessors, EqualsAndHashCode, ToString, Delegate).
use super::generated::{constructor, method};
use super::lower::{child, children, fields, Lower};
use super::type_refs::{dimensions, MOST_PARAMS};
use super::{Field, Method, Mods, Name, Prim, TypeId, TypeKind, TypeParam, TypeRef, CONSTRUCTOR};
use std::rc::Rc;
use tree_sitter::Node;

/// The annotations of Lombok on one declaration, each with the text of its arguments.
#[derive(Debug, Default, Clone)]
pub(super) struct Annotations(Vec<(String, String)>);

impl Annotations {
    pub(super) fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub(super) fn get(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|it| it.0 == name)?;
        Some(&found.1)
    }

    pub(super) fn any(&self, names: &[&str]) -> bool {
        names.iter().any(|it| self.has(it))
    }

    /// `name = "value"` among the arguments of `annotation`.
    pub(super) fn text(&self, annotation: &str, name: &str) -> Option<&str> {
        let (_, rest) = self.get(annotation)?.split_once(name)?;
        let rest = rest.trim_start().strip_prefix('=')?;
        rest.trim_start().strip_prefix('"')?.split('"').next()
    }

    pub(super) fn length(&self) -> usize {
        self.0.iter().map(|it| it.0.len() + it.1.len()).sum()
    }

    /// The strings of `name = {"a", "b"}`, or of `name = "a"`.
    fn texts(&self, annotation: &str, name: &str) -> Vec<&str> {
        let written = self.get(annotation).and_then(|it| it.split_once(name));
        let value = written.and_then(|it| it.1.trim_start().strip_prefix('='));
        let Some(value) = value.map(str::trim_start) else {
            return Vec::new();
        };
        match value.strip_prefix('{') {
            Some(list) => {
                let list = list.split('}').next().unwrap_or_default();
                list.split('"').skip(1).step_by(2).collect()
            }
            None => value.split('"').skip(1).take(1).collect(),
        }
    }

    pub(super) fn is_set(&self, annotation: &str, name: &str) -> bool {
        self.get(annotation).is_some_and(|args| {
            let rest = args.split_once(name).map(|it| it.1.trim_start());
            let value = rest.and_then(|it| it.strip_prefix('='));
            value.is_some_and(|it| it.trim_start().starts_with("true"))
        })
    }

    /// Whether every field without `@NonFinal` becomes final.
    fn makes_final(&self) -> bool {
        self.has("Value") || self.is_set("FieldDefaults", "makeFinal")
    }

    fn refuses(&self, annotation: &str) -> bool {
        self.get(annotation).is_some_and(|it| it.contains("NONE"))
    }
}

/// One instance or static field as Lombok reads it.
pub(super) struct Read {
    pub(super) name: Name,
    pub(super) ty: TypeRef,
    pub(super) marks: Rc<Annotations>,
    pub(super) is_static: bool,
    is_final: bool,
    has_value: bool,
}

impl Read {
    /// Whether the constructor of every field takes it (Constructor: "initialized final fields are skipped").
    pub(super) fn is_a_parameter(&self, on_type: &Annotations) -> bool {
        let is_final = self.is_final || on_type.makes_final();
        !(self.is_static || is_final && self.has_value)
    }

    /// The name without the prefix that `@Accessors` gives, and nothing for a field that has none of those prefixes,
    /// which then gets no accessor.
    pub(super) fn base(&self, on_type: &Annotations) -> Option<String> {
        let own = self.marks.texts("Accessors", "prefix");
        let all = if own.is_empty() {
            on_type.texts("Accessors", "prefix")
        } else {
            own
        };
        if all.is_empty() {
            return Some(self.name.to_string());
        }
        all.into_iter().find_map(|prefix| {
            let rest = self.name.strip_prefix(prefix)?;
            let ends_a_word = !prefix.ends_with(char::is_alphabetic);
            let mut letters = rest.chars();
            let first = letters.next()?;
            let is_whole = ends_a_word || !first.is_lowercase();
            is_whole.then(|| first.to_lowercase().collect::<String>() + letters.as_str())
        })
    }
}

/// How many bytes of arguments the members of a file may ask, all its classes and builders together. A class that asks for
/// more is one whose members are not all known.
/// source: a policy value: a thousand times what a class of 300 fields under annotations of 200 bytes asks.
const MOST_ASKED: usize = 64 << 20;
/// How many type parameters a generated method may give back, as each holds all of them. source: a policy value; the
/// methods of `java.util.Map.of`, the widest of the API, have two.
const MOST_PARAMETERS: usize = 64;

/// Adds to the type `id`, which `node` declares, the members that its annotations write.
pub(super) fn apply(lower: &mut Lower, id: TypeId, node: Node) {
    if !lower.imported.any_of_lombok && !lower.imported.in_full {
        return;
    }
    let marks = lower.annotations(node);
    let read = lower.read_fields(node);
    // Each field asks the arguments of its annotations and of those of its class.
    let of_class = marks.length();
    let asked = read.iter().map(|it| it.marks.length() + of_class);
    let asked = asked.sum::<usize>();
    if read.iter().any(|it| it.marks.has("Delegate")) {
        lower.mark_broken(id);
    }
    if !lower.may_ask(id, asked) {
        return;
    }
    let writes = |it: &Annotations| it.any(&["Getter", "Setter", "Data", "Value", "With"]);
    if writes(&marks) || read.iter().any(|it| writes(&it.marks)) {
        let mods = &mut lower.unit.types[id as usize].mods;
        *mods = mods.with(Mods::LOMBOK);
    }
    if lower.unit.types[id as usize].kind != TypeKind::Record {
        accessors(lower, id, &marks, &read);
        constructors(lower, id, &marks, &read);
    }
    object_methods(lower, id, &marks);
    logger(lower, id, &marks);
    super::lombok_builder::apply(lower, id, (&marks, &read), node);
    super::lombok_calls::mark(lower, id, node, &marks, &read);
}

impl Lower<'_> {
    pub(super) fn annotations(&self, node: Node) -> Annotations {
        let list = child(node, "modifiers").map_or_else(Vec::new, children);
        let mut found = Vec::new();
        for it in list {
            let name = self.field_text(it, "name");
            if let Some(name) = self.lombok_name(&name) {
                found.push((name, self.field_text(it, "arguments").to_string()));
            }
        }
        Annotations(found)
    }

    /// The simple name of an annotation that this file takes from Lombok.
    pub(super) fn lombok_name(&self, written: &str) -> Option<String> {
        let simple = written.rsplit('.').next().unwrap_or(written);
        let first = written.split('.').next().unwrap_or(written);
        let imported = self.imported.all_of_lombok || self.imported.of_lombok.contains(first);
        (imported || written.starts_with("lombok.")).then(|| simple.to_owned())
    }

    fn read_fields(&self, node: Node) -> Vec<Read> {
        let Some(body) = node.child_by_field_name("body") else {
            return Vec::new();
        };
        let mut members = children(body);
        if let Some(more) = child(body, "enum_body_declarations") {
            members.extend(children(more));
        }
        let mut found = Vec::new();
        for it in members {
            if it.kind() != "field_declaration" {
                continue;
            }
            let marks = Rc::new(self.annotations(it));
            let mods = child(it, "modifiers");
            let has = |word| mods.is_some_and(|it| child(it, word).is_some());
            let ty = it.child_by_field_name("type");
            let variables = fields(it, "declarator");
            let ty = ty.map_or(TypeRef::Inferred, |ty| {
                self.type_of_each(ty, variables.len())
            });
            for variable in variables {
                found.push(Read {
                    name: self.field_text(variable, "name"),
                    ty: ty
                        .clone()
                        .array(dimensions(variable.child_by_field_name("dimensions"))),
                    marks: marks.clone(),
                    is_static: has("static"),
                    is_final: has("final"),
                    has_value: variable.child_by_field_name("value").is_some(),
                });
            }
        }
        found
    }

    /// Adds `method` unless the source declares one of that name (GetterSetter: "no method is generated if any method
    /// already exists with the same name, case insensitive").
    pub(super) fn add_generated(&mut self, id: TypeId, method: Method) {
        let params = method.params.iter().map(|it| 1 + it.1.size());
        let bounds = method.type_params.iter().map(TypeParam::size);
        let size = method.result.size() + params.chain(bounds).sum::<usize>();
        if !self.may_copy(id, |_| size) {
            return;
        }
        let methods = &mut self.unit.types[id as usize].methods;
        let written = self.written.entry(id).or_insert_with(|| {
            let methods = methods.iter().filter(|it| !it.mods.has(Mods::GENERATED));
            methods.map(|it| it.name.to_ascii_lowercase()).collect()
        });
        if written.contains(&method.name.to_ascii_lowercase()) {
            return;
        }
        // Lombok asks the methods that are already there, its own among them: two `@Builder` may share one builder.
        let generated = (id, method.name.clone(), method.params.len());
        if self.generated.insert(generated) {
            methods.push(method);
        }
    }

    pub(super) fn mark_broken(&mut self, id: TypeId) {
        let mods = &mut self.unit.types[id as usize].mods;
        *mods = mods.with(Mods::BROKEN);
    }

    /// Whether the members of `id` may ask as many bytes more of the arguments of annotations.
    pub(super) fn may_ask(&mut self, id: TypeId, bytes: usize) -> bool {
        self.asked = self.asked.saturating_add(bytes);
        let may = self.asked <= MOST_ASKED;
        if !may {
            self.mark_broken(id);
        }
        may
    }

    /// The type `id` with its own parameters as arguments.
    pub(super) fn own_type(&self, id: TypeId) -> TypeRef {
        let decl = &self.unit.types[id as usize];
        with_parameters(&decl.name, &decl.params, &[])
    }
}

/// The type of this name with these parameters as its arguments, and `more` after them.
pub(super) fn with_parameters(name: &Name, params: &[TypeParam], more: &[TypeRef]) -> TypeRef {
    if params.len() > MOST_PARAMETERS {
        return TypeRef::Inferred;
    }
    let args = params.iter().map(|it| TypeRef::named(&it.name));
    TypeRef::Named(vec![(
        name.clone(),
        args.chain(more.iter().cloned()).collect(),
    )])
}

fn accessors(lower: &mut Lower, id: TypeId, marks: &Annotations, read: &[Read]) {
    let own = lower.own_type(id);
    let all_get = marks.any(&["Getter", "Data", "Value"]) && !marks.refuses("Getter");
    let all_set = marks.any(&["Setter", "Data"]) && !marks.refuses("Setter");
    let all_final = marks.makes_final();
    for it in read {
        let level = |name| {
            // What the field does not say, its class does.
            let own = it.marks.get("Accessors");
            if own.is_some_and(|it| it.contains(name)) {
                it.marks.is_set("Accessors", name)
            } else {
                marks.is_set("Accessors", name)
            }
        };
        let (fluent, chain) = (level("fluent"), level("chain"));
        let Some(base) = it.base(marks) else {
            continue;
        };
        let named = |prefix, fluent| prefixed(prefix, (&base, is_boolean(it)), fluent);
        let on_type = !it.is_static && !it.name.starts_with('$');
        if (it.marks.has("Getter") || all_get && on_type) && !it.marks.refuses("Getter") {
            let name = named(if is_boolean(it) { "is" } else { "get" }, fluent);
            let mut found = method(&name, Vec::new(), it.ty.clone());
            found.mods = found.mods.when(it.is_static, Mods::STATIC);
            lower.add_generated(id, found);
        }
        let settable = !it.is_final && !all_final;
        if (it.marks.has("Setter") || all_set && on_type) && settable && !it.marks.refuses("Setter")
        {
            let result = if chain || fluent {
                own.clone()
            } else {
                TypeRef::Prim(Prim::Void)
            };
            let name = named("set", fluent);
            let mut found = method(&name, vec![(it.name.clone(), it.ty.clone())], result);
            found.mods = found.mods.when(it.is_static, Mods::STATIC);
            lower.add_generated(id, found);
        }
        if (it.marks.has("With") || marks.has("With")) && on_type {
            let name = named("with", false);
            let param = vec![(it.name.clone(), it.ty.clone())];
            lower.add_generated(id, method(&name, param, own.clone()));
        }
    }
}

fn is_boolean(it: &Read) -> bool {
    it.ty == TypeRef::Prim(Prim::Boolean)
}

/// The name of an accessor. That of a field that is a `boolean` drops the `is` in front.
pub(super) fn prefixed(prefix: &str, (name, is_boolean): (&str, bool), fluent: bool) -> String {
    if fluent {
        return name.to_owned();
    }
    let bare = name.strip_prefix("is").filter(|rest| {
        let first = rest.chars().next();
        is_boolean && first.is_some_and(|it| !it.is_lowercase())
    });
    prefix.to_owned() + &capitalized(bare.unwrap_or(name))
}

pub(super) fn capitalized(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + letters.as_str()
    })
}

fn constructors(lower: &mut Lower, id: TypeId, marks: &Annotations, read: &[Read]) {
    let written = lower.unit.types[id as usize]
        .methods
        .iter()
        .any(|it| it.name.as_ref() == CONSTRUCTOR);
    let asked = [
        "NoArgsConstructor",
        "AllArgsConstructor",
        "RequiredArgsConstructor",
    ];
    let all_final = marks.makes_final();
    let instance = || read.iter().filter(|it| !it.is_static);
    let all = || read.iter().filter(|it| it.is_a_parameter(marks));
    let needed =
        |it: &&Read| !it.has_value && (it.is_final || all_final || it.marks.has("NonNull"));
    let implicit = !written && !marks.any(&asked);
    let choices = [
        (asked[0], false, Vec::new()),
        (
            asked[1],
            implicit && marks.any(&["Value", "Builder", "SuperBuilder"]),
            all().collect::<Vec<_>>(),
        ),
        (
            asked[2],
            implicit && marks.has("Data") && !marks.any(&["Value", "Builder", "SuperBuilder"]),
            instance().filter(needed).collect(),
        ),
    ];
    for (name, implied, params) in choices {
        if !marks.has(name) && !implied {
            continue;
        }
        if params.len() > MOST_PARAMS {
            lower.mark_broken(id);
            continue;
        }
        let params: Vec<_> = params
            .into_iter()
            .map(|it| (it.name.clone(), it.ty.clone()))
            .collect();
        let named = marks.text(name, "staticName");
        let named = named.or_else(|| marks.text("Data", "staticConstructor").filter(|_| implied));
        if let Some(name) = named {
            add_factory(lower, id, method(name, params.clone(), lower.own_type(id)));
        }
        lower.unit.types[id as usize]
            .methods
            .push(constructor(params));
    }
}

/// The static method that stands before a private constructor: `of(..)`.
fn add_factory(lower: &mut Lower, id: TypeId, mut factory: Method) {
    factory.mods = factory.mods.with(Mods::STATIC);
    factory.type_params = lower.unit.types[id as usize].params.clone();
    lower.add_generated(id, factory);
}

fn object_methods(lower: &mut Lower, id: TypeId, marks: &Annotations) {
    let object = || vec![("o".into(), TypeRef::qualified("java.lang.Object"))];
    let boolean = || TypeRef::Prim(Prim::Boolean);
    if marks.any(&["Data", "Value", "EqualsAndHashCode"]) {
        lower.add_generated(id, method("equals", object(), boolean()));
        let decl = &lower.unit.types[id as usize];
        let is_final = marks.has("Value") || decl.mods.has(Mods::FINAL);
        if !is_final || !decl.extends.is_empty() {
            lower.add_generated(id, method("canEqual", object(), boolean()));
        }
        let int = TypeRef::Prim(Prim::Int);
        lower.add_generated(id, method("hashCode", Vec::new(), int));
    }
    if marks.any(&["Data", "Value", "ToString"]) {
        let string = TypeRef::qualified("java.lang.String");
        lower.add_generated(id, method("toString", Vec::new(), string));
    }
}

/// Log: the static field `log` and its type, one for each annotation.
const LOGGERS: [(&str, &str); 8] = [
    ("Slf4j", "org.slf4j.Logger"),
    ("XSlf4j", "org.slf4j.ext.XLogger"),
    ("Log4j", "org.apache.log4j.Logger"),
    ("Log4j2", "org.apache.logging.log4j.Logger"),
    ("CommonsLog", "org.apache.commons.logging.Log"),
    ("Log", "java.util.logging.Logger"),
    ("JBossLog", "org.jboss.logging.Logger"),
    ("Flogger", "com.google.common.flogger.FluentLogger"),
];

fn logger(lower: &mut Lower, id: TypeId, marks: &Annotations) {
    let Some((_, ty)) = LOGGERS.iter().find(|it| marks.has(it.0)) else {
        return;
    };
    let fields = &mut lower.unit.types[id as usize].fields;
    let name = if marks.has("Flogger") {
        "logger"
    } else {
        "log"
    };
    if !fields.iter().any(|it| it.name.as_ref() == name) {
        fields.push(Field {
            name: name.into(),
            ty: TypeRef::qualified(ty),
            mods: Mods::PRIVATE.with(Mods::STATIC).with(Mods::GENERATED),
            init: None,
        });
    }
}

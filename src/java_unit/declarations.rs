//! Types and their members (JLS §8 and §9).
use super::lower::{child, children, fields, Lower, Place};
use super::type_refs::{dimensions, MOST_OF_A_CLASS, MOST_PARAMS};
use super::{
    Expr, Field, Method, Mods, Name, New, Prim, Stmt, TypeDecl, TypeId, TypeKind, TypeRef,
    CONSTRUCTOR,
};
use tree_sitter::Node;

fn kind_of(node: Node) -> Option<TypeKind> {
    Some(match node.kind() {
        "class_declaration" => TypeKind::Class,
        "interface_declaration" => TypeKind::Interface,
        "enum_declaration" => TypeKind::Enum,
        "record_declaration" => TypeKind::Record,
        "annotation_type_declaration" => TypeKind::Annotation,
        _ => return None,
    })
}

impl Lower<'_> {
    /// Reads a declaration of a type, or nothing when `node` is something else.
    pub(super) fn type_declaration(&mut self, node: Node) -> Option<TypeId> {
        let kind = kind_of(node)?;
        let mut decl = self.empty_type(self.field_text(node, "name"), kind);
        decl.mods = self.type_mods(node);
        decl.at = node.start_byte() as u32;
        decl.params = self.type_params(node);
        let is_wide = decl.params.len() > MOST_OF_A_CLASS;
        decl.mods = decl.mods.when(is_wide, Mods::BROKEN);
        for clause in children(node) {
            match clause.kind() {
                "superclass" => decl.extends.push(self.type_ref(clause)),
                "extends_interfaces" => decl.extends = self.listed(clause),
                "super_interfaces" => decl.implements = self.listed(clause),
                _ => {}
            }
        }
        decl.node = self.ids.declarations.get(&node.id()).cloned();
        let id = self.push_type(decl);
        self.inside(id, |it| {
            if kind == TypeKind::Record {
                it.record_components(id, node);
            }
            if let Some(body) = node.child_by_field_name("body") {
                it.members(id, body);
            }
            super::lombok::apply(it, id, node);
        });
        Some(id)
    }

    pub(super) fn empty_type(&self, name: Name, kind: TypeKind) -> TypeDecl {
        TypeDecl {
            name,
            kind,
            mods: Mods::default(),
            parent: self.place.of,
            within: self.place.method,
            is_local: false,
            // That of the type around it, for one that Lombok writes there.
            at: self
                .place
                .of
                .map_or(0, |it| self.unit.types[it as usize].at),
            until: 0,
            node: None,
            params: Vec::new(),
            extends: Vec::new(),
            implements: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            initializers: Vec::new(),
        }
    }

    pub(super) fn push_type(&mut self, decl: TypeDecl) -> TypeId {
        let id = self.unit.types.len() as TypeId;
        if let Some(parent) = decl.parent.filter(|_| !decl.is_local) {
            let named = (parent, decl.name.clone());
            self.members.entry(named).or_insert(id);
        }
        self.unit.types.push(decl);
        id
    }

    /// Runs `read` with the reader inside the type `id`.
    fn inside(&mut self, id: TypeId, read: impl FnOnce(&mut Self)) {
        let place = Place {
            of: Some(id),
            method: None,
        };
        let before = std::mem::replace(&mut self.place, place);
        read(self);
        self.place = before;
    }

    fn type_mods(&self, node: Node) -> Mods {
        let broken = child(node, "ERROR").is_some()
            || node.child_by_field_name("body").is_some_and(|body| {
                let mut cursor = body.walk();
                let broken = body
                    .children(&mut cursor)
                    .any(|it| it.is_error() || it.is_missing());
                broken
            });
        self.mods(node).when(broken, Mods::BROKEN)
    }

    pub(super) fn mods(&self, node: Node) -> Mods {
        let Some(list) = child(node, "modifiers") else {
            return Mods::default();
        };
        let mut cursor = list.walk();
        let mods = list
            .children(&mut cursor)
            .fold(Mods::default(), |mods, it| match it.kind() {
                "public" => mods.with(Mods::PUBLIC),
                "protected" => mods.with(Mods::PROTECTED),
                "private" => mods.with(Mods::PRIVATE),
                "static" => mods.with(Mods::STATIC),
                "abstract" => mods.with(Mods::ABSTRACT),
                "final" => mods.with(Mods::FINAL),
                _ => mods,
            });
        mods.when(self.is_marked(list), Mods::MARKED)
    }

    fn listed(&self, clause: Node) -> Vec<TypeRef> {
        child(clause, "type_list").map_or_else(Vec::new, |it| self.types(it))
    }

    fn members(&mut self, id: TypeId, body: Node) {
        self.bodies.insert(body.id(), id);
        for member in children(body) {
            match member.kind() {
                "method_declaration" | "annotation_type_element_declaration" => {
                    self.method(id, member);
                }
                "constructor_declaration" | "compact_constructor_declaration" => {
                    self.constructor(id, member);
                }
                "field_declaration" | "constant_declaration" => self.field(id, member),
                "block" => self.initializer(id, member),
                "static_initializer" => {
                    if let Some(block) = child(member, "block") {
                        self.initializer(id, block);
                    }
                }
                "enum_constant" => self.enum_constant(id, member),
                "enum_body_declarations" => self.members(id, member),
                _ => {
                    self.type_declaration(member);
                }
            }
        }
    }

    fn initializer(&mut self, id: TypeId, block: Node) {
        let block = self.stmt(block);
        self.unit.types[id as usize].initializers.push(block);
    }

    fn method(&mut self, id: TypeId, node: Node) {
        let result = node.child_by_field_name("type");
        let result = result.map_or(TypeRef::Inferred, |it| self.type_ref(it));
        let method = Method {
            name: self.field_text(node, "name"),
            result: result.array(dimensions(node.child_by_field_name("dimensions"))),
            ..self.header(id, node)
        };
        self.with_body(id, method, node);
    }

    fn constructor(&mut self, id: TypeId, node: Node) {
        let method = Method {
            name: CONSTRUCTOR.into(),
            result: TypeRef::Prim(Prim::Void),
            ..self.header(id, node)
        };
        let compact = node.kind() == "compact_constructor_declaration";
        let method = if compact {
            // JLS §8.10.4.2: its parameters are those of the record header.
            let size = |it: &TypeDecl| components(it).map(|it| 1 + it.ty.size()).sum();
            // Past the limit nothing is read: a record may have as many of these constructors as the file has room for.
            if self.may_copy(id, size) {
                let of_record = components(&self.unit.types[id as usize]);
                let varargs = of_record.clone().last();
                let varargs = varargs.is_some_and(|it| it.mods.has(Mods::VARARGS));
                Method {
                    params: of_record
                        .map(|it| (it.name.clone(), it.ty.clone()))
                        .collect(),
                    mods: method.mods.when(varargs, Mods::VARARGS),
                    ..method
                }
            } else {
                method
            }
        } else {
            method
        };
        self.with_body(id, method, node);
    }

    fn header(&self, id: TypeId, node: Node) -> Method {
        let (params, varargs) = self.params(node);
        let in_interface = matches!(
            self.unit.types[id as usize].kind,
            TypeKind::Interface | TypeKind::Annotation
        );
        let mods = self.mods(node);
        let has_body = node.child_by_field_name("body").is_some();
        let mods = mods
            .when(in_interface && !mods.has(Mods::PRIVATE), Mods::PUBLIC)
            .when(
                in_interface && !has_body && !mods.has(Mods::STATIC),
                Mods::ABSTRACT,
            )
            .when(varargs, Mods::VARARGS)
            .when(node.has_error(), Mods::BROKEN)
            .when(has_body, Mods::HAS_BODY);
        // A line of the table of the Java API has no body at all: `default` says that a method is not abstract.
        let has_default = child(node, "modifiers").is_some_and(|it| child(it, "default").is_some());
        let mods = if has_default {
            Mods(mods.0 & !Mods::ABSTRACT.0)
        } else {
            mods
        };
        Method {
            name: Name::default(),
            mods,
            node: self.ids.declarations.get(&node.id()).cloned(),
            type_params: self.type_params(node),
            result: TypeRef::Inferred,
            params,
            body: None,
        }
    }

    fn with_body(&mut self, id: TypeId, method: Method, node: Node) {
        if method.params.len() > MOST_PARAMS {
            self.mark_broken(id);
        }
        let methods = &mut self.unit.types[id as usize].methods;
        let index = methods.len();
        methods.push(method);
        if let Some(body) = node.child_by_field_name("body") {
            let before = self.place.method.replace(index as u32);
            let body = self.stmt(body);
            self.place.method = before;
            self.unit.types[id as usize].methods[index].body = Some(body);
        }
    }

    /// The parameters of a method, a constructor or a record, and whether the last one has a variable arity.
    pub(super) fn params(&self, node: Node) -> (Vec<(Name, TypeRef)>, bool) {
        let list = node.child_by_field_name("parameters");
        let mut list = list.map_or_else(Vec::new, children);
        // One more than may be says that there are too many.
        list.truncate(MOST_PARAMS + 1);
        let mut varargs = false;
        let mut params = Vec::new();
        for it in list {
            match it.kind() {
                "formal_parameter" => params.push(self.param(it)),
                "spread_parameter" => {
                    varargs = true;
                    let name = child(it, "variable_declarator");
                    let name = name.map_or_else(Name::default, |it| self.field_text(it, "name"));
                    let ty = self.types(it).into_iter().next();
                    params.push((name, ty.unwrap_or(TypeRef::Inferred).array(1)));
                }
                _ => {}
            }
        }
        (params, varargs)
    }

    fn param(&self, node: Node) -> (Name, TypeRef) {
        let ty = node.child_by_field_name("type");
        let ty = ty.map_or(TypeRef::Inferred, |it| self.type_ref(it));
        let ty = ty.array(dimensions(node.child_by_field_name("dimensions")));
        (self.field_text(node, "name"), ty)
    }

    fn record_components(&mut self, id: TypeId, node: Node) {
        let (params, varargs) = self.params(node);
        if params.len() > MOST_PARAMS {
            self.mark_broken(id);
        }
        let mods = Mods::PRIVATE.with(Mods::GENERATED);
        let last = params.len();
        let fields = params.into_iter().enumerate().map(|(i, (name, ty))| Field {
            name,
            ty,
            // Read again by the canonical constructor.
            mods: mods.when(varargs && i + 1 == last, Mods::VARARGS),
            init: None,
        });
        self.unit.types[id as usize].fields = fields.collect();
    }

    fn field(&mut self, id: TypeId, node: Node) {
        let ty = node.child_by_field_name("type");
        let variables = fields(node, "declarator");
        let ty = ty.map_or(TypeRef::Inferred, |it| {
            self.type_of_each(it, variables.len())
        });
        let constant = node.kind() == "constant_declaration";
        let mods = self
            .mods(node)
            .when(constant, Mods::PUBLIC.with(Mods::STATIC))
            .when(node.has_error(), Mods::BROKEN);
        for variable in variables {
            let extra = dimensions(variable.child_by_field_name("dimensions"));
            let init = variable.child_by_field_name("value");
            let init = init.map(|it| self.expr(it));
            let field = Field {
                name: self.field_text(variable, "name"),
                ty: ty.clone().array(extra),
                mods,
                init,
            };
            self.unit.types[id as usize].fields.push(field);
        }
    }

    /// An enum constant is a static field that an instance creation initializes (JLS §8.9.1).
    fn enum_constant(&mut self, id: TypeId, node: Node) {
        let ty = TypeRef::named(&self.unit.types[id as usize].name.clone());
        let name = self.field_text(node, "name");
        let new = New {
            site: self.ids.sites.get(&node.id()).copied(),
            outer: None,
            type_args: Vec::new(),
            ty: ty.clone(),
            diamond: false,
            args: self.args(node),
            body: child(node, "class_body").map(|it| self.anonymous(ty.clone(), it)),
        };
        let init = self.add(Expr::New(Box::new(new)));
        self.unit.types[id as usize].fields.push(Field {
            name,
            ty,
            mods: Mods::PUBLIC.with(Mods::STATIC),
            init: Some(init),
        });
    }

    /// The class of `new T() {..}` (JLS §15.9.5): the resolver tells whether `T` is a class or an interface.
    pub(super) fn anonymous(&mut self, ty: TypeRef, body: Node) -> TypeId {
        let mut decl = self.empty_type(Name::default(), TypeKind::Anonymous);
        decl.is_local = true;
        decl.at = body.start_byte() as u32;
        decl.extends.push(ty);
        decl.mods = Mods::default().when(body.has_error(), Mods::BROKEN);
        let id = self.push_type(decl);
        self.inside(id, |it| it.members(id, body));
        id
    }

    pub(super) fn local_type(&mut self, node: Node) -> Option<Stmt> {
        let id = self.type_declaration(node)?;
        let decl = &mut self.unit.types[id as usize];
        decl.is_local = true;
        let named = decl.parent.map(|it| (it, decl.name.clone()));
        // JLS §6.3: the rest of the block, or of the group of a `switch`.
        decl.until = node.parent().unwrap_or(node).end_byte() as u32;
        // It was read as a member.
        if let Some(named) = named.filter(|it| self.members.get(it) == Some(&id)) {
            self.members.remove(&named);
        }
        Some(Stmt::Type(id))
    }

    pub(super) fn text_of(&self, node: Node) -> &str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }
}

/// The components of a record: its first fields, before those that its body declares.
fn components(decl: &TypeDecl) -> impl Iterator<Item = &Field> + Clone {
    let fields = decl.fields.iter();
    fields.take_while(|it| it.mods.has(Mods::GENERATED))
}

//! Expressions (JLS §15).
use super::lower::{child, children, Lower};
use super::type_refs::dimensions;
use super::{
    Call, Expr, ExprId, Gives, Lambda, LambdaBody, MethodRef, Name, New, Op, Pattern, Prim,
    RefTarget, TypeRef, CONSTRUCTOR,
};
use tree_sitter::Node;

impl Lower<'_> {
    pub(super) fn expr(&mut self, node: Node) -> ExprId {
        // Parentheses change no type and no binding; a loop, for their nesting costs no frame.
        let mut node = node;
        while node.kind() == "parenthesized_expression" {
            match children(node).first() {
                Some(inner) => node = *inner,
                None => break,
            }
        }
        let expr = self.read(node);
        self.add(expr)
    }

    /// What a `return` or a lambda gives.
    pub(super) fn result(&mut self, node: Node) -> ExprId {
        let value = self.expr(node);
        let is_grouped = node.kind() == "parenthesized_expression";
        if is_grouped && matches!(self.unit.expr(value), Expr::Call(_)) {
            return self.add(Expr::Grouped(value));
        }
        value
    }

    pub(super) fn field_expr(&mut self, node: Node, field: &str) -> ExprId {
        match node.child_by_field_name(field) {
            Some(it) => self.expr(it),
            None => self.add(Expr::Unread(Vec::new())),
        }
    }

    pub(super) fn args(&mut self, node: Node) -> Vec<ExprId> {
        let list = node.child_by_field_name("arguments");
        let list = list.map_or_else(Vec::new, children);
        list.into_iter().map(|it| self.expr(it)).collect()
    }

    fn read(&mut self, node: Node) -> Expr {
        match node.kind() {
            "identifier" => Expr::Name(self.text(node)),
            "this" => Expr::This(None),
            "super" => Expr::Super(None),
            "field_access" => self.field_access(node),
            "method_invocation" => self.invocation(node),
            "object_creation_expression" => self.creation(node),
            "method_reference" => self.method_reference(node),
            "lambda_expression" => self.lambda(node),
            "switch_expression" => Expr::Switch(Box::new(self.switch(node))),
            "class_literal" => {
                let ty = self.types(node).into_iter().next();
                Expr::ClassOf(ty.unwrap_or(TypeRef::Inferred))
            }
            "array_creation_expression" => self.new_array(node),
            "array_initializer" => Expr::ArrayOf(self.all(node)),
            "cast_expression" => self.cast(node),
            _ => self
                .read_literal(node)
                .unwrap_or_else(|| self.operation(node)),
        }
    }

    fn all(&mut self, node: Node) -> Vec<ExprId> {
        children(node).into_iter().map(|it| self.expr(it)).collect()
    }

    fn read_literal(&self, node: Node) -> Option<Expr> {
        let text = self.text_of(node);
        let suffix = |letters: [char; 2]| text.ends_with(letters);
        let prim = match node.kind() {
            "true" => return Some(Expr::True),
            "null_literal" => return Some(Expr::Null),
            "string_literal" if child(node, "string_interpolation").is_none() => {
                return Some(Expr::Typed(TypeRef::qualified("java.lang.String")));
            }
            "false" => Prim::Boolean,
            "character_literal" => Prim::Char,
            "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal" => {
                if suffix(['l', 'L']) {
                    Prim::Long
                } else if text.parse::<i8>().is_ok() {
                    return Some(Expr::Small);
                } else {
                    Prim::Int
                }
            }
            "decimal_floating_point_literal" | "hex_floating_point_literal" => {
                if suffix(['f', 'F']) {
                    Prim::Float
                } else {
                    Prim::Double
                }
            }
            _ => return None,
        };
        Some(Expr::Typed(TypeRef::Prim(prim)))
    }

    fn operation(&mut self, node: Node) -> Expr {
        match node.kind() {
            "binary_expression" => {
                let op = node.child_by_field_name("operator");
                let op = op.map_or(Op::Arithmetic, |it| operator(it.kind()));
                let left = self.field_expr(node, "left");
                Expr::Binary(op, left, self.field_expr(node, "right"))
            }
            "unary_expression" => {
                let operand = self.field_expr(node, "operand");
                match node.child_by_field_name("operator").map(|it| it.kind()) {
                    Some("!") => Expr::Not(operand),
                    // `+1` is no opposite.
                    Some("+") if *self.unit.expr(operand) == Expr::Small => Expr::Small,
                    _ => Expr::Unary(operand),
                }
            }
            "update_expression" => match children(node).first() {
                Some(it) => Expr::Step(self.expr(*it)),
                None => Expr::Unread(Vec::new()),
            },
            "assignment_expression" => {
                let left = self.field_expr(node, "left");
                Expr::Assign(left, self.field_expr(node, "right"))
            }
            "ternary_expression" => {
                let condition = self.field_expr(node, "condition");
                let then = self.field_expr(node, "consequence");
                Expr::Conditional(condition, then, self.field_expr(node, "alternative"))
            }
            "array_access" => {
                let array = self.field_expr(node, "array");
                Expr::Index(array, self.field_expr(node, "index"))
            }
            "instanceof_expression" => {
                let value = self.field_expr(node, "left");
                Expr::Is(value, self.tested_type(node))
            }
            // An error of the parser, a string template: the calls inside are calls.
            _ => Expr::Unread(self.all(node)),
        }
    }

    fn tested_type(&self, node: Node) -> Pattern {
        if let Some(pattern) = node.child_by_field_name("pattern") {
            return self.pattern(pattern);
        }
        let ty = node.child_by_field_name("right");
        let ty = ty.map_or(TypeRef::Inferred, |it| self.type_ref(it));
        let name = node.child_by_field_name("name");
        Pattern::Type(ty, name.map(|it| self.text(it)))
    }

    /// `a.b`, `a.this`, `super.b`, `A.super.b`.
    fn field_access(&mut self, node: Node) -> Expr {
        let field = node.child_by_field_name("field");
        let object = node.child_by_field_name("object");
        if field.is_some_and(|it| it.kind() == "this") {
            return Expr::This(object.map(|it| self.name_as_type(it)));
        }
        let object = self.receiver(node, object);
        let object = object.unwrap_or_else(|| self.add(Expr::Unread(Vec::new())));
        Expr::Field(object, self.field_text(node, "field"))
    }

    /// What a member is selected from. `A.super.m()` has the object `A` and a `super` beside it.
    fn receiver(&mut self, node: Node, object: Option<Node>) -> Option<ExprId> {
        let object = object?;
        if object.kind() != "super" && child(node, "super").is_some() {
            let of = self.name_as_type(object);
            return Some(self.add(Expr::Super(Some(of))));
        }
        Some(self.expr(object))
    }

    /// `a.b.C`, which the grammar reads as an access to a field, as the name of a type.
    fn name_as_type(&self, node: Node) -> TypeRef {
        let mut names: Vec<(Name, Vec<TypeRef>)> = Vec::new();
        let mut at = Some(node);
        while let Some(node) = at {
            at = match node.kind() {
                "field_access" => {
                    names.push((self.field_text(node, "field"), Vec::new()));
                    node.child_by_field_name("object")
                }
                "identifier" => {
                    names.push((self.text(node), Vec::new()));
                    None
                }
                _ => return self.type_ref(node),
            };
        }
        names.reverse();
        TypeRef::Named(names.into())
    }

    fn invocation(&mut self, node: Node) -> Expr {
        let on = self.receiver(node, node.child_by_field_name("object"));
        Expr::Call(Box::new(Call {
            site: self.ids.sites.get(&node.id()).copied(),
            on,
            name: self.field_text(node, "name"),
            type_args: self.type_arguments(node),
            args: self.args(node),
        }))
    }

    /// `this(..)`, `super(..)`, `outer.super(..)` (JLS §8.8.7.1).
    pub(super) fn constructor_call(&mut self, node: Node) -> ExprId {
        let called = node.child_by_field_name("constructor");
        let on = if called.is_some_and(|it| it.kind() == "this") {
            Expr::This(None)
        } else {
            Expr::Super(None)
        };
        let on = self.add(on);
        let mut args = self.args(node);
        let site = self.ids.sites.get(&node.id()).copied();
        let mut call = Vec::new();
        // The enclosing instance is no argument, and its calls are calls.
        if let Some(outer) = node.child_by_field_name("object") {
            call.push(self.expr(outer));
        }
        let ctor = Expr::Call(Box::new(Call {
            site,
            on: Some(on),
            name: CONSTRUCTOR.into(),
            type_args: self.type_arguments(node),
            args: std::mem::take(&mut args),
        }));
        let ctor = self.add(ctor);
        if call.is_empty() {
            return ctor;
        }
        call.push(ctor);
        self.add(Expr::Unread(call))
    }

    fn creation(&mut self, node: Node) -> Expr {
        let written = node.child_by_field_name("type");
        let ty = written.map_or(TypeRef::Inferred, |it| self.type_ref(it));
        let diamond = written.is_some_and(is_diamond);
        let outer = children(node).into_iter().find(|it| {
            Some(it.start_byte()) < written.map(|it| it.start_byte())
                && !matches!(
                    it.kind(),
                    "annotation" | "marker_annotation" | "type_arguments"
                )
        });
        let outer = outer.map(|it| self.expr(it));
        let args = self.args(node);
        let body = child(node, "class_body").map(|it| self.anonymous(ty.clone(), it));
        Expr::New(Box::new(New {
            site: self.ids.sites.get(&node.id()).copied(),
            outer,
            type_args: child(node, "type_arguments").map_or_else(Vec::new, |it| self.types(it)),
            ty,
            diamond,
            args,
            body,
        }))
    }

    fn new_array(&mut self, node: Node) -> Expr {
        let ty = node.child_by_field_name("type");
        let ty = ty.map_or(TypeRef::Inferred, |it| self.type_ref(it));
        let (mut depth, mut inside) = (0, Vec::new());
        for it in children(node) {
            match it.kind() {
                "dimensions" => depth += dimensions(Some(it)),
                "dimensions_expr" => {
                    depth += 1;
                    inside.extend(self.all(it));
                }
                "array_initializer" => inside.push(self.expr(it)),
                _ => {}
            }
        }
        Expr::NewArray(ty.array(depth), inside)
    }

    fn cast(&mut self, node: Node) -> Expr {
        let mut types: Vec<TypeRef> = super::lower::fields(node, "type")
            .into_iter()
            .map(|it| self.type_ref(it))
            .collect();
        let ty = if types.len() > 1 {
            TypeRef::All(types)
        } else {
            types.pop().unwrap_or(TypeRef::Inferred)
        };
        Expr::Cast(ty, self.field_expr(node, "value"))
    }

    fn method_reference(&mut self, node: Node) -> Expr {
        let parts = children(node);
        let on = match parts.first() {
            None => RefTarget::Type(TypeRef::Inferred),
            Some(it) => match it.kind() {
                "identifier" | "field_access" | "this" | "super" => {
                    // `A.super::m`
                    let is_super = parts.get(1).is_some_and(|it| it.kind() == "super");
                    RefTarget::Expr(if is_super {
                        let of = self.name_as_type(*it);
                        self.add(Expr::Super(Some(of)))
                    } else {
                        self.expr(*it)
                    })
                }
                kind if kind.ends_with("_type") || kind.ends_with("type_identifier") => {
                    RefTarget::Type(self.type_ref(*it))
                }
                _ => RefTarget::Expr(self.expr(*it)),
            },
        };
        let is_new = child(node, "new").is_some();
        let name = match parts.last() {
            Some(it) if !is_new && it.kind() == "identifier" => self.text(*it),
            _ => CONSTRUCTOR.into(),
        };
        Expr::MethodRef(Box::new(MethodRef {
            site: self.ids.sites.get(&node.id()).copied(),
            on,
            name,
            type_args: child(node, "type_arguments").map_or_else(Vec::new, |it| self.types(it)),
        }))
    }

    fn lambda(&mut self, node: Node) -> Expr {
        let written = node.child_by_field_name("parameters");
        let params = match written {
            Some(it) if it.kind() == "identifier" => vec![(self.text(it), TypeRef::Inferred)],
            Some(it) if it.kind() == "inferred_parameters" => children(it)
                .into_iter()
                .map(|it| (self.text(it), TypeRef::Inferred))
                .collect(),
            _ => self.params(node).0,
        };
        let Some(body) = node.child_by_field_name("body") else {
            return Expr::Unread(Vec::new());
        };
        let (body, gives) = if body.kind() == "block" {
            let block = self.stmt(body);
            (LambdaBody::Block(block), self.unit.block_gives(block))
        } else {
            let value = self.result(body);
            // JLS §15.27.2: void-compatible when a statement can be made of the expression.
            let nothing = matches!(
                self.unit.expr(value),
                Expr::Call(_) | Expr::New(_) | Expr::Assign(..) | Expr::Step(_)
            );
            let gives = Gives {
                value: true,
                nothing,
                is_open: false,
            };
            (LambdaBody::Expr(value), gives)
        };
        Expr::Lambda(Box::new(Lambda {
            params,
            body,
            gives,
        }))
    }
}

/// `Foo<>`: type arguments with nothing in them.
fn is_diamond(ty: Node) -> bool {
    child(ty, "type_arguments").is_some_and(|it| children(it).is_empty())
}

fn operator(text: &str) -> Op {
    match text {
        "&&" => Op::And,
        "||" => Op::Or,
        "==" | "!=" | "<" | ">" | "<=" | ">=" => Op::Compare,
        "+" => Op::Plus,
        "<<" | ">>" | ">>>" => Op::Shift,
        _ => Op::Arithmetic,
    }
}

//! Statements (JLS §14).
use super::lower::{child, children, fields, Lower};
use super::type_refs::dimensions;
use super::{
    Arm, Declarator, ExprId, For, ForEach, Name, Pattern, Stmt, StmtId, Switch, Try, TypeRef,
};
use tree_sitter::Node;

impl Lower<'_> {
    pub(super) fn stmt(&mut self, node: Node) -> StmtId {
        let stmt = match node.kind() {
            "block" | "constructor_body" => Stmt::Block(self.stmts(children(node))),
            "local_variable_declaration" => self.local(node),
            "expression_statement" => match children(node).first() {
                Some(it) => Stmt::Expr(self.expr(*it)),
                None => Stmt::Block(Vec::new()),
            },
            "explicit_constructor_invocation" => Stmt::Expr(self.constructor_call(node)),
            "if_statement" => {
                let condition = self.field_expr(node, "condition");
                let then = self.field_stmt(node, "consequence");
                let other = node.child_by_field_name("alternative");
                Stmt::If(condition, then, other.map(|it| self.stmt(it)))
            }
            "while_statement" => {
                let condition = self.condition_of(node);
                Stmt::While(condition, self.field_stmt(node, "body"))
            }
            "do_statement" => {
                let body = self.field_stmt(node, "body");
                Stmt::DoWhile(body, self.condition_of(node))
            }
            "for_statement" => self.for_loop(node),
            "enhanced_for_statement" => self.for_each(node),
            "try_statement" | "try_with_resources_statement" => self.try_catch(node),
            "return_statement" => {
                let value = children(node).first().map(|it| self.result(*it));
                Stmt::Return(value)
            }
            "yield_statement" => Stmt::Yield(self.only_expr(node)),
            "throw_statement" => Stmt::Throw(self.only_expr(node)),
            "break_statement" => Stmt::Break(self.target(node)),
            "labeled_statement" => self.labeled(node),
            "continue_statement" => Stmt::Continue(self.target(node)),
            "switch_expression" => Stmt::Expr(self.expr(node)),
            _ => match self.local_type(node) {
                Some(found) => found,
                None => self.parts(node),
            },
        };
        self.add_stmt(stmt)
    }

    fn condition_of(&mut self, node: Node) -> ExprId {
        match node.child_by_field_name("condition") {
            Some(it) => self.loop_condition(it),
            None => self.add(super::Expr::Unread(Vec::new())),
        }
    }

    fn target(&self, jump: Node) -> Option<Name> {
        child(jump, "identifier").map(|it| self.text(it))
    }

    fn stmts(&mut self, nodes: Vec<Node>) -> Vec<StmtId> {
        nodes.into_iter().map(|it| self.stmt(it)).collect()
    }

    fn field_stmt(&mut self, node: Node, field: &str) -> StmtId {
        match node.child_by_field_name(field) {
            Some(it) => self.stmt(it),
            None => self.add_stmt(Stmt::Block(Vec::new())),
        }
    }

    fn only_expr(&mut self, node: Node) -> ExprId {
        match children(node).first() {
            Some(it) => self.expr(*it),
            None => self.add(super::Expr::Null),
        }
    }

    fn labeled(&mut self, node: Node) -> Stmt {
        let parts = children(node);
        let label = parts
            .first()
            .map_or_else(Name::default, |it| self.text(*it));
        let body = match parts.get(1) {
            Some(it) => self.stmt(*it),
            None => self.add_stmt(Stmt::Block(Vec::new())),
        };
        Stmt::Labeled(label, body)
    }

    /// A statement that this reader keeps by its parts: `synchronized (x) {..}`, `assert x : y`, `;`, and an
    /// error of the parser, in which the calls are still calls.
    fn parts(&mut self, node: Node) -> Stmt {
        let (mut exprs, mut stmts) = (Vec::new(), Vec::new());
        for it in children(node) {
            if is_statement(it.kind()) {
                stmts.push(self.stmt(it));
            } else {
                exprs.push(self.expr(it));
            }
        }
        Stmt::Parts(exprs, stmts)
    }

    fn local(&mut self, node: Node) -> Stmt {
        self.cleanup(node);
        let ty = node.child_by_field_name("type");
        let declared = fields(node, "declarator");
        let ty = ty.map_or(TypeRef::Inferred, |it| {
            self.type_of_each(it, declared.len())
        });
        let mut variables = Vec::new();
        for it in declared {
            let init = it.child_by_field_name("value");
            variables.push(Declarator {
                name: self.field_text(it, "name"),
                dimensions: dimensions(it.child_by_field_name("dimensions")) as u8,
                init: init.map(|it| self.expr(it)),
            });
        }
        Stmt::Local(ty, variables)
    }

    fn for_loop(&mut self, node: Node) -> Stmt {
        let mut init = Vec::new();
        for it in fields(node, "init") {
            init.push(if is_statement(it.kind()) {
                self.stmt(it)
            } else {
                let expr = self.expr(it);
                self.add_stmt(Stmt::Expr(expr))
            });
        }
        let condition = node.child_by_field_name("condition");
        let condition = condition.map(|it| self.loop_condition(it));
        let update = fields(node, "update");
        let update = update.into_iter().map(|it| self.expr(it)).collect();
        Stmt::For(Box::new(For {
            init,
            condition,
            update,
            body: self.field_stmt(node, "body"),
        }))
    }

    fn for_each(&mut self, node: Node) -> Stmt {
        let ty = node.child_by_field_name("type");
        let ty = ty.map_or(TypeRef::Inferred, |it| self.type_ref(it));
        Stmt::ForEach(Box::new(ForEach {
            ty: ty.array(dimensions(node.child_by_field_name("dimensions"))),
            name: self.field_text(node, "name"),
            over: self.field_expr(node, "value"),
            body: self.field_stmt(node, "body"),
        }))
    }

    fn try_catch(&mut self, node: Node) -> Stmt {
        let resources = node.child_by_field_name("resources");
        let resources = resources.map_or_else(Vec::new, children);
        let resources = resources.into_iter().map(|it| self.resource(it)).collect();
        let body = self.field_stmt(node, "body");
        let (mut catches, mut finally) = (Vec::new(), None);
        for clause in children(node) {
            match clause.kind() {
                "catch_clause" => catches.push(self.catch(clause)),
                "finally_clause" => finally = child(clause, "block").map(|it| self.stmt(it)),
                _ => {}
            }
        }
        Stmt::Try(Box::new(Try {
            resources,
            body,
            catches,
            finally,
        }))
    }

    fn resource(&mut self, node: Node) -> StmtId {
        let stmt = match node.child_by_field_name("value") {
            Some(value) => {
                let ty = node.child_by_field_name("type");
                let ty = ty.map_or(TypeRef::Inferred, |it| self.type_ref(it));
                let variable = Declarator {
                    name: self.field_text(node, "name"),
                    dimensions: 0,
                    init: Some(self.expr(value)),
                };
                Stmt::Local(ty, vec![variable])
            }
            None => Stmt::Expr(self.only_expr(node)),
        };
        self.add_stmt(stmt)
    }

    fn catch(&mut self, node: Node) -> (TypeRef, Name, StmtId) {
        let param = child(node, "catch_formal_parameter");
        let ty = param.and_then(|it| child(it, "catch_type"));
        let ty = ty.map_or(TypeRef::Inferred, |it| self.type_ref(it));
        let name = param.map_or_else(Name::default, |it| self.field_text(it, "name"));
        (ty, name, self.field_stmt(node, "body"))
    }

    pub(super) fn switch(&mut self, node: Node) -> Switch {
        let on = self.field_expr(node, "condition");
        let body = node.child_by_field_name("body");
        let arms = body.map_or_else(Vec::new, children);
        let arms = arms.into_iter().map(|it| self.arm(it)).collect();
        Switch { on, arms }
    }

    fn arm(&mut self, node: Node) -> Arm {
        let mut arm = Arm {
            patterns: Vec::new(),
            guard: None,
            value: None,
            body: Vec::new(),
            arrow: node.kind() == "switch_rule",
            is_default: false,
        };
        for it in children(node) {
            match it.kind() {
                "switch_label" => self.label(&mut arm, it),
                "expression_statement" if arm.arrow => arm.value = Some(self.only_expr(it)),
                _ => arm.body.push(self.stmt(it)),
            }
        }
        arm
    }

    fn label(&mut self, arm: &mut Arm, node: Node) {
        arm.is_default |= child(node, "default").is_some();
        for it in children(node) {
            match it.kind() {
                "guard" => arm.guard = Some(self.only_expr(it)),
                "pattern" => {
                    let inner = children(it).first().map(|it| self.pattern(*it));
                    arm.patterns.extend(inner);
                }
                // A constant expression calls nothing (JLS §15.29).
                _ => {}
            }
        }
    }

    pub(super) fn pattern(&self, node: Node) -> Pattern {
        match node.kind() {
            "type_pattern" | "record_pattern_component" => {
                let ty = self.types(node).into_iter().next();
                let name = child(node, "identifier").map(|it| self.text(it));
                match ty {
                    Some(ty) => Pattern::Type(ty, name),
                    // `var x` inside a record pattern: the grammar reads `var` as a type, `_` as no name.
                    None => name.map_or(Pattern::Any, |it| {
                        Pattern::Type(TypeRef::Inferred, Some(it))
                    }),
                }
            }
            "record_pattern" => {
                let parts = children(node);
                let ty = parts.first().map(|it| self.type_ref(*it));
                let body = child(node, "record_pattern_body");
                let body = body.map_or_else(Vec::new, children);
                let inner = body.into_iter().map(|it| self.pattern(it)).collect();
                Pattern::Record(ty.unwrap_or(TypeRef::Inferred), inner)
            }
            _ => Pattern::Any,
        }
    }
}

fn is_statement(kind: &str) -> bool {
    kind.ends_with("_statement")
        || kind.ends_with("_declaration")
        || matches!(kind, "block" | "explicit_constructor_invocation")
}

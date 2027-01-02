//! Whether the condition of a loop is a constant expression whose value is `true` (JLS §15.29): such a loop ends only by a
//! `break` (JLS §14.22).
use super::lower::{child, children, Lower};
use super::{Expr, ExprId};
use std::collections::HashSet;
use tree_sitter::Node;

/// What a compiler knows of an expression before the program runs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Constant {
    Bool(bool),
    Int(i32),
    Long(i64),
    /// It may be one, of a value that is not read here: that of a variable, a text, a number with a fraction. What is made
    /// of it stays open: `true || flag` is true, and no constant expression when `flag` is none.
    Open,
    /// It is none.
    No,
}

/// The names of the variables that the file declares, and those of them that may be constant (JLS §4.12.4).
#[derive(Debug, Default)]
pub(super) struct Variables {
    all: HashSet<String>,
    constant: HashSet<String>,
}

impl Lower<'_> {
    /// Reads the condition of a loop. One that is `true` whatever it is made of stands as `true`: it has no call in it.
    pub(super) fn loop_condition(&mut self, node: Node) -> ExprId {
        match self.constant(node) {
            Constant::Bool(true) => self.add(Expr::True),
            Constant::Open => {
                let inner = self.expr(node);
                self.add(Expr::MaybeTrue(inner))
            }
            _ => self.expr(node),
        }
    }

    fn constant(&mut self, node: Node) -> Constant {
        let field = |name| node.child_by_field_name(name);
        match node.kind() {
            "true" => Constant::Bool(true),
            "false" => Constant::Bool(false),
            "parenthesized_expression" => match children(node).first() {
                Some(inner) => self.constant(*inner),
                None => Constant::No,
            },
            "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal" => integer(self.text_of(node)),
            "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal" => Constant::Open,
            "string_literal" if child(node, "string_interpolation").is_none() => Constant::Open,
            "identifier" => self.variable(node),
            "field_access" => self.field_of_a_type(node),
            "cast_expression" => match field("value").map(|it| self.constant(it)) {
                Some(Constant::No) | None => Constant::No,
                Some(_) => Constant::Open,
            },
            "unary_expression" => {
                let operand = field("operand").map_or(Constant::No, |it| self.constant(it));
                unary(field("operator").map_or("", |it| it.kind()), operand)
            }
            "binary_expression" => {
                let left = field("left").map_or(Constant::No, |it| self.constant(it));
                if left == Constant::No {
                    return Constant::No;
                }
                let right = field("right").map_or(Constant::No, |it| self.constant(it));
                binary(field("operator").map_or("", |it| it.kind()), left, right)
            }
            "ternary_expression" => {
                let parts = ["condition", "consequence", "alternative"];
                let parts = parts.map(|it| field(it).map_or(Constant::No, |it| self.constant(it)));
                ternary(parts)
            }
            _ => Constant::No,
        }
    }

    /// A simple name: that of a variable of this file, or of one that no line of it declares.
    fn variable(&mut self, node: Node) -> Constant {
        let (source, root) = (self.source, self.root);
        let variables = self.variables.get_or_insert_with(|| {
            let mut found = Variables::default();
            found.read(source, root);
            found
        });
        let name = source.get(node.byte_range()).unwrap_or_default();
        if variables.constant.contains(name) || !variables.all.contains(name) {
            Constant::Open
        } else {
            Constant::No
        }
    }

    /// `Type.NAME`, the only other form of the name of a constant variable.
    fn field_of_a_type(&mut self, node: Node) -> Constant {
        let mut on = node;
        while on.kind() == "field_access" {
            match on.child_by_field_name("object") {
                Some(it) => on = it,
                None => return Constant::No,
            }
        }
        let is_name = on.kind() == "identifier";
        if is_name && self.variable(on) == Constant::Open {
            Constant::Open
        } else {
            Constant::No
        }
    }
}

impl Variables {
    fn read(&mut self, source: &str, root: Node) {
        let mut cursor = root.walk();
        loop {
            self.declared(source, cursor.node());
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return;
                }
            }
        }
    }

    /// The variables that this node declares.
    fn declared(&mut self, source: &str, node: Node) {
        let text = |it: Node| source.get(it.byte_range()).unwrap_or_default().to_owned();
        match node.kind() {
            "field_declaration" | "constant_declaration" | "local_variable_declaration" => {
                let is_final = node.kind() == "constant_declaration"
                    || child(node, "modifiers").is_some_and(|it| child(it, "final").is_some());
                for it in super::lower::fields(node, "declarator") {
                    let Some(name) = it.child_by_field_name("name") else {
                        continue;
                    };
                    if is_final && it.child_by_field_name("value").is_some() {
                        self.constant.insert(text(name));
                    }
                    self.all.insert(text(name));
                }
            }
            "formal_parameter"
            | "catch_formal_parameter"
            | "enhanced_for_statement"
            | "resource" => {
                self.all.extend(node.child_by_field_name("name").map(text));
            }
            _ => {}
        }
    }
}

fn integer(text: &str) -> Constant {
    let text = text.replace('_', "").to_ascii_lowercase();
    let (digits, is_long) = match text.strip_suffix('l') {
        Some(digits) => (digits, true),
        None => (&*text, false),
    };
    let (digits, base) = match digits.as_bytes() {
        [b'0', b'x', ..] => (&digits[2..], 16),
        [b'0', b'b', ..] => (&digits[2..], 2),
        [b'0', _, ..] => (&digits[1..], 8),
        _ => (digits, 10),
    };
    match u64::from_str_radix(digits, base) {
        Ok(it) if is_long => Constant::Long(it as i64),
        // `-2147483648` is the opposite of a number that no `int` has.
        Ok(it) if it <= u64::from(u32::MAX) => Constant::Int(it as u32 as i32),
        _ => Constant::No,
    }
}

fn unary(operator: &str, operand: Constant) -> Constant {
    match (operator, operand) {
        (_, Constant::No) => Constant::No,
        ("!", Constant::Bool(it)) => Constant::Bool(!it),
        ("+", it @ (Constant::Int(_) | Constant::Long(_))) => it,
        ("-", Constant::Int(it)) => Constant::Int(it.wrapping_neg()),
        ("-", Constant::Long(it)) => Constant::Long(it.wrapping_neg()),
        ("~", Constant::Int(it)) => Constant::Int(!it),
        ("~", Constant::Long(it)) => Constant::Long(!it),
        _ => Constant::Open,
    }
}

/// The type is that of both branches: `true ? 1 : 2L` is a `long` (JLS §15.25).
fn ternary([condition, then, other]: [Constant; 3]) -> Constant {
    use Constant::{Bool, Int, Long, No, Open};
    if [condition, then, other].contains(&No) {
        return No;
    }
    let Bool(is_then) = condition else {
        return Open;
    };
    let chosen = if is_then { then } else { other };
    match (then, other) {
        (Bool(_), Bool(_)) | (Int(_), Int(_)) => chosen,
        (Int(_) | Long(_), Int(_) | Long(_)) => Long(wide(chosen)),
        _ => Open,
    }
}

fn binary(operator: &str, left: Constant, right: Constant) -> Constant {
    use Constant::{Bool, Int, Long, No, Open};
    match (operator, left, right) {
        (_, No, _) | (_, _, No) => No,
        (_, Open, _) | (_, _, Open) => Open,
        (_, Bool(a), Bool(b)) => match operator {
            "&&" | "&" => Bool(a & b),
            "||" | "|" => Bool(a | b),
            "^" | "!=" => Bool(a != b),
            "==" => Bool(a == b),
            _ => No,
        },
        // A shift has the type of its left side alone (JLS §15.19).
        ("<<" | ">>" | ">>>", Int(a), Int(_) | Long(_)) => {
            let by = wide(right) as u32;
            Int(match operator {
                "<<" => a.wrapping_shl(by),
                ">>" => a.wrapping_shr(by),
                _ => (a as u32).wrapping_shr(by) as i32,
            })
        }
        ("<<" | ">>" | ">>>", Long(a), Int(_) | Long(_)) => {
            let by = wide(right) as u32;
            Long(match operator {
                "<<" => a.wrapping_shl(by),
                ">>" => a.wrapping_shr(by),
                _ => (a as u64).wrapping_shr(by) as i64,
            })
        }
        (_, Int(_) | Long(_), Int(_) | Long(_)) => {
            let is_int = matches!((left, right), (Int(_), Int(_)));
            arithmetic(operator, (wide(left), wide(right)), is_int)
        }
        _ => No,
    }
}

fn wide(it: Constant) -> i64 {
    match it {
        Constant::Int(it) => i64::from(it),
        Constant::Long(it) => it,
        _ => 0,
    }
}

/// Two whole numbers, computed as `long` and cut to `int` when both are: the low bits are the same (JLS §15.17, §15.18).
fn arithmetic(operator: &str, (a, b): (i64, i64), is_int: bool) -> Constant {
    let holds = match operator {
        "==" => a == b,
        "!=" => a != b,
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        _ => {
            let found = match operator {
                "+" => a.wrapping_add(b),
                "-" => a.wrapping_sub(b),
                "*" => a.wrapping_mul(b),
                // What ends by an exception is no constant (JLS §15.29).
                "/" | "%" if b == 0 => return Constant::No,
                "/" => a.wrapping_div(b),
                "%" => a.wrapping_rem(b),
                "&" => a & b,
                "|" => a | b,
                "^" => a ^ b,
                _ => return Constant::No,
            };
            return if is_int {
                Constant::Int(found as i32)
            } else {
                Constant::Long(found)
            };
        }
    };
    Constant::Bool(holds)
}

//! java_unit — what the Java type resolver keeps of one source file (ADR-0067).
//!
//! The index pass holds the syntax tree of each file once. This module writes, from that tree, the declarations and the
//! bodies with everything a compiler reads to bind a call and nothing else: no comment, no literal value, no layout. The
//! graph stores it, so that the resolver reads neither the disk nor the syntax a second time, and a graph updated file
//! by file holds the same facts as one written at once.
//!
//! Expressions and statements live in two arenas and name each other by index. The nesting of a source file is as deep
//! as its author wrote it (a builder chain of a hundred calls), and a recursive format would have to refuse such a file.
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod annotations;
mod build_file;
mod completion;
mod constants;
mod declarations;
mod expressions;
mod generated;
mod gradle_blocks;
mod gradle_build;
mod gradle_release;
mod java_release;
mod lombok;
mod lombok_builder;
mod lombok_calls;
mod lower;
mod mentions;
#[cfg(test)]
pub(crate) use build_file::read as read_build;
pub(crate) use build_file::{is_gradle, key as module_key, Artifact, BuildFile};
pub(crate) use completion::Answer as Completion;
pub(crate) use gradle_blocks::Reach;
pub(crate) use java_release::{of_gradle, of_maven, Oldest, Parent, Told};
mod scopes;
mod statements;
mod stored;
mod type_refs;
mod type_tokens;
mod whole;

#[cfg(test)]
mod tests;

pub(crate) use lower::{lower, GraphIds};
pub(crate) use mentions::{
    configured_by, is_kept, is_of_wide_characters, is_source, renames_accessors, unread, ANY, LOST,
};
pub(crate) use stored::{length, pack, unpack, Budget};

/// Shared: a name that one declaration writes can stand in each of thousands of others.
pub(crate) type Name = std::sync::Arc<str>;
/// An index in [`Unit::exprs`].
pub(crate) type ExprId = u32;
/// An index in [`Unit::stmts`].
pub(crate) type StmtId = u32;
/// An index in [`Unit::types`].
pub(crate) type TypeId = u32;

/// The name under which a constructor is a method, as in the class file format (JVMS §2.9.1).
pub(crate) const CONSTRUCTOR: &str = "<init>";

/// One compilation unit (JLS §7.3).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Unit {
    pub(crate) package: Name,
    pub(crate) imports: Vec<Import>,
    /// Every type of the file, member, local and anonymous types included, a parent before its children.
    pub(crate) types: Vec<TypeDecl>,
    pub(crate) exprs: Vec<Expr>,
    pub(crate) stmts: Vec<Stmt>,
    /// The types that a class literal names inside an annotation, each with the type in whose body it stands.
    pub(crate) named_by_annotations: Vec<(Option<TypeId>, TypeRef)>,
    /// The names that a part which was not read may call, or that an annotation of Lombok calls; empty for a file read in
    /// full.
    pub(crate) mentions: Vec<Name>,
    /// Of a build file alone.
    pub(crate) build: Option<BuildFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Import {
    pub(crate) path: Name,
    pub(crate) is_static: bool,
    /// `import a.b.*`: `path` is `a.b`.
    pub(crate) on_demand: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TypeKind {
    Class,
    Interface,
    Enum,
    Record,
    Annotation,
    Anonymous,
}

/// The modifiers of a declaration, and what the reader noted about it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mods(pub(crate) u16);

impl Mods {
    pub(crate) const PUBLIC: Mods = Mods(1);
    pub(crate) const PROTECTED: Mods = Mods(1 << 1);
    pub(crate) const PRIVATE: Mods = Mods(1 << 2);
    pub(crate) const STATIC: Mods = Mods(1 << 3);
    pub(crate) const ABSTRACT: Mods = Mods(1 << 4);
    /// The last parameter is a variable arity parameter (JLS §8.4.1).
    pub(crate) const VARARGS: Mods = Mods(1 << 5);
    /// No source declares it: a record accessor, a member that Lombok writes.
    pub(crate) const GENERATED: Mods = Mods(1 << 6);
    /// The parser found an error inside: what is read of it proves nothing.
    pub(crate) const BROKEN: Mods = Mods(1 << 7);
    pub(crate) const HAS_BODY: Mods = Mods(1 << 8);
    pub(crate) const FINAL: Mods = Mods(1 << 9);
    /// It carries an annotation that something outside of the project may read.
    pub(crate) const MARKED: Mods = Mods(1 << 10);
    /// A type whose accessors Lombok writes.
    pub(crate) const LOMBOK: Mods = Mods(1 << 11);
    /// A type whose generated members may have other names than its annotations say.
    pub(crate) const RENAMED: Mods = Mods(1 << 12);

    pub(crate) fn has(self, other: Mods) -> bool {
        self.0 & other.0 != 0
    }

    pub(crate) fn with(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }

    pub(crate) fn when(self, holds: bool, other: Mods) -> Mods {
        if holds {
            self.with(other)
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct TypeDecl {
    pub(crate) name: Name,
    pub(crate) kind: TypeKind,
    pub(crate) mods: Mods,
    /// The type whose body holds this one.
    pub(crate) parent: Option<TypeId>,
    /// The method of `parent` whose body declares this local or anonymous type.
    pub(crate) within: Option<u32>,
    /// Declared in a body, and thus no member of `parent`.
    pub(crate) is_local: bool,
    /// The byte where its declaration starts.
    pub(crate) at: u32,
    /// The byte where the scope of its name ends, for a named local type (JLS §6.3).
    pub(crate) until: u32,
    /// The id of its node in the graph; none for a local or an anonymous type.
    pub(crate) node: Option<Name>,
    pub(crate) params: Vec<TypeParam>,
    pub(crate) extends: Vec<TypeRef>,
    pub(crate) implements: Vec<TypeRef>,
    pub(crate) fields: Vec<Field>,
    pub(crate) methods: Vec<Method>,
    pub(crate) initializers: Vec<StmtId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct TypeParam {
    pub(crate) name: Name,
    pub(crate) bounds: Vec<TypeRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Field {
    pub(crate) name: Name,
    pub(crate) ty: TypeRef,
    pub(crate) mods: Mods,
    pub(crate) init: Option<ExprId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Method {
    pub(crate) name: Name,
    pub(crate) mods: Mods,
    /// The id of its node in the graph.
    pub(crate) node: Option<Name>,
    pub(crate) type_params: Vec<TypeParam>,
    pub(crate) result: TypeRef,
    pub(crate) params: Vec<(Name, TypeRef)>,
    pub(crate) body: Option<StmtId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Prim {
    Boolean,
    Byte,
    Short,
    Char,
    Int,
    Long,
    Float,
    Double,
    Void,
}

/// A type as it is written (JLS §4). In a row: [`type_tokens`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TypeRef {
    Prim(Prim),
    /// `java.util.Map<K, V>.Entry`: each identifier with the type arguments written after it.
    /// Shared, because each variable of one declaration has it.
    Named(Arc<Vec<(Name, Vec<TypeRef>)>>),
    /// An array of as many dimensions, one at least: `[]` adds nothing to the depth of a type.
    Array(Box<TypeRef>, usize),
    /// `?`, `? extends T`.
    Extends(Option<Box<TypeRef>>),
    /// `? super T`.
    Super(Box<TypeRef>),
    /// `A & B` in a cast.
    All(Vec<TypeRef>),
    /// `A | B` in a catch clause.
    OneOf(Vec<TypeRef>),
    /// `var`, or nothing written.
    Inferred,
}

impl TypeParam {
    fn size(&self) -> usize {
        1 + self.bounds.iter().map(TypeRef::size).sum::<usize>()
    }
}

impl TypeRef {
    /// How many types and names it is made of.
    fn size(&self) -> usize {
        let all = |list: &[TypeRef]| list.iter().map(Self::size).sum::<usize>();
        1 + match self {
            Self::Named(parts) => parts.iter().map(|it| 1 + all(&it.1)).sum(),
            Self::Array(it, _) | Self::Super(it) | Self::Extends(Some(it)) => it.size(),
            Self::All(list) | Self::OneOf(list) => all(list),
            Self::Prim(_) | Self::Extends(None) | Self::Inferred => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Op {
    And,
    Or,
    /// A comparison: its value is a boolean.
    Compare,
    Plus,
    /// Any other operator of arithmetic or of bits.
    Arithmetic,
    /// The type of a shift is that of its left operand (JLS §15.19).
    Shift,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Expr {
    /// A literal, or another expression whose type is written.
    Typed(TypeRef),
    /// A literal of type `int` from 0 to 127, which is a value of every numeric type (JLS §5.2).
    Small,
    /// `true`: a loop on it ends only by a `break` (JLS §14.22). Also a condition such as `1 == 1`.
    True,
    /// The condition of a loop that may be as `true` is: a compiler knows its value from that of a constant variable.
    MaybeTrue(ExprId),
    Null,
    Name(Name),
    /// `this`, `Outer.this`.
    This(Option<TypeRef>),
    /// `super.m()`, `Type.super.m()`.
    Super(Option<TypeRef>),
    Field(ExprId, Name),
    Call(Box<Call>),
    New(Box<New>),
    /// `new T[n]{..}`, with its full type and every expression in it.
    NewArray(TypeRef, Vec<ExprId>),
    /// `{a, b}`: its type is that of the variable.
    ArrayOf(Vec<ExprId>),
    ClassOf(TypeRef),
    Lambda(Box<Lambda>),
    MethodRef(Box<MethodRef>),
    Cast(TypeRef, ExprId),
    Is(ExprId, Pattern),
    Conditional(ExprId, ExprId, ExprId),
    Binary(Op, ExprId, ExprId),
    Not(ExprId),
    /// `-x`, `~x`.
    Unary(ExprId),
    /// `i++`: unlike `-x`, a statement can be made of it (JLS §14.8).
    Step(ExprId),
    Assign(ExprId, ExprId),
    Index(ExprId, ExprId),
    Switch(Box<Switch>),
    /// `(m())` as a result: no statement is made of it, and `javac` chooses another function for it than for `m()`.
    Grouped(ExprId),
    /// What this reader does not know, with the expressions found in it.
    Unread(Vec<ExprId>),
}

/// A method invocation (JLS §15.12), or `this(..)` and `super(..)` under the name [`CONSTRUCTOR`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Call {
    /// The number of the call site in the graph.
    pub(crate) site: Option<u32>,
    pub(crate) on: Option<ExprId>,
    pub(crate) name: Name,
    pub(crate) type_args: Vec<TypeRef>,
    pub(crate) args: Vec<ExprId>,
}

/// A class instance creation (JLS §15.9), or an enum constant (JLS §8.9.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct New {
    pub(crate) site: Option<u32>,
    pub(crate) outer: Option<ExprId>,
    /// `new <T>C(..)`: those of the constructor itself.
    pub(crate) type_args: Vec<TypeRef>,
    pub(crate) ty: TypeRef,
    pub(crate) diamond: bool,
    pub(crate) args: Vec<ExprId>,
    pub(crate) body: Option<TypeId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lambda {
    pub(crate) params: Vec<(Name, TypeRef)>,
    pub(crate) body: LambdaBody,
    /// Whether the block can return a value, and whether it can end without one (JLS §15.27.2).
    pub(crate) gives: Gives,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Gives {
    pub(crate) value: bool,
    pub(crate) nothing: bool,
    /// It may be that it cannot end without one, and then it also fits a function that gives a value.
    pub(crate) is_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) enum LambdaBody {
    Expr(ExprId),
    Block(StmtId),
}

/// `on::name` (JLS §15.13). `on` is a type where the syntax alone tells it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MethodRef {
    pub(crate) site: Option<u32>,
    pub(crate) on: RefTarget,
    pub(crate) name: Name,
    /// `A::<String>m`
    pub(crate) type_args: Vec<TypeRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum RefTarget {
    Expr(ExprId),
    Type(TypeRef),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Pattern {
    /// `Type name`, or a type alone after `instanceof`.
    Type(TypeRef, Option<Name>),
    Record(TypeRef, Vec<Pattern>),
    Any,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Switch {
    pub(crate) on: ExprId,
    pub(crate) arms: Vec<Arm>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Arm {
    pub(crate) patterns: Vec<Pattern>,
    pub(crate) guard: Option<ExprId>,
    /// `case X -> value;`
    pub(crate) value: Option<ExprId>,
    pub(crate) body: Vec<StmtId>,
    /// `->`: its body is a scope of its own; the groups of `:` share the one of the switch.
    pub(crate) arrow: bool,
    pub(crate) is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Stmt {
    Local(TypeRef, Vec<Declarator>),
    Expr(ExprId),
    Block(Vec<StmtId>),
    If(ExprId, StmtId, Option<StmtId>),
    While(ExprId, StmtId),
    /// The body runs before the condition.
    DoWhile(StmtId, ExprId),
    For(Box<For>),
    ForEach(Box<ForEach>),
    Try(Box<Try>),
    Return(Option<ExprId>),
    Yield(ExprId),
    Throw(ExprId),
    /// With its label.
    Break(Option<Name>),
    Continue(Option<Name>),
    Type(TypeId),
    Labeled(Name, StmtId),
    /// An assertion, `synchronized`, and what this reader does not know: its parts, in order.
    Parts(Vec<ExprId>, Vec<StmtId>),
}

/// A variable of a local declaration, with its own dimensions already in its type when they are written after its name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Declarator {
    pub(crate) name: Name,
    pub(crate) dimensions: u8,
    pub(crate) init: Option<ExprId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct For {
    pub(crate) init: Vec<StmtId>,
    pub(crate) condition: Option<ExprId>,
    pub(crate) update: Vec<ExprId>,
    pub(crate) body: StmtId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ForEach {
    pub(crate) ty: TypeRef,
    pub(crate) name: Name,
    pub(crate) over: ExprId,
    pub(crate) body: StmtId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Try {
    /// Declarations, or expressions that name a variable declared before.
    pub(crate) resources: Vec<StmtId>,
    pub(crate) body: StmtId,
    pub(crate) catches: Vec<(TypeRef, Name, StmtId)>,
    pub(crate) finally: Option<StmtId>,
}

impl Unit {
    pub(crate) fn expr(&self, id: ExprId) -> &Expr {
        self.exprs.get(id as usize).unwrap_or(&Expr::Null)
    }

    pub(crate) fn stmt(&self, id: StmtId) -> &Stmt {
        static NOTHING: Stmt = Stmt::Block(Vec::new());
        self.stmts.get(id as usize).unwrap_or(&NOTHING)
    }
}

impl TypeRef {
    /// `name` alone, as the source would write it.
    pub(crate) fn named(name: impl Into<Name>) -> TypeRef {
        TypeRef::Named(vec![(name.into(), Vec::new())].into())
    }

    /// A type given by its full name: `java.lang.String`.
    pub(crate) fn qualified(path: &str) -> TypeRef {
        let names = path.split('.').map(|it| (it.into(), Vec::new()));
        TypeRef::Named(Arc::new(names.collect()))
    }

    pub(crate) fn array(self, dimensions: usize) -> TypeRef {
        let (of, before) = match self {
            TypeRef::Array(of, before) => (of, before),
            it if dimensions == 0 => return it,
            it => (Box::new(it), 0),
        };
        let all = before.saturating_add(dimensions);
        TypeRef::Array(of, all.min(type_refs::MOST_DIMENSIONS))
    }
}

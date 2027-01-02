//! A [`TypeRef`] in a row of the graph: the tokens of the type one after another, each after those that it is made of. A
//! tree of JSON would be as deep as the type, and serde_json reads 127 levels: a source that nests a type 30 times had no
//! row, and nothing that it says was read.
use super::type_refs::MOST_DIMENSIONS;
use super::{Name, Prim, TypeRef};
use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// How deep a type may be: the walks of one descend as many levels.
/// source: the bound of the parser, which gives each type argument two levels of the syntax tree.
const DEEPEST: usize = crate::parser::MAX_TREE_DEPTH;

/// What is made of the types before it. The names are short: a row holds thousands of them.
#[derive(Serialize, Deserialize)]
enum Token {
    #[serde(rename = "P")]
    Prim(Prim),
    /// A name, of as many type arguments.
    #[serde(rename = "N")]
    First(Name, usize),
    /// The next name of a longer one: `Entry` in `Map<K, V>.Entry`.
    #[serde(rename = "M")]
    Next(Name, usize),
    /// An array of as many dimensions.
    #[serde(rename = "A")]
    Array(usize),
    /// `?`
    #[serde(rename = "Q")]
    Any,
    #[serde(rename = "E")]
    Extends,
    #[serde(rename = "S")]
    Super,
    All(usize),
    OneOf(usize),
    #[serde(rename = "I")]
    Inferred,
}

impl Serialize for TypeRef {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut tokens = Vec::new();
        write(self, &mut tokens);
        tokens.serialize(to)
    }
}

fn write(ty: &TypeRef, to: &mut Vec<Token>) {
    let all = |list: &[TypeRef], to: &mut Vec<Token>| list.iter().for_each(|it| write(it, to));
    let token = match ty {
        TypeRef::Prim(it) => Token::Prim(*it),
        TypeRef::Named(names) => {
            let mut token = Token::First as fn(Name, usize) -> Token;
            for (name, args) in names.iter() {
                all(args, to);
                to.push(token(name.clone(), args.len()));
                token = Token::Next;
            }
            return;
        }
        TypeRef::Array(of, dimensions) => {
            write(of, to);
            Token::Array(*dimensions)
        }
        TypeRef::Extends(None) => Token::Any,
        TypeRef::Extends(Some(of)) => {
            write(of, to);
            Token::Extends
        }
        TypeRef::Super(of) => {
            write(of, to);
            Token::Super
        }
        TypeRef::All(list) => {
            all(list, to);
            Token::All(list.len())
        }
        TypeRef::OneOf(list) => {
            all(list, to);
            Token::OneOf(list.len())
        }
        TypeRef::Inferred => Token::Inferred,
    };
    to.push(token);
}

impl<'de> Deserialize<'de> for TypeRef {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let tokens = Vec::<Token>::deserialize(from)?;
        let mut made = Made::default();
        let is_sound = tokens.into_iter().all(|it| made.add(it).is_some());
        let only = made.0.pop().filter(|_| is_sound && made.0.is_empty());
        only.map(|it| it.0)
            .ok_or_else(|| D::Error::custom("the tokens make no type"))
    }
}

/// The types that no token has taken yet, each with its depth.
#[derive(Default)]
struct Made(Vec<(TypeRef, usize)>);

impl Made {
    fn add(&mut self, token: Token) -> Option<()> {
        let (ty, below) = match token {
            Token::Prim(it) => (TypeRef::Prim(it), 0),
            Token::First(name, count) => {
                let (args, below) = self.take(count)?;
                (TypeRef::Named(vec![(name, args)].into()), below)
            }
            Token::Next(name, count) => {
                let (args, below) = self.take(count)?;
                let (TypeRef::Named(mut names), before) = self.0.pop()? else {
                    return None;
                };
                Arc::make_mut(&mut names).push((name, args));
                (TypeRef::Named(names), below.max(before - 1))
            }
            Token::Array(dimensions) if (1..=MOST_DIMENSIONS).contains(&dimensions) => {
                self.of(|it| TypeRef::Array(it, dimensions))?
            }
            Token::Array(_) => return None,
            Token::Any => (TypeRef::Extends(None), 0),
            Token::Extends => self.of(|it| TypeRef::Extends(Some(it)))?,
            Token::Super => self.of(TypeRef::Super)?,
            Token::All(count) => self.take(count).map(|it| (TypeRef::All(it.0), it.1))?,
            Token::OneOf(count) => self.take(count).map(|it| (TypeRef::OneOf(it.0), it.1))?,
            Token::Inferred => (TypeRef::Inferred, 0),
        };
        self.0.push((ty, below + 1));
        (below < DEEPEST).then_some(())
    }

    fn of(&mut self, make: impl Fn(Box<TypeRef>) -> TypeRef) -> Option<(TypeRef, usize)> {
        let (of, depth) = self.0.pop()?;
        Some((make(Box::new(of)), depth))
    }

    /// The last `count` types, and the depth of the deepest.
    fn take(&mut self, count: usize) -> Option<(Vec<TypeRef>, usize)> {
        let list = self.0.split_off(self.0.len().checked_sub(count)?);
        let deepest = list.iter().map(|it| it.1).max().unwrap_or(0);
        Some((list.into_iter().map(|it| it.0).collect(), deepest))
    }
}

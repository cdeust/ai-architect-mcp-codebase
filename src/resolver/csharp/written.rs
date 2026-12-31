//! The texts that the C# walker writes, read back: a type, a signature, the shape of a call (ADR-0069).

/// A type as the source writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Written {
    /// `A.B<C>`: each part with its arguments.
    Named(Vec<(String, Vec<Written>)>),
    Array(Box<Written>),
    Tuple(Vec<Written>),
    /// `T?`: another type for a structure, the same one for a class.
    Nullable(Box<Written>),
    Unknown,
}

/// `text` cut at each `mark` that no bracket holds.
pub(super) fn split(text: &str, mark: char) -> Vec<&str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0i32, 0);
    for (at, c) in text.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            _ if c == mark && depth == 0 => {
                parts.push(&text[start..at]);
                start = at + c.len_utf8();
            }
            _ => {}
        }
    }
    if !text.is_empty() {
        parts.push(&text[start..]);
    }
    parts
}

/// The most levels of a type that are read. A deeper one is unknown.
// source: ADR-0069, a bound on the recursion.
const DEEPEST_TYPE: usize = 32;

impl Written {
    pub(super) fn parse(text: &str) -> Written {
        Self::parse_at(text, 0)
    }

    fn parse_at(text: &str, depth: usize) -> Written {
        let text = text.trim();
        if text.is_empty() || text == "?" || depth > DEEPEST_TYPE {
            return Written::Unknown;
        }
        let inner = |it: &str| Self::parse_at(it, depth + 1);
        if let Some(plain) = text.strip_suffix('?') {
            return Written::Nullable(Box::new(inner(plain)));
        }
        if let Some(element) = text.strip_suffix("[]") {
            return Written::Array(Box::new(inner(element)));
        }
        if let Some(elements) = text.strip_prefix('(').and_then(|it| it.strip_suffix(')')) {
            return Written::Tuple(split(elements, ',').into_iter().map(inner).collect());
        }
        let part = |it: &str| match it.split_once('<') {
            Some((name, arguments)) => {
                let arguments = arguments.strip_suffix('>').unwrap_or(arguments);
                (
                    name.to_string(),
                    split(arguments, ',').into_iter().map(inner).collect(),
                )
            }
            None => (it.to_string(), Vec::new()),
        };
        Written::Named(split(text, '.').into_iter().map(part).collect())
    }
}

/// `T:IFoo&Bar`, a type parameter and what it must be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Generic {
    pub(super) name: String,
    pub(super) bounds: Vec<Written>,
}

/// One parameter of a signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Parameter {
    pub(super) name: String,
    pub(super) of: Written,
    pub(super) is_receiver: bool,
    /// `params T[] rest`.
    pub(super) is_rest: bool,
    pub(super) is_optional: bool,
}

/// `static constructor <T:IFoo>(this T it, int count=, params string[] rest)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Signature {
    pub(super) words: Vec<String>,
    pub(super) generics: Vec<Generic>,
    pub(super) parameters: Vec<Parameter>,
}

impl Signature {
    pub(super) fn parse(text: &str) -> Signature {
        let head = text.find(['<', '(']).unwrap_or(text.len());
        let (words, rest) = text.split_at(head);
        // The parameters begin at the first `(` that no `<` holds.
        let mut depth = 0i32;
        let open = rest.char_indices().find(|(_, c)| {
            match c {
                '<' => depth += 1,
                '>' => depth -= 1,
                _ => {}
            }
            *c == '(' && depth == 0
        });
        let open = open.map_or(rest.len(), |(at, _)| at);
        let (generics, parameters) = rest.split_at(open);
        let generics = generics
            .trim()
            .strip_prefix('<')
            .and_then(|it| it.strip_suffix('>'));
        let parameters = parameters
            .strip_prefix('(')
            .and_then(|it| it.strip_suffix(')'));
        Signature {
            words: words.split_whitespace().map(ToString::to_string).collect(),
            generics: split(generics.unwrap_or(""), ',')
                .into_iter()
                .map(generic)
                .collect(),
            parameters: split(parameters.unwrap_or(""), ',')
                .into_iter()
                .map(parameter)
                .collect(),
        }
    }

    /// The type parameters it brings in scope, as `world::scope_of` gives them.
    pub(super) fn scope(&self) -> Vec<String> {
        let is_structure =
            |it: &Generic| it.bounds.iter().any(|it| *it == Written::parse("struct"));
        let words = self.generics.iter().flat_map(|it| {
            let maybe = is_structure(it).then(|| format!("{}?", it.name));
            std::iter::once(it.name.clone()).chain(maybe)
        });
        words.collect()
    }

    pub(super) fn is(&self, word: &str) -> bool {
        self.words.iter().any(|it| it == word)
    }
}

fn generic(text: &str) -> Generic {
    let (name, bounds) = text.split_once(':').unwrap_or((text, ""));
    Generic {
        name: name.trim().to_string(),
        bounds: split(bounds, '&').into_iter().map(Written::parse).collect(),
    }
}

fn parameter(text: &str) -> Parameter {
    let words: Vec<&str> = text.split_whitespace().collect();
    let name = words.last().copied().unwrap_or("");
    let of = words.len().checked_sub(2).and_then(|at| words.get(at));
    Parameter {
        name: name.trim_end_matches('=').to_string(),
        of: of.map_or(Written::Unknown, |it| Written::parse(it)),
        is_receiver: words.contains(&"this"),
        is_rest: words.contains(&"params"),
        is_optional: name.ends_with('='),
    }
}

/// What a site says of its call: `member<int>(=x;:string;named~λ)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shape<'s> {
    /// `direct`, `member`, `new` or `group`.
    pub(super) form: &'s str,
    /// The type arguments that the call writes.
    pub(super) generics: Vec<Written>,
    /// Each argument: the name it is given by, and its chain (`?` when unknown).
    pub(super) arguments: Vec<(Option<&'s str>, &'s str)>,
}

impl<'s> Shape<'s> {
    pub(super) fn parse(text: &'s str) -> Shape<'s> {
        let head = text.find(['<', '(']).unwrap_or(text.len());
        let (form, rest) = text.split_at(head);
        let (generics, rest) = leading_generics(rest);
        let arguments = rest.strip_prefix('(').and_then(|it| it.strip_suffix(')'));
        // A value can begin with `~` too (`~|in.0.F(1)`): there, no name comes before.
        let argument = |it: &'s str| match it.split_once('~') {
            Some((name, value)) if !name.is_empty() => (Some(name), value),
            _ => (None, it),
        };
        Shape {
            form,
            generics,
            arguments: split(arguments.unwrap_or(""), ';')
                .into_iter()
                .map(argument)
                .collect(),
        }
    }
}

/// `<A,B>` at the start of `text`, and what follows it.
pub(super) fn leading_generics(text: &str) -> (Vec<Written>, &str) {
    let mut depth = 0i32;
    for (at, c) in text.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            let inner = text[..at].strip_prefix('<');
            let Some(inner) = inner else {
                return (Vec::new(), text);
            };
            let written = split(inner, ',').into_iter().map(Written::parse).collect();
            return (written, &text[at + 1..]);
        }
    }
    (Vec::new(), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Written {
        Written::Named(vec![(name.to_string(), Vec::new())])
    }

    #[test]
    fn a_type_is_read_with_its_arguments() {
        let list = Written::Named(vec![
            ("A".to_string(), Vec::new()),
            (
                "List".to_string(),
                vec![named("int"), Written::Array(Box::new(named("B")))],
            ),
        ]);
        assert_eq!(Written::parse("A.List<int,B[]>"), list);
        assert_eq!(
            Written::parse("(int,B)"),
            Written::Tuple(vec![named("int"), named("B")])
        );
        assert_eq!(Written::parse("?"), Written::Unknown);
        let maybe = |it| Written::Nullable(Box::new(it));
        assert_eq!(
            Written::parse("int?[]"),
            Written::Array(Box::new(maybe(named("int"))))
        );
        assert_eq!(
            Written::parse("(int,B)?"),
            maybe(Written::Tuple(vec![named("int"), named("B")]))
        );
    }

    #[test]
    fn a_signature_is_read_with_its_bounds_and_defaults() {
        let read = Signature::parse(
            "static <T:IFoo<int>&Bar,U>(this T it, (int,U) pair=, params string[] rest)",
        );
        assert!(read.is("static") && !read.is("constructor"));
        assert_eq!(read.generics.len(), 2);
        assert_eq!(
            read.generics[0].bounds,
            [Written::parse("IFoo<int>"), named("Bar")]
        );
        let flags = |it: &Parameter| (it.name.clone(), it.is_receiver, it.is_optional, it.is_rest);
        let read: Vec<_> = read.parameters.iter().map(flags).collect();
        let given = |name: &str, a, b, c| (name.to_string(), a, b, c);
        assert_eq!(
            read,
            [
                given("it", true, false, false),
                given("pair", false, true, false),
                given("rest", false, false, true)
            ]
        );
        assert_eq!(Signature::parse("primary ()").parameters, []);
    }

    #[test]
    fn a_shape_is_read_with_its_arguments() {
        let read = Shape::parse("member<int,A<B>>(=x|.F(2);named~λ;?)");
        assert_eq!((read.form, read.generics.len()), ("member", 2));
        assert_eq!(
            read.arguments,
            [(None, "=x|.F(2)"), (Some("named"), "λ"), (None, "?")]
        );
        assert_eq!(Shape::parse("group").arguments, []);
        assert_eq!(Shape::parse("direct()").arguments, []);
    }
}

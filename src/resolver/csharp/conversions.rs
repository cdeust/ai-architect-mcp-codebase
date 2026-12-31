//! How one type of the .NET library converts to another (ADR-0069): what tells two overloads apart.
// source: learn.microsoft.com/dotnet/api (.NET 8), the page of each type named here; ECMA-334 where it says so.

use super::library::{is_in, COLLECTIONS, DELEGATES, DICTIONARIES};

/// What a list, an array or a dictionary is, beside itself.
const HELD_AS: [(&str, &[&str]); 7] = [
    (
        "[]",
        &[
            "ICollection",
            "IList",
            "IReadOnlyCollection",
            "IReadOnlyList",
            "Span",
            "ReadOnlySpan",
        ],
    ),
    (
        "List",
        &[
            "ICollection",
            "IList",
            "IReadOnlyCollection",
            "IReadOnlyList",
        ],
    ),
    (
        "HashSet",
        &["ICollection", "ISet", "IReadOnlyCollection", "IReadOnlySet"],
    ),
    ("IList", &["ICollection"]),
    ("IReadOnlyList", &["IReadOnlyCollection"]),
    (
        "Dictionary",
        &[
            "ICollection",
            "IDictionary",
            "IReadOnlyCollection",
            "IReadOnlyDictionary",
        ],
    ),
    ("IDictionary", &["ICollection"]),
];

/// Types that no other type converts to without a cast, and that convert to nothing but their bases.
const CLOSED: [&str; 29] = [
    "Assembly",
    "CancellationToken",
    "CancellationTokenSource",
    "CultureInfo",
    "DateTime",
    "DateTimeOffset",
    "DbCommand",
    "DbConnection",
    "DbDataReader",
    "Encoding",
    "FieldInfo",
    "Guid",
    "IDataReader",
    "IDbCommand",
    "IDbConnection",
    "IDbTransaction",
    "IFormatProvider",
    "KeyValuePair",
    "MemberInfo",
    "MethodInfo",
    "ParameterInfo",
    "PropertyInfo",
    "Stream",
    "StringBuilder",
    "TextReader",
    "TextWriter",
    "TimeSpan",
    "Type",
    "Uri",
];

/// The base of a type of `CLOSED`, or an interface it has.
const CLOSED_BASES: [(&str, &str); 10] = [
    ("CultureInfo", "IFormatProvider"),
    ("DateTime", "DateTimeOffset"),
    ("DbCommand", "IDbCommand"),
    ("DbConnection", "IDbConnection"),
    ("DbDataReader", "IDataReader"),
    ("FieldInfo", "MemberInfo"),
    ("MethodInfo", "MemberInfo"),
    ("PropertyInfo", "MemberInfo"),
    ("StringWriter", "TextWriter"),
    ("Type", "MemberInfo"),
];

/// source: ECMA-334 §8.3.6 to §8.3.8.
const NUMBERS: [&str; 12] = [
    "sbyte", "byte", "short", "ushort", "int", "uint", "long", "ulong", "char", "float", "double",
    "decimal",
];

/// source: ECMA-334 §10.2.3 (implicit numeric conversions).
const WIDENED: [(&str, &[&str]); 10] = [
    (
        "sbyte",
        &["short", "int", "long", "float", "double", "decimal"],
    ),
    (
        "byte",
        &[
            "short", "ushort", "int", "uint", "long", "ulong", "float", "double", "decimal",
        ],
    ),
    ("short", &["int", "long", "float", "double", "decimal"]),
    (
        "ushort",
        &["int", "uint", "long", "ulong", "float", "double", "decimal"],
    ),
    ("int", &["long", "float", "double", "decimal"]),
    ("uint", &["long", "ulong", "float", "double", "decimal"]),
    ("long", &["float", "double", "decimal"]),
    ("ulong", &["float", "double", "decimal"]),
    (
        "char",
        &[
            "ushort", "int", "uint", "long", "ulong", "float", "double", "decimal",
        ],
    ),
    ("float", &["double"]),
];

/// The types that hold a text and give it without a cast.
const TEXT_HOLDERS: [&str; 4] = [
    "LocalizedString",
    "PathString",
    "StringSegment",
    "StringValues",
];

/// How a value of one type of the library stands to another one of a different name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Relation {
    Never,
    Unknown,
    /// Converted, whatever the arguments.
    Always,
    /// Converted when the arguments of both are the same.
    SameArguments,
}

pub(super) fn relation(from: &str, to: &str) -> Relation {
    let is_collection = |name: &str| is_in(&COLLECTIONS, name) || is_in(&DICTIONARIES, name);
    let is_delegate =
        |name: &str| DELEGATES.iter().any(|(own, _)| *own == name) || name == "Expression";
    let is_error = |name: &str| name.ends_with("Exception");
    let is_closed = |name: &str| is_in(&CLOSED, name) || is_delegate(name) || is_error(name);
    let is_value = |name: &str| is_number(name) || name == "bool";
    if is_number(from) && is_number(to) {
        return numbers(from, to);
    }
    let is_any_delegate = is_delegate(from) && (to == "Delegate" || to == "MulticastDelegate");
    if CLOSED_BASES.contains(&(from, to))
        || is_any_delegate
        || (is_error(from) && to == "Exception")
    {
        return Relation::Always;
    }
    if from == "object" {
        return Relation::Never;
    }
    if is_collection(from) && is_collection(to) {
        return collections(from, to);
    }
    match (from, to) {
        ("string", "IEnumerable" | "ReadOnlySpan") => Relation::Unknown,
        ("()", other) | (other, "()")
            if is_closed(other) || is_collection(other) || is_value(other) =>
        {
            Relation::Never
        }
        (_, "string") if is_in(&TEXT_HOLDERS, from) => Relation::Unknown,
        // source: ECMA-334 §10.2.8 (what an interface converts to), §10.5.2 (no type converts one by an operator).
        _ if is_interface(from) && !is_interface(to) => Relation::Never,
        _ if is_error(from) && is_error(to) => Relation::Unknown,
        _ => {
            let is_known = |name: &str| {
                is_closed(name) || is_collection(name) || is_value(name) || name == "string"
            };
            match is_known(from) && is_known(to) {
                true => Relation::Never,
                false => Relation::Unknown,
            }
        }
    }
}

/// `IDisposable`, and not `IPAddress` nor `IOException`: each interface of .NET is named so, and any other name says
/// nothing.
fn is_interface(name: &str) -> bool {
    let mut letters = name.chars();
    letters.next() == Some('I')
        && letters.next().is_some_and(char::is_uppercase)
        && letters.next().is_some_and(char::is_lowercase)
}

fn numbers(from: &str, to: &str) -> Relation {
    let widened = WIDENED.iter().find(|(own, _)| *own == from);
    match widened {
        Some((_, all)) if all.contains(&to) => Relation::Always,
        // A constant converts to any type it fits in. source: ECMA-334 §10.2.11.
        _ if matches!(from, "int" | "number") && to != "char" => Relation::Unknown,
        _ if to == "number" => Relation::Unknown,
        _ => Relation::Never,
    }
}

fn collections(from: &str, to: &str) -> Relation {
    let held = HELD_AS.iter().find(|(own, _)| *own == from);
    match held {
        _ if to == "IEnumerable" => Relation::SameArguments,
        Some((_, all)) if all.contains(&to) => Relation::SameArguments,
        Some(_) => Relation::Never,
        // No collection is an array.
        None if to == "[]" => Relation::Never,
        None => Relation::Unknown,
    }
}

/// Whether `one` is the better of two numeric types that both take an argument.
// source: ECMA-334 §12.6.4.7 (better conversion target): what converts to the other, then signed over unsigned.
pub(super) fn is_better_number(one: &str, other: &str) -> bool {
    let is_whole = |name: &str| is_in(&["sbyte", "short", "int", "long"], name);
    let is_unsigned = |name: &str| is_in(&["byte", "ushort", "uint", "ulong"], name);
    let widens = |from: &str, to: &str| numbers(from, to) == Relation::Always;
    widens(one, other) || (is_whole(one) && is_unsigned(other) && !widens(other, one))
}

pub(super) fn is_number(name: &str) -> bool {
    is_in(&NUMBERS, name) || name == "number"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_widens_and_never_narrows() {
        assert_eq!(relation("sbyte", "long"), Relation::Always);
        assert_eq!(relation("double", "float"), Relation::Never);
        assert_eq!(
            relation("int", "byte"),
            Relation::Unknown,
            "a constant can fit"
        );
        assert_eq!(relation("char", "string"), Relation::Never);
    }

    #[test]
    fn a_list_is_no_array_and_an_array_is_a_sequence() {
        assert_eq!(relation("List", "[]"), Relation::Never);
        assert_eq!(relation("[]", "IEnumerable"), Relation::SameArguments);
        assert_eq!(relation("List", "IReadOnlyList"), Relation::SameArguments);
        assert_eq!(relation("StringValues", "string"), Relation::Unknown);
        assert_eq!(relation("TimeSpan", "DateTime"), Relation::Never);
        assert_eq!(
            relation("SomethingElse", "string"),
            Relation::Unknown,
            "a library can say otherwise"
        );
    }
}

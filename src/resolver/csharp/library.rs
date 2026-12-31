//! What the resolver knows of the .NET library, whose source no repository holds (ADR-0069): its collections and its
//! delegates, and the members that lead from one value of the repository to another.
// source: learn.microsoft.com/dotnet/api (.NET 8), the page of each type named here; ECMA-334 where it says so.

use super::conversions::is_number;
use super::world::Type;

/// The interfaces and classes whose last argument is the type of their elements: each implements `IEnumerable<T>`.
pub(super) const COLLECTIONS: [&str; 30] = [
    "[]",
    "IEnumerable",
    "ICollection",
    "IList",
    "List",
    "IReadOnlyCollection",
    "IReadOnlyList",
    "HashSet",
    "ISet",
    "IReadOnlySet",
    "SortedSet",
    "Queue",
    "Stack",
    "LinkedList",
    "Collection",
    "ReadOnlyCollection",
    "ObservableCollection",
    "IQueryable",
    "IOrderedEnumerable",
    "IOrderedQueryable",
    "ConcurrentBag",
    "ConcurrentQueue",
    "ConcurrentStack",
    "BlockingCollection",
    "ImmutableArray",
    "ImmutableList",
    "IAsyncEnumerable",
    "Span",
    "ReadOnlySpan",
    "ArraySegment",
];

pub(super) const DICTIONARIES: [&str; 6] = [
    "Dictionary",
    "IDictionary",
    "IReadOnlyDictionary",
    "ConcurrentDictionary",
    "SortedDictionary",
    "ImmutableDictionary",
];

const TASKS: [&str; 4] = [
    "Task",
    "ValueTask",
    "ConfiguredTaskAwaitable",
    "ConfiguredValueTaskAwaitable",
];

/// The structures of the library: `DateTime?` is another type than `DateTime`, and `Uri?` is `Uri`.
const STRUCTURES: [&str; 14] = [
    "CancellationToken",
    "DateOnly",
    "DateTime",
    "DateTimeOffset",
    "Guid",
    "ImmutableArray",
    "KeyValuePair",
    "ReadOnlySpan",
    "Span",
    "TimeOnly",
    "TimeSpan",
    "BigInteger",
    "()",
    "ValueTask",
];

/// The delegates of the library, with the number of parameters of those that have no list of them.
pub(super) const DELEGATES: [(&str, Option<usize>); 9] = [
    ("Action", None),
    ("Func", None),
    ("Predicate", Some(1)),
    ("Converter", Some(1)),
    ("Comparison", Some(2)),
    ("EventHandler", Some(2)),
    ("ThreadStart", Some(0)),
    ("TimerCallback", Some(1)),
    ("Delegate", None),
];

/// The methods of `System.Linq` that give one element, and those that give a sequence of the same elements. The
/// asynchronous ones of Entity Framework Core have the same names, with `Async`.
const ONE_ELEMENT: [&str; 9] = [
    "ElementAt",
    "ElementAtOrDefault",
    "First",
    "FirstOrDefault",
    "Last",
    "LastOrDefault",
    "Single",
    "SingleOrDefault",
    "Find",
];
const SAME_ELEMENTS: [&str; 21] = [
    "Append",
    "AsEnumerable",
    "AsNoTracking",
    "AsQueryable",
    "Concat",
    "DefaultIfEmpty",
    "Distinct",
    "Except",
    "Include",
    "Intersect",
    "OrderBy",
    "OrderByDescending",
    "Prepend",
    "Reverse",
    "Skip",
    "SkipWhile",
    "Take",
    "TakeWhile",
    "ThenBy",
    "ThenByDescending",
    "Where",
];

/// The other methods whose function takes an element first.
const PER_ELEMENT: [&str; 24] = [
    "All",
    "Any",
    "Average",
    "Count",
    "CountBy",
    "DistinctBy",
    "Exists",
    "FindAll",
    "FindIndex",
    "ForEach",
    "GroupBy",
    "LongCount",
    "Max",
    "MaxBy",
    "Min",
    "MinBy",
    "RemoveAll",
    "Select",
    "SelectMany",
    "Sum",
    "ToDictionary",
    "ToLookup",
    "TrueForAll",
    "Zip",
];

/// The members of a type of the library that give a value of that very type.
const OF_ITS_OWN_TYPE: [&str; 20] = [
    "Default",
    "Empty",
    "Instance",
    "InvariantCulture",
    "CurrentCulture",
    "CurrentUICulture",
    "MaxValue",
    "MinValue",
    "None",
    "Now",
    "Ordinal",
    "OrdinalIgnoreCase",
    "Today",
    "UTF8",
    "UnixEpoch",
    "UtcNow",
    "Zero",
    "FromMilliseconds",
    "FromMinutes",
    "FromSeconds",
];

/// The methods that `Type` and `List<T>` have: they come before an extension method of the same name.
// source: learn.microsoft.com/dotnet/api/system.type and system.collections.generic.list-1.
const OWN_METHODS: [(&str, &[&str]); 3] = [
    (
        "Type",
        &[
            "GetConstructor",
            "GetConstructors",
            "GetField",
            "GetFields",
            "GetGenericArguments",
            "GetInterfaces",
            "GetMember",
            "GetMembers",
            "GetMethod",
            "GetMethods",
            "GetProperties",
            "GetProperty",
            "IsAssignableFrom",
            "IsInstanceOfType",
            "IsSubclassOf",
        ],
    ),
    (
        "List",
        &[
            "Add", "AddRange", "Clear", "Contains", "Find", "FindAll", "ForEach", "IndexOf",
            "Insert", "Remove", "RemoveAt", "Reverse", "Sort", "ToArray",
        ],
    ),
    (
        "string",
        &[
            "Contains",
            "EndsWith",
            "Equals",
            "Replace",
            "Split",
            "StartsWith",
            "Substring",
            "Trim",
        ],
    ),
];

pub(super) fn is_in(all: &[&str], name: &str) -> bool {
    all.contains(&name)
}

/// Whether the library has a structure of that name: only then is `T?` another type than `T`.
pub(super) fn is_structure(name: &str) -> bool {
    is_number(name) || name == "bool" || is_in(&STRUCTURES, name)
}

pub(super) fn has_method(of: &str, name: &str) -> bool {
    OWN_METHODS
        .iter()
        .any(|(own, all)| *own == of && is_in(all, name))
}

pub(super) fn named(name: &str, arguments: Vec<Type>) -> Type {
    Type::Foreign(name.to_string(), arguments)
}

/// The type of the elements of a collection.
pub(super) fn element_of(of: &Type) -> Option<Type> {
    let Type::Foreign(name, given) = of else {
        return None;
    };
    if is_in(&DICTIONARIES, name) && given.len() == 2 {
        return Some(named("KeyValuePair", given.clone()));
    }
    match given.as_slice() {
        [one] if is_in(&COLLECTIONS, name) => Some(one.clone()),
        _ => None,
    }
}

/// `of[…]`.
pub(super) fn indexed(of: &Type) -> Option<Type> {
    match of {
        Type::Foreign(name, given) if is_in(&DICTIONARIES, name) => given.get(1).cloned(),
        of => element_of(of),
    }
}

/// What `await` gives of a task: its result, or nothing for a task without one.
pub(super) fn awaited(of: &Type) -> Option<Type> {
    match of {
        Type::Foreign(name, given) if is_in(&TASKS, name) => Some(
            given
                .first()
                .cloned()
                .unwrap_or_else(|| named("void", Vec::new())),
        ),
        _ => None,
    }
}

/// The field or property `name` of a value of the library.
pub(super) fn value_in(of: &Type, name: &str) -> Option<Type> {
    let Type::Foreign(own, given) = of else {
        return None;
    };
    let all = |it: &Type| named("IEnumerable", vec![it.clone()]);
    let is_map = is_in(&DICTIONARIES, own);
    match (own.as_str(), name, given.as_slice()) {
        ("Task" | "ValueTask", "Result", [one]) => Some(one.clone()),
        ("Lazy" | "AsyncLocal" | "ThreadLocal" | "Nullable", "Value", [one]) => Some(one.clone()),
        ("KeyValuePair", "Key", [key, _]) => Some(key.clone()),
        ("KeyValuePair", "Value", [_, value]) => Some(value.clone()),
        ("Nullable", "HasValue", _) => Some(named("bool", Vec::new())),
        (_, "Keys", [key, _]) if is_map => Some(all(key)),
        (_, "Values", [_, value]) if is_map => Some(all(value)),
        ("string", "Length", _) => Some(named("int", Vec::new())),
        (_, "Length" | "Count", _) if is_map || element_of(of).is_some() => {
            Some(named("int", Vec::new()))
        }
        ("Exception", "Message", _) => Some(named("string", Vec::new())),
        _ => None,
    }
}

/// `CancellationToken.None`, `string.Empty`, `TimeSpan.FromSeconds(1)`.
pub(super) fn static_member(of: &Type, name: &str) -> Option<Type> {
    let is_plain = matches!(of, Type::Foreign(_, given) if given.is_empty());
    (is_plain && is_in(&OF_ITS_OWN_TYPE, name)).then(|| of.clone())
}

/// The result of the method `name` of a value of the library.
pub(super) fn result_of(of: &Type, name: &str) -> Option<Type> {
    if let Some(of_all) = result_of_object(name) {
        return Some(of_all);
    }
    let Type::Foreign(own, given) = of else {
        return None;
    };
    if own == "Type" {
        return member_of_type(name).map(|it| named(it, Vec::new()));
    }
    if let ("Nullable", "GetValueOrDefault", [one]) = (own.as_str(), name, given.as_slice()) {
        return Some(one.clone());
    }
    let one = element_of(of)?;
    let (plain, is_task) = match name.strip_suffix("Async") {
        Some(plain) => (plain, true),
        None => (name, false),
    };
    let found = match plain {
        _ if is_in(&ONE_ELEMENT, plain) => one,
        _ if is_in(&SAME_ELEMENTS, plain) => named("IEnumerable", vec![one]),
        "ToList" => named("List", vec![one]),
        "ToArray" => named("[]", vec![one]),
        "ToHashSet" => named("HashSet", vec![one]),
        "Count" | "IndexOf" => named("int", Vec::new()),
        "Any" | "All" | "Contains" => named("bool", Vec::new()),
        _ => return None,
    };
    Some(match is_task {
        true => named("Task", vec![found]),
        false => found,
    })
}

/// source: learn.microsoft.com/dotnet/api/system.type, one method for each kind of member.
fn member_of_type(method: &str) -> Option<&'static str> {
    match method {
        "GetProperty" => Some("PropertyInfo"),
        "GetField" => Some("FieldInfo"),
        "GetMethod" => Some("MethodInfo"),
        _ => None,
    }
}

/// source: learn.microsoft.com/dotnet/api/system.object.
pub(super) fn result_of_object(name: &str) -> Option<Type> {
    let found = match name {
        "ToString" => "string",
        "GetType" => "Type",
        "GetHashCode" => "int",
        "Equals" => "bool",
        _ => return None,
    };
    Some(named(found, Vec::new()))
}

/// The arguments of a dictionary as those of the sequence of its pairs, for a type of one argument.
pub(super) fn as_pairs(from: &str, given: &[Type], wanted: usize) -> Option<Vec<Type>> {
    let is_pairs = is_in(&DICTIONARIES, from) && given.len() == 2 && wanted == 1;
    is_pairs.then(|| vec![named("KeyValuePair", given.to_vec())])
}

/// The type of the first parameter of a function given to the method `name` of a collection.
pub(super) fn first_taken(of: &Type, name: &str) -> Option<Type> {
    let plain = name.strip_suffix("Async").unwrap_or(name);
    let is_known =
        is_in(&ONE_ELEMENT, plain) || is_in(&SAME_ELEMENTS, plain) || is_in(&PER_ELEMENT, plain);
    element_of(of).filter(|_| is_known)
}

/// The parameters of a delegate of the library, and whether it gives a value. `None` inside when they are not known.
pub(super) fn delegate(of: &Type) -> Option<(Option<Vec<Type>>, Option<bool>)> {
    let Type::Foreign(name, given) = of else {
        return None;
    };
    if let ("Expression", [inner]) = (name.as_str(), given.as_slice()) {
        return delegate(inner);
    }
    let (_, count) = DELEGATES.iter().find(|(own, _)| own == name)?;
    Some(match (name.as_str(), count) {
        ("Action", _) => (Some(given.clone()), Some(false)),
        ("Func", _) => (
            given.split_last().map(|(_, taken)| taken.to_vec()),
            Some(true),
        ),
        ("Predicate" | "Converter", _) => {
            (Some(given.iter().take(1).cloned().collect()), Some(true))
        }
        ("Comparison", _) => (
            given.first().map(|it| vec![it.clone(), it.clone()]),
            Some(true),
        ),
        (_, Some(count)) => (Some(vec![Type::Open; *count]), Some(false)),
        _ => (None, None),
    })
}

/// What a call of a delegate of the library gives.
pub(super) fn result_of_delegate(of: &Type) -> Option<Type> {
    match of {
        Type::Foreign(name, given) if name == "Func" || name == "Converter" => {
            given.last().cloned()
        }
        Type::Foreign(name, _) if name == "Predicate" => Some(named("bool", Vec::new())),
        Type::Foreign(name, _) if name == "Comparison" => Some(named("int", Vec::new())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(name: &str) -> Type {
        named(name, Vec::new())
    }

    #[test]
    fn the_elements_of_a_sequence_are_followed() {
        let list = named("List", vec![plain("Order")]);
        assert_eq!(result_of(&list, "First"), Some(plain("Order")));
        let all = named("IEnumerable", vec![plain("Order")]);
        assert_eq!(result_of(&list, "Where"), Some(all));
        let one = named("Task", vec![plain("Order")]);
        assert_eq!(result_of(&list, "FirstOrDefaultAsync"), Some(one));
        assert_eq!(first_taken(&list, "Select"), Some(plain("Order")));
        assert_eq!(first_taken(&list, "Aggregate"), None);
        assert_eq!(result_of(&list, "Select"), None);
    }

    #[test]
    fn a_delegate_says_what_it_takes() {
        let function = named("Func", vec![plain("int"), plain("bool")]);
        let wrapped = named("Expression", vec![function.clone()]);
        assert_eq!(
            delegate(&function),
            Some((Some(vec![plain("int")]), Some(true)))
        );
        assert_eq!(delegate(&wrapped), delegate(&function));
        assert_eq!(
            delegate(&plain("Action")),
            Some((Some(Vec::new()), Some(false)))
        );
        assert_eq!(delegate(&plain("Delegate")), Some((None, None)));
        assert_eq!(delegate(&plain("string")), None);
    }
}

//! Each case is a rule of the Java Language Specification, on a source written for it.
use super::*;
use crate::parser::parse_file_for_index;
use crate::parser::Language;

mod ages;
mod generators;
mod inference;
mod libraries;
mod limits;
mod modules;
mod names;
mod overloads;

type Site = (String, crate::parser::ExtractedNode);

/// What each call binds to, in the order of the files and of the text: `line callee -> Class.method:line`, a class for a
/// default constructor. `?` ends an answer that is only likely; `-` stands for a member outside of the sources.
fn bound(sources: &[(&str, &str)]) -> Vec<String> {
    let (found, mut sites, nodes) = resolved(sources);
    let of = |(path, site): &(String, crate::parser::ExtractedNode)| {
        let number = site
            .qualified_name
            .rsplit_once('#')
            .and_then(|it| it.1.parse::<u32>().ok());
        let answer = number.and_then(|it| found.answers[path].get(&it));
        let text = match answer {
            Some(Answer::Node { id, certain, .. }) => {
                let name = id.split_once(".java::").map_or("", |it| it.1);
                let name = name
                    .split("::")
                    .map(|it| it.split('#').next().unwrap_or(it));
                let name = name.collect::<Vec<_>>().join(".");
                let doubt = if *certain { "" } else { "?" };
                format!("{name}:{}{doubt}", nodes[id.as_str()])
            }
            Some(Answer::Outside { proved: true }) => "-".to_string(),
            Some(Answer::Outside { proved: false }) => "-?".to_string(),
            Some(Answer::Generated) => "generated".to_string(),
            Some(Answer::Unknown) => "?".to_string(),
            None => "no fact".to_string(),
        };
        format!("{} {} -> {text}", site.start_line, site.name)
    };
    sites.sort_by_cached_key(|(path, it)| {
        let place = it
            .qualified_name
            .rsplit_once("::call@")
            .map_or("", |it| it.1);
        let mut place = place
            .split([':', '#'])
            .map(|it| it.parse::<u32>().unwrap_or(0));
        (path.clone(), place.next(), place.next(), place.next())
    });
    sites.iter().map(of).collect()
}

/// The answers, the call sites with their files, and the line of each declaration.
fn resolved(sources: &[(&str, &str)]) -> (JavaTypes, Vec<Site>, HashMap<String, u64>) {
    let mut files = Vec::new();
    let (mut sites, mut nodes) = (Vec::new(), HashMap::new());
    for (path, text) in sources {
        if crate::java_unit::is_kept(path) {
            files.push(File {
                path: path.to_string(),
                unit: crate::java_unit::unread(path, Some(text)),
            });
            continue;
        }
        let indexed = parse_file_for_index(text, path, Language::Java).expect("the case parses");
        for it in indexed.parsed.nodes {
            if it.label == "CallSite" {
                sites.push((path.to_string(), it));
            } else {
                nodes.insert(it.qualified_name, it.start_line);
            }
        }
        let unit = indexed.java_unit.expect("a Java file has a unit");
        files.push(File {
            path: path.to_string(),
            unit,
        });
    }
    let library = Library::load().expect("the table of the API is read");
    let around = super::around(&mut files);
    let found = JavaTypes::of(&files, &library, &around).expect("the types resolve");
    (found, sites, nodes)
}

/// The answers for one file `p/A.java`, of which only those that bind to the project are kept.
#[track_caller]
fn check(source: &str, expected: &[&str]) {
    let all = bound(&[("p/A.java", source)]);
    let found: Vec<&str> = all
        .iter()
        .map(String::as_str)
        .filter(|it| !it.ends_with("-> -"))
        .collect();
    assert_eq!(found, expected);
}

/// The sources of a case: one file, or several that each start with `//- path`.
fn files(source: &str) -> Vec<(&str, &str)> {
    let mut several = source.split("//- ");
    match several.next() {
        Some("") => several.filter_map(|it| it.split_once('\n')).collect(),
        _ => vec![("p/A.java", source)],
    }
}

fn check_case((name, source, expected): &(&str, &str, &str)) {
    let found = bound(&files(source));
    let expected: Vec<&str> = expected.lines().collect();
    let pairs = found.iter().zip(&expected);
    let other: Vec<_> = pairs.filter(|it| it.0 != it.1).collect();
    assert!(other.is_empty(), "{name}: (found, expected) {other:#?}");
    assert_eq!(found.len(), expected.len(), "{name}");
}

macro_rules! cases {
    ($($name:literal),+) => {[$((
        $name,
        include_str!(concat!("tests/cases/", $name, ".java")),
        include_str!(concat!("tests/cases/", $name, ".txt")),
    )),+]};
}

/// The methods that `javac` 21 calls in these sources, as `javap -c -l -p` shows them line by line. Each list was compared
/// with that output on 31 December 2026: the descriptor of each call against the line of the declaration that has it, and
/// no two overloads share a line. The lists differ from the bytecode in this: a default constructor is the line of its
/// class; what the compiler writes itself is left out, such as the `finally` block at each way out or the accessors of a
/// record pattern; a class of a method body has no node; a call through `this` in such a class names the superclass.
#[test]
fn a_case_is_bound_as_the_compiler_binds_it() {
    let cases = cases!["expressions", "statements", "inference", "names"];
    cases.iter().for_each(check_case);
}

/// The cases of the review of #677, each with its opposites. The lists were compared on 1 January 2027 with what `javac` 21
/// binds each name to (`com.sun.source.util.Trees`), and with `javap` for the constructor that an anonymous class calls.
/// A `?` stands where the engine only guesses, and the guess may be another overload than the one of `javac`: a rule that
/// it does not write leaves the choice likely (ADR-0067, point 12). `several_values` holds what a generator of programs
/// found, whose certain answers were compared with `javac`.
#[test]
fn a_case_of_the_review_is_bound_as_the_compiler_binds_it() {
    let cases = cases![
        "access",
        "bounds",
        "captures",
        "breaks",
        "copies",
        "get_class",
        "groups",
        "grouped",
        "hidden_fields",
        "hidden_static",
        "lower_wildcards",
        "nested_arguments",
        "inner_classes",
        "interfaces",
        "labels",
        "loops",
        "lambdas",
        "local_classes",
        "new_references",
        "no_target",
        "no_class_below",
        "open_types",
        "reference_arguments",
        "references",
        "raw_functions",
        "raw_members",
        "recursive",
        "results",
        "several_values",
        "shadows",
        "shared_captures",
        "static_fields",
        "switches",
        "tied",
        "type_arguments",
        "unchecked",
        "unlinked",
        "varied",
        "wildcards"
    ];
    cases.iter().for_each(check_case);
}

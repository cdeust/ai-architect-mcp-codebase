//! Each case is a rule of the Java Language Specification, on a source written for it.
use super::*;
use crate::parser::parse_file_for_index;
use crate::parser::Language;

mod inference;
mod libraries;
mod limits;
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
            Some(Answer::Node { id, certain }) => {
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
    let mentions = super::mentions_of(&mut files);
    let found = JavaTypes::of(&files, &library, &mentions).expect("the types resolve");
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

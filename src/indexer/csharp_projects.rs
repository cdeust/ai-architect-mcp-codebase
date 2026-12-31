//! What the project files of a C# repository say of the code they compile (ADR-0069): the other projects it can name,
//! and the namespaces every file of it uses. Nothing is run: MSBuild is a program, and what it would compute (a
//! condition, a property, a file it imports) is left unknown.

use std::collections::BTreeMap;
use std::path::Path;

use crate::graph_store::csharp_facts::ProjectFacts;
use crate::parser::MAX_PARSE_BYTES;

/// The file whose items MSBuild adds to each project under its directory.
// source: learn.microsoft.com/visualstudio/msbuild/customize-by-directory.
const SHARED: [&str; 2] = ["Directory.Build.props", "Directory.Build.targets"];

/// The facts of each project file among `files`, which are relative to `codebase` with forward slashes.
pub(super) fn read<'f>(codebase: &Path, files: impl Iterator<Item = &'f str>) -> Vec<ProjectFacts> {
    let mut projects = Vec::new();
    let mut shared: BTreeMap<String, Vec<ProjectFacts>> = BTreeMap::new();
    for path in files {
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        let is_shared = SHARED.contains(&name);
        if !is_shared && !name.ends_with(".csproj") {
            continue;
        }
        let read = facts_of(path, &text_of(&codebase.join(path)));
        match is_shared {
            true => shared.entry(directory.to_string()).or_default().push(read),
            false => projects.push(read),
        }
    }
    for project in &mut projects {
        let path = project.path.clone();
        let mut within = path.as_str();
        while let Some((directory, _)) = within.rsplit_once('/') {
            add(project, shared.get(directory));
            within = directory;
        }
        add(project, shared.get(""));
    }
    projects.sort_by(|a, b| a.path.cmp(&b.path));
    projects
}

fn add(project: &mut ProjectFacts, shared: Option<&Vec<ProjectFacts>>) {
    for it in shared.into_iter().flatten() {
        project.references.extend(it.references.iter().cloned());
        project.usings.extend(it.usings.iter().cloned());
    }
}

/// The text of a project file, or `None` when it cannot be read.
fn text_of(path: &Path) -> Option<String> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_PARSE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The items `ProjectReference` and `Using` of one project file.
///
/// postcondition: `is_whole` is false when an item says that the project compiles or names something that the item alone
/// does not tell: a file of another directory, a pattern, a property, another project file.
fn facts_of(path: &str, text: &Option<String>) -> ProjectFacts {
    let mut facts = ProjectFacts {
        path: path.to_string(),
        references: Vec::new(),
        usings: Vec::new(),
        is_whole: text.is_some(),
    };
    let directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
    for (name, item) in items(text.as_deref().unwrap_or_default()) {
        let include = attribute(&item, "Include");
        match (name.as_str(), include) {
            ("ProjectReference", Some(include)) => {
                for one in include
                    .split(';')
                    .map(str::trim)
                    .filter(|it| !it.is_empty())
                {
                    match joined(directory, one) {
                        Some(other) => facts.references.push(other),
                        None => facts.is_whole = false,
                    }
                }
            }
            ("Using", Some(include)) if attribute(&item, "Alias").is_none() => {
                let is_static = attribute(&item, "Static").is_some();
                let all = include
                    .split(';')
                    .map(str::trim)
                    .filter(|it| !it.is_empty() && !is_static);
                facts.usings.extend(all.map(ToString::to_string));
            }
            ("Compile", Some(include)) if include.contains("..") || include.contains('$') => {
                facts.is_whole = false
            }
            ("Import", _) => {
                let imported = attribute(&item, "Project").unwrap_or_default();
                // An SDK and a package bring no project of the repository.
                let is_own =
                    attribute(&item, "Sdk").is_none() && !imported.contains("$(NuGetPackageRoot)");
                facts.is_whole &= !is_own;
            }
            _ => {}
        }
    }
    facts
}

/// `directory` and a relative path of a project file, `None` for a pattern or a property.
fn joined(directory: &str, relative: &str) -> Option<String> {
    if relative.contains(['*', '$', '%', '@', ':']) {
        return None;
    }
    let mut parts: Vec<&str> = directory.split('/').filter(|it| !it.is_empty()).collect();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Each start tag of `text`: its name, and what follows the name. Comments are left out.
fn items(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let end = end_of_tag(rest);
        let (tag, after) = rest.split_at(end);
        rest = after;
        let name = tag
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if !name.is_empty() {
            found.push((name.to_string(), tag[name.len()..].to_string()));
        }
    }
    found
}

/// The byte of the `>` that closes a tag: one inside quotes does not.
fn end_of_tag(text: &str) -> usize {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '>') => return at,
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
    }
    text.len()
}

/// The value of the attribute `name` of a tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(at) = rest.find('=') {
        let written = rest[..at]
            .trim()
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or("");
        let value = rest[at + 1..].trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let value = &value[1..];
        let end = value.find(quote)?;
        if written == name {
            return Some(value[..end].to_string());
        }
        rest = &value[end + 1..];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_one(text: &str) -> ProjectFacts {
        facts_of("src/Web/Web.csproj", &Some(text.to_string()))
    }

    #[test]
    fn references_and_usings_are_read() {
        let read = read_one(
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n<!-- <ProjectReference Include=\"..\\No\\No.csproj\" /> -->\n\
             <ProjectReference Include=\"..\\Core\\Core.csproj\" Condition=\"'$(A)' > '1'\" />\n\
             <ProjectReference\n  Condition='x' Include='../Base/Base.csproj;Own.csproj'></ProjectReference>\n\
             <Using Include=\"Acme.Core\" /><Using Include=\"A.B\" Alias=\"C\" /><Using Remove=\"System\" />\n\
             <PackageReference Include=\"Serilog\" />\n</Project>",
        );
        assert_eq!(
            read.references,
            [
                "src/Core/Core.csproj",
                "src/Base/Base.csproj",
                "src/Web/Own.csproj"
            ]
        );
        assert_eq!(read.usings, ["Acme.Core"]);
        assert!(read.is_whole);
    }

    #[test]
    fn what_only_msbuild_can_tell_leaves_the_project_open() {
        for item in [
            "<ProjectReference Include=\"$(Root)/A.csproj\" />",
            "<ProjectReference Include=\"../**/*.csproj\" />",
            "<ProjectReference Include=\"../../../A.csproj\" />",
            "<Compile Include=\"..\\Shared\\*.cs\" />",
            "<Import Project=\"..\\Shared\\Shared.projitems\" Label=\"Shared\" />",
        ] {
            assert!(!read_one(item).is_whole, "{item}");
        }
        assert!(
            read_one("<Compile Include=\"gen/A.cs\" /><Import Project=\"Sdk.props\" Sdk=\"X\" />")
                .is_whole
        );
        assert!(
            !facts_of("A.csproj", &None).is_whole,
            "a file that cannot be read"
        );
        assert!(
            read_one("<ProjectReference Include=").references.is_empty(),
            "a broken file"
        );
    }

    #[test]
    fn a_shared_file_serves_the_projects_under_its_directory() {
        let root = tempfile::tempdir().expect("tempdir");
        let write = |path: &str, text: &str| {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("directory");
            std::fs::write(path, text).expect("file");
        };
        write("src/Directory.Build.props", "<Using Include=\"Acme\" />");
        write("src/A/A.csproj", "<Project />");
        write("B/B.csproj", "<Project />");
        let files = [
            "src/Directory.Build.props",
            "src/A/A.csproj",
            "B/B.csproj",
            "src/A/a.cs",
        ];
        let read = read(root.path(), files.into_iter());
        let read: Vec<_> = read
            .iter()
            .map(|it| (it.path.as_str(), it.usings.len()))
            .collect();
        assert_eq!(read, [("B/B.csproj", 0), ("src/A/A.csproj", 1)]);
    }
}

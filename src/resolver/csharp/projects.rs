//! Which project of a C# repository each file belongs to, and which projects its code can name (ADR-0069).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::graph_store::csharp_facts::ProjectFacts;
use crate::graph_store::GraphStore;

/// The project of a file that no project file covers.
const NO_PROJECT: usize = 0;

#[derive(Debug, Default)]
pub(super) struct Projects {
    /// The directories that hold a project file, each with its number.
    directories: BTreeMap<String, usize>,
    /// The projects that each one can name: itself, and the ones it refers to, directly or not. `None`: all of them.
    seen: HashMap<usize, Option<BTreeSet<usize>>>,
    usings: BTreeMap<usize, Vec<String>>,
}

impl Projects {
    pub(super) fn load(store: &GraphStore) -> Result<Projects, String> {
        Ok(Self::of_facts(&store.csharp_projects()?))
    }

    pub(super) fn of_facts(facts: &[ProjectFacts]) -> Projects {
        let mut projects = Projects::default();
        // Two project files of one directory compile the same files: they count as one.
        for project in facts {
            let next = projects.directories.len() + 1;
            projects
                .directories
                .entry(directory(&project.path).to_string())
                .or_insert(next);
        }
        let mut direct: BTreeMap<usize, Option<BTreeSet<usize>>> = BTreeMap::new();
        for project in facts {
            let own = projects.directories[directory(&project.path)];
            let known = direct.entry(own).or_insert_with(|| Some(BTreeSet::new()));
            let named = project
                .references
                .iter()
                .map(|it| projects.directories.get(directory(it)).copied());
            // A project file that is not read, or code taken from elsewhere: what it can name is not known.
            let named: Option<BTreeSet<usize>> = named.collect();
            *known = match (known.take(), named) {
                (Some(known), Some(named)) if project.is_whole => {
                    Some(known.union(&named).copied().collect())
                }
                _ => None,
            };
            projects
                .usings
                .entry(own)
                .or_default()
                .extend(project.usings.iter().cloned());
        }
        for project in direct.keys() {
            projects.seen.insert(*project, reached(*project, &direct));
        }
        projects
    }

    /// The project of `file`: the one of the nearest directory above it.
    pub(super) fn of(&self, file: &str) -> usize {
        let mut within = directory(file);
        loop {
            if let Some(project) = self.directories.get(within) {
                return *project;
            }
            if within.is_empty() {
                return NO_PROJECT;
            }
            within = directory(within);
        }
    }

    /// Whether the code of the project `from` can name a type of the project `to`.
    pub(super) fn sees(&self, from: usize, to: usize) -> bool {
        match self.seen.get(&from) {
            Some(Some(seen)) => seen.contains(&to) || to == NO_PROJECT,
            _ => true,
        }
    }

    /// The namespaces that each project file brings to all its code.
    pub(super) fn usings(&self) -> Vec<(usize, Vec<String>)> {
        self.usings
            .iter()
            .map(|(project, all)| (*project, all.clone()))
            .collect()
    }
}

fn reached(
    from: usize,
    direct: &BTreeMap<usize, Option<BTreeSet<usize>>>,
) -> Option<BTreeSet<usize>> {
    let (mut seen, mut next) = (BTreeSet::new(), vec![from]);
    while let Some(project) = next.pop() {
        if seen.insert(project) {
            next.extend(direct.get(&project)?.as_ref()?);
        }
    }
    Some(seen)
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(path: &str, references: &[&str]) -> ProjectFacts {
        ProjectFacts {
            path: path.to_string(),
            references: references.iter().map(ToString::to_string).collect(),
            usings: Vec::new(),
            is_whole: true,
        }
    }

    #[test]
    fn a_project_sees_what_it_refers_to_and_no_other() {
        let all = [
            project("src/Web/Web.csproj", &["src/Core/Core.csproj"]),
            project("src/Core/Core.csproj", &["src/Base/Base.csproj"]),
            project("src/Base/Base.csproj", &[]),
        ];
        let projects = Projects::of_facts(&all);
        let of = |file: &str| projects.of(file);
        let (web, core, base) = (
            of("src/Web/a/A.cs"),
            of("src/Core/A.cs"),
            of("src/Base/A.cs"),
        );
        assert!(
            projects.sees(web, core) && projects.sees(web, base),
            "directly, or through another"
        );
        assert!(!projects.sees(base, core) && !projects.sees(core, web));
        assert!(
            projects.sees(base, of("tools/T.cs")),
            "a file of no project is not ruled out"
        );
        assert!(projects.sees(of("tools/T.cs"), web));
    }

    #[test]
    fn a_project_that_is_not_read_whole_sees_every_other() {
        let mut open = project("a/A.csproj", &[]);
        open.is_whole = false;
        let missing = project("c/C.csproj", &["gone/Gone.csproj"]);
        let projects = Projects::of_facts(&[open, project("b/B.csproj", &[]), missing]);
        let (a, b, c) = (
            projects.of("a/x.cs"),
            projects.of("b/x.cs"),
            projects.of("c/x.cs"),
        );
        assert!(projects.sees(a, b) && projects.sees(c, b));
        assert!(!projects.sees(b, a));
    }
}

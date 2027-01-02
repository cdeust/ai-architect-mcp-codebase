//! The modules that a script of Gradle asks for, and who sees each of them.
//! source: docs.gradle.org, "Declaring dependencies between projects" and "Type-safe project accessors".
use super::build_file::{key, Artifact, BuildFile, Use};
use super::gradle_blocks::Reaches;
use super::gradle_release::{code_of, read_gradle};
use super::Name;

/// The places of `what` in a text that is read from its start to its end.
struct Places<'t> {
    text: &'t str,
    what: &'static str,
    /// The first place after the last one asked for.
    next: Option<usize>,
}

impl<'t> Places<'t> {
    fn of(text: &'t str, what: &'static str) -> Self {
        let next = text.find(what);
        Self { text, what, next }
    }

    /// The first place from `at` on, which is never before the one asked for earlier.
    fn from(&mut self, at: usize) -> Option<usize> {
        if self.next.is_some_and(|it| it < at) {
            self.next = self.text[at..].find(self.what).map(|it| at + it);
        }
        self.next
    }
}

pub(super) fn gradle(text: &str) -> BuildFile {
    let mut found = BuildFile {
        java: read_gradle(text),
        ..BuildFile::default()
    };
    let text = &*code_of(text);
    let mut reaches = Reaches::of(text);
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, ':' | '-' | '_' | '.' | '/');
    let is_name = |c: char| c.is_alphanumeric() || c == '.' || c == '_';
    let accessors = text.match_indices("projects.");
    let accessors = accessors.filter(|it| !text[..it.0].ends_with(is_name));
    let mut all: Vec<(usize, &str)> = text.match_indices("project(").chain(accessors).collect();
    all.sort_unstable();
    // One call may take several: `api(projects.a, project(':b'))`.
    let (mut last, mut last_end) = (Use::default(), 0);
    // A script may close none of its parentheses.
    let (mut closes, mut configurations) =
        (Places::of(text, ")"), Places::of(text, "configuration"));
    for (at, start) in all {
        let from = at + start.len();
        let is_next = text.get(last_end..at).is_some_and(|it| it.trim() == ",");
        if !is_next {
            last = configured(&text[..at]);
        }
        last.reach = reaches.at(at);
        last_end = from;
        if start == "projects." {
            let end = text[from..].find(|c| !is_name(c));
            last_end = end.map_or(text.len(), |it| from + it);
            let path = text[from..last_end].replace('.', ":");
            found.uses.push(module(&path, &last));
            continue;
        }
        let rest = text[from..].trim_start();
        let rest = rest
            .strip_prefix("path")
            .map_or(rest, |it| it.trim_start_matches([' ', ':', '=']));
        let Some(quoted) = rest.strip_prefix(['"', '\'']) else {
            found.is_open = true;
            continue;
        };
        let end = quoted.find(|c| !is_path(c)).unwrap_or(quoted.len());
        found.is_open |= quoted[end..].starts_with('$');
        // `project(path: ':a', configuration: 'tests')` is another thing than the classes of the module.
        let more = text.len() - quoted.len() + end;
        let close = closes.from(more).unwrap_or(text.len());
        last_end = (close + 1).min(text.len());
        let mut one = module(&quoted[..end], &last);
        let configuration = configurations.from(more);
        one.is_special |= configuration.is_some_and(|it| it < close);
        found.uses.push(one);
    }
    found.is_open |= text.contains("srcDir");
    found.excluded = excluded(text);
    found
}

/// The modules that the script excludes, and everything for a dependency that brings nothing.
/// source: docs.gradle.org, "Excluding transitive dependencies"
fn excluded(text: &str) -> Vec<Name> {
    let of_line = |it: &str| it.split('\n').next().unwrap_or_default().to_owned();
    let lines = text.split("exclude").skip(1).map(of_line);
    let named = lines.filter_map(|it| {
        let rest = it.split_once("module")?.1;
        let quoted = rest.split(['"', '\'']).nth(1)?;
        Some(Name::from(quoted))
    });
    let mut values = text.match_indices("ransitive");
    let may_bring_nothing =
        values.any(|(at, it)| may_be_false(&text[..at], &text[at + it.len()..]));
    let all = may_bring_nothing.then(|| "*".into());
    named.chain(all).collect()
}

/// Whether the value given to `transitive` between `before` and `after` is another thing than `true`: `transitive = false`,
/// `transitive false`, `transitive: false`, `isTransitive = wanted`. A word of a comment gives it none.
fn may_be_false(before: &str, after: &str) -> bool {
    let blank = [' ', '\t'];
    let after = after.trim_start_matches(blank);
    if let Some(value) = after.strip_prefix(['=', '(', ':']) {
        return !is_true(value.trim_start());
    }
    let before = before.strip_suffix('t').unwrap_or(before);
    let before = before.trim_end_matches(blank);
    let is_statement = before.is_empty() || before.ends_with(|it| "{;\n".contains(it));
    after.starts_with("false") || is_statement && !is_true(after)
}

/// Whether an expression is `true` and nothing more. `&&` may follow on the next line, a name there starts a statement.
/// source: kotlinlang.org, "Grammar", `conjunction`
fn is_true(expression: &str) -> bool {
    let Some(rest) = expression.strip_prefix("true") else {
        return false;
    };
    let next = rest.trim_start();
    let is_on_next_line = rest[..rest.len() - next.len()].contains('\n');
    let starts_a_name = |c: char| c.is_alphabetic() || c == '_';
    next.is_empty()
        || next.starts_with(['}', ';', ')', ','])
        || is_on_next_line && next.starts_with(starts_a_name)
}

/// What the configuration written before a dependency says of who sees it: `testImplementation(`. One that is not known here
/// may be anything: that of the annotation processors of the tests is not on their class path.
/// source: docs.gradle.org, "The Java Library Plugin", "The Java Library plugin configurations"
fn configured(before: &str) -> Use {
    let line = before.trim_end_matches([' ', '\t']);
    let inner = before.trim_end().strip_suffix('(').map(str::trim_end);
    let before = inner.unwrap_or(line);
    let before = before.strip_suffix("rootProject.").unwrap_or(before);
    let before = before.trim_end_matches([' ', '\t', '(', '"', '\'']);
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    let start = before.trim_end_matches(is_name).len();
    let name = &before[start..];
    let is_of_tests = matches!(
        name,
        "testImplementation" | "testCompileOnly" | "testCompile"
    );
    let goes_on = matches!(name, "api" | "compile" | "compileOnlyApi");
    let is_compiled = goes_on || matches!(name, "implementation" | "compileOnly");
    Use {
        is_of_tests,
        is_kept: !goes_on,
        is_special: !is_compiled && !is_of_tests,
        ..Use::default()
    }
}

/// A module of the same build of Gradle, seen as `configured` says.
fn module(path: &str, configured: &Use) -> Use {
    Use {
        of: Artifact {
            name: key(path).into(),
            ..Artifact::default()
        },
        ..configured.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::super::build_file::read;

    /// Second review of #679: each dependency looked for its end through the whole script.
    #[test]
    fn a_script_that_closes_nothing_is_read_once() {
        for one in [
            "project('",
            "exclude module ",
            "api(project(':a'), ",
            "transitive ",
        ] {
            let text = one.repeat((1 << 20) / one.len());
            let found = read("build.gradle", &text);
            let count = if one.contains("project") {
                (1 << 20) / one.len()
            } else {
                0
            };
            assert_eq!(found.uses.len(), count, "{one}");
        }
    }

    /// Review of #679: what a configuration does not put before the compiler.
    #[test]
    fn a_configuration_of_gradle_says_who_sees_a_module() {
        let of = |text: &str| -> Vec<(bool, bool, bool)> {
            let uses = read("build.gradle", text).uses.into_iter();
            uses.map(|it| (it.is_of_tests, it.is_kept, it.is_special))
                .collect()
        };
        let (api, own, tests) = (
            (false, false, false),
            (false, true, false),
            (true, true, false),
        );
        let other = (false, true, true);
        for (text, expected) in [
            ("api project(':a')", vec![api]),
            ("api(project(':a'))", vec![api]),
            ("\"api\"(project(\":a\"))", vec![api]),
            ("implementation(\n  project(':a')\n)", vec![own]),
            ("implementation projects.a", vec![own]),
            ("implementation rootProject.project(':a')", vec![own]),
            ("api project(':a'), project(':b')", vec![api, api]),
            ("testImplementation project(':a')", vec![tests]),
            ("integrationTestImplementation(projects.a)", vec![other]),
            ("testRuntimeOnly project(':a')", vec![other]),
            ("testAnnotationProcessor(project(':a'))", vec![other]),
            (
                "testImplementation(project(':a'), projects.b)\napi(project(':c'))",
                vec![tests, tests, api],
            ),
            ("api projects.a,\n  projects.b", vec![api, api]),
            (
                "api(platform(project(':a')), project(':b'))",
                vec![other, other],
            ),
            ("runtimeOnly(project(':a'))", vec![other]),
            ("annotationProcessor project(':a')", vec![other]),
            ("api\nproject(':a') { }", vec![other]),
            (
                "api project(path: ':a', configuration: 'x')",
                vec![(false, false, true)],
            ),
        ] {
            assert_eq!(of(text), expected, "{text}");
        }
        let excluded = |text: &str| read("build.gradle", text).excluded;
        let text =
            "api(project(':a')) { exclude group: 'g', module: 'b'\n exclude(module = \"c\") }";
        assert_eq!(excluded(text), ["b".into(), "c".into()]);
        for (text, is_cut) in [
            ("api(x) { transitive = false }", true),
            ("api(x) { transitive false }", true),
            ("api(x) { isTransitive=false }", true),
            ("api(x) { isTransitive = wanted }", true),
            ("api(x) { isTransitive = true && wanted }", true),
            ("api(x) { isTransitive = true\n && wanted }", true),
            ("api(x) { transitive(true && wanted) }", true),
            ("api(x) { isTransitive = trueOrNot }", true),
            ("api(x) { transitive wanted }", true),
            ("api(project(path: ':a', transitive: false))", true),
            ("api(project(path: ':a', transitive: true))", false),
            ("api(x) { transitive true }", false),
            ("api(x) { transitive(true) }", false),
            ("api(x) {\n  isTransitive = true\n  because(y)\n}", false),
            ("api(x) { isTransitive = true }", false),
            ("// the transitive ones come with it\napi(x)", false),
        ] {
            assert_eq!(!excluded(text).is_empty(), is_cut, "{text}");
        }
    }
}

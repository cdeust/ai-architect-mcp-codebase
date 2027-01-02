//! Which directories of a build hold its tests.

/// `m/src/test/java` and `m/src/integrationTest/java`: the source sets of tests, by the convention of Maven and Gradle.
pub(super) fn is_of_tests(root: &str) -> bool {
    let set = root.split_once("src/").map_or("", |it| it.1);
    set.split('/').next().is_some_and(names_tests)
}

/// Whether `test` is a word of the name: of `integrationTest`, `testFixtures` and `test-unit`, and not of `latest`.
fn names_tests(set: &str) -> bool {
    let starts = |(i, it): (usize, char)| (it.is_uppercase() || !it.is_alphabetic()).then_some(i);
    let mut from = 0;
    let ends = set.char_indices().filter_map(starts).chain([set.len()]);
    ends.into_iter().any(|end| {
        let word = set[from..end].trim_matches(|it: char| !it.is_alphabetic());
        from = end;
        ["test", "tests"]
            .iter()
            .any(|it| word.eq_ignore_ascii_case(it))
    })
}

#[cfg(test)]
mod tests {
    use super::names_tests;

    #[test]
    fn a_source_set_of_tests_has_the_word_in_its_name() {
        for it in [
            "test",
            "tests",
            "integrationTest",
            "testFixtures",
            "test-unit",
            "androidTest2",
        ] {
            assert!(names_tests(it), "{it}");
        }
        for it in ["main", "latest", "contest", "attestation", "", "testing"] {
            assert!(!names_tests(it), "{it}");
        }
    }
}

"""What gives a fact to a proved table is found by the calls of the code (rust_facts.py), in a crate of a few files."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from rust_facts import givers  # noqa: E402

ASKS, PARTS, ROWS, SEEN, HELD, TOOL = (
    f"src/{name}.rs" for name in ("diff", "diff/parts", "diff/parts/rows", "store/seen", "store/held", "tool")
)
CRATE = {
    "src/lib.rs": "mod decisions;\npub mod diff;\npub mod store;\npub mod tool;\n",
    "src/decisions/mod.rs": "pub mod change;\n",
    "src/decisions/change.rs": """
pub struct Change { pub unread: bool }
impl Change {
    pub fn decide(&self) -> bool { rows(self.unread) }
}
table! { Made }
""",
    ASKS: """
use crate::decisions::change::Change;
mod parts;
fn judge(text: &str) -> bool {
    Change { unread: text.is_empty() }.decide()
}
""",
    PARTS: """
pub(super) mod rows;
pub(super) const LIMIT: usize = 3;
pub struct Parts(usize);
pub(super) trait Named { fn named(&self) -> bool; }
impl Parts {
    pub(super) fn of(text: &str) -> Self { Parts(text.len()) }
    pub(super) fn unread<const N: usize>(&self) -> bool { self.0 == N }
}
pub(super) fn count(text: &str, _: [u8; 2]) -> usize { text.len() }
""",
    ROWS: """
pub(crate) fn of(text: &str) -> usize { text.len() }
impl super::Named for super::Parts {
    fn named(&self) -> bool { true }
}
impl super::Parts {
    pub(crate) fn rest(&self) -> usize { 0 }
}
""",
    "src/store/mod.rs": """
mod seen;
pub mod held;
pub use seen::*;
pub use seen::seen as known;
pub use held::Held as Kept;
""",
    SEEN: """
pub use super::*;
pub fn seen(text: &str) -> bool { crate::tool::is_on(text) }
impl<T> super::held::Held<T> where T: super::held::Spare {
    pub fn has<F>(&self, at: F) -> bool where F: Fn() -> usize { at() > 0 }
    pub fn made() -> bool { true }
}
impl<F: Fn(Option<u8>) -> super::held::Spare> crate::diff::Own<F> {
    pub fn whole(&self) -> bool { true }
}
""",
    HELD: """
pub struct Held<T>(T);
pub struct Spare;
pub trait Holds {
    fn holds(&self) -> bool { true }
}
""",
    TOOL: """
pub fn is_on(text: &str) -> bool { text.is_empty() }
""",
}


def asking(what, before=""):
    """The file that asks, when what it asks the table is made so."""
    return {ASKS: f"{before}{CRATE[ASKS].replace('text.is_empty()', what)}"}


def more(path, text):
    return {path: f"{CRATE[path]}{text}"}


class RustFactsTests(unittest.TestCase):
    def assert_gives(self, files, *others):
        self.assertEqual(givers(CRATE | files), {ASKS, *others})

    def test_a_function_that_asks_a_table_is_found_and_the_tables_are_not(self):
        self.assert_gives({})
        asks_none = {ASKS: 'mod parts;\nfn judge() -> usize { parts::count("", [0; 2]) }\n'}
        self.assertEqual(givers(CRATE | asks_none), set())

    def test_what_the_function_that_asks_calls_gives_a_fact(self):
        group = "use crate::{store::{held::{self,Held},seen as it},tool};\n"
        cases = {
            "by its path": (asking("parts::count(text, [0; 2]) > 0"), PARTS),
            "by a name that is brought": (asking("many(text) > 0", "use parts::{ count as many, Parts };\n"), PARTS),
            "by its path, beside a function with the name of its module": (
                asking("parts::count(text, [0; 2]) > 0", "use parts::parts;\n"),
                PARTS,
            ),
            "by a path of a name that is brought": (
                asking("made()", "use crate::store;\nuse store::held::Held;\nuse store::known as made;\n"),
                SEEN,
            ),
            "by the name of its module": (asking("rows::of(text) > 0", "use self::parts::rows::{self};\n"), ROWS),
            "by another name of its module": (asking("r::of(text) > 0", "use parts::rows::{self as r};\n"), ROWS),
            "by a module that is brought whole": (asking("count(text) > 0", "use parts::*;\n"), PARTS),
            "through a module that hands it on whole": (asking("crate::store::seen(text)"), SEEN),
            "through a module that hands it on by another name": (asking("crate::store::known(text)"), SEEN),
            "by the first name of a group": (asking("Held::made()", group), SEEN),
            "by the second one": (asking("it(text)", group), SEEN),
            "by the last one": (asking("tool::is_on(text)", group), TOOL),
            "as a value": (asking("Some(text).map(parts::count).is_some()"), PARTS),
            "on its type": (asking("parts::Parts::of(text).0 > 0"), PARTS),
            "on its type, with the types that this one takes": (asking("crate::store::held::Held::<u8>::made()"), SEEN),
            "on another name of its type": (asking("crate::store::Kept::made()"), SEEN),
            "as a method, in the split": (asking("text.parse().unread::<3>()"), PARTS),
            "as a method that a trait declares and another file has": (asking("text.parse().named()"), ROWS),
            "as a method of a type that the file names": (asking("held.has(|| 1)", group), SEEN),
            "as a method of a type of the file": (asking("own.whole()", "pub struct Own<F>(F);\n"), SEEN),
            "as a method of a trait that the file names": (
                asking("held.holds()", "use crate::store::held::Holds as _;\n"),
                HELD,
            ),
            "as a constant": (asking("text.len() > parts::LIMIT"), PARTS),
        }
        for name, (files, other) in cases.items():
            with self.subTest(name):
                self.assert_gives(files, other)

    def test_what_only_has_the_name_of_what_is_called_gives_nothing(self):
        cases = {
            "a method of a type that the file does not name": asking("text.has(|| 1)"),
            "that of a type of another crate": asking("Held(1).has(|| 1)", "use std::held::Held;\n"),
            "that of a type which another one asks for": asking("text.whole()", "use crate::store::held::Spare;\n"),
            "that of a type with a condition on it": asking("text.has(|| 1)", "use crate::store::held::Spare;\n"),
            "a function of a file with a type of that name": asking("text.seen()", "use crate::store::held::Held;\n"),
            "a function beside the methods of a type": asking("Held::seen(text)", "use crate::store::held::Held;\n"),
            "a function of the split, for a method": asking("text.chars().count(text) > 0"),
            "a name that no file declares": asking("crate::store::nothing(text)"),
        }
        for name, files in cases.items():
            with self.subTest(name):
                self.assert_gives(files)

    def test_inside_a_split_a_fact_is_followed_as_far_as_the_calls_go(self):
        with self.subTest("from helper to helper"):
            names = ("one", "two", "three", "four", "five")
            chain = {
                f"src/diff/{name}.rs": f"pub fn it() -> bool {{ super::{to}::it() }}\n"
                for name, to in zip(names, names[1:])
            }
            files = asking("one::it()", "".join(f"mod {name};\n" for name in names)) | chain
            self.assert_gives(
                files | {"src/diff/five.rs": "pub fn it() -> bool { true }\n"}, *chain, "src/diff/five.rs"
            )
        with self.subTest("a helper on the type of the one that calls it, and not that of another type"):
            files = asking("parts::Parts::all()") | more(PARTS, "impl Parts { pub fn all() -> bool { Self::sum() } }\n")
            files |= more(HELD, "impl Spare { pub fn sum() -> bool { true } }\n")
            self.assert_gives(files | more(ROWS, "impl super::Parts { pub fn sum() -> bool { true } }\n"), PARTS, ROWS)
        with self.subTest("what the caller of the one that asks hands it"):
            named = more(PARTS, "pub fn name(text: &str) -> &str { text }\n")
            self.assert_gives(named | more(ASKS, "fn read(text: &str) -> bool { judge(parts::name(text)) }\n"), PARTS)
        with self.subTest("a caller in another file of the split"):
            self.assert_gives(more(ROWS, "fn all(text: &str) -> bool { super::super::judge(text) }\n"), ROWS)

    def test_out_of_a_split_a_fact_is_followed_one_step(self):
        with self.subTest("what is called, and not what that calls in a third module"):
            self.assert_gives(asking("crate::store::seen(text)"), SEEN)
        with self.subTest("the split of what is called"):
            on = {TOOL: "mod on;\npub fn is_on(text: &str) -> bool { on::is(text) }\n"}
            files = {"src/tool/on.rs": "pub fn is(text: &str) -> bool { text.is_empty() }\n"} | on
            self.assert_gives(asking("crate::tool::is_on(text)") | files, TOOL, "src/tool/on.rs")
        with self.subTest("a caller that hands an argument"):
            self.assert_gives({TOOL: 'fn run() -> bool { crate::diff::judge("") }\n'}, TOOL)
        with self.subTest("and not one that hands none"):
            files = {TOOL: "fn run() -> bool { crate::diff::judge() }\n"}
            self.assert_gives(files | {ASKS: CRATE[ASKS].replace("(text: &str)", "()")})

    def test_a_table_is_asked_by_a_name_of_it_wherever_that_is(self):
        cases = {
            "that a macro declares": "fn run() -> bool { crate::decisions::change::Made { on: true }.decide() }\n",
            "that a macro declares, brought": "use crate::decisions::change::Made;\nfn run() -> bool { Made.on }\n",
            "in what a function takes": "fn run(it: &crate::decisions::change::Change) -> bool { it.decide() }\n",
        }
        for name, text in cases.items():
            with self.subTest(name):
                self.assert_gives({TOOL: text}, TOOL)

    def test_what_only_the_tests_call_gives_nothing(self):
        self.assert_gives(
            more(ASKS, "#[cfg(test)]\nmod tests {\n    fn it() { super::parts::rows::of(super::judge()); }\n}\n")
        )


if __name__ == "__main__":
    unittest.main()

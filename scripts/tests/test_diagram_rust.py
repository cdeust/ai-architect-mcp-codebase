"""Tests for scripts/diagram_rust.py and scripts/diagram_server.py: what the pictures read in `src/`.

A reader that missed a module or a use would leave the pictures true to a crate
that is no longer there, so it is tried on small crates whose answer is known, and
on this one against what git holds.
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import diagram_server as server  # noqa: E402  (imports follow the path fix)
from diagram_rust import TEST_ONLY, Unread, read_crate, shipped, shipped_files  # noqa: E402
from diagram_sources import Refused, Repo  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent.parent
REPO = Repo(ROOT)
CRATE = read_crate(REPO)
# The programs are not modules: they start the server.
PROGRAMS = {"src/main.rs", "src/bin/automatised-pipeline.rs"}
NOWHERE = tempfile.TemporaryDirectory()


def crate(files: dict[str, str]):
    return read_crate(Repo(Path(NOWHERE.name), {f"src/{path}": text for path, text in files.items()}))


class ASmallCrate(unittest.TestCase):
    ROOT_TEXT = "mod a;\npub mod b;\nmod c;\npub use b::shared;\n"
    PLAIN = {"lib.rs": ROOT_TEXT, "a.rs": "", "b.rs": "pub fn shared() {}\n", "c.rs": ""}

    def uses(self, **files: str) -> dict[str, tuple[str, ...]]:
        return crate({**self.PLAIN, **{f"{name}.rs": text for name, text in files.items()}}).uses

    def test_modules_keep_the_order_of_the_root(self) -> None:
        self.assertEqual(crate(self.PLAIN).modules, ("a", "b", "c"))

    def test_each_way_to_go_to_another_module_is_a_use(self) -> None:
        ways = {
            "a use": "use crate::b::shared;",
            "a path in the code": "fn f() { crate::b::shared(); }",
            "a group": "use crate::{b::{shared, other}, c};",
            "super": "use super::b;",
            "a name that the root takes out": "use crate::shared;",
            "in a module written inside": "mod inner { fn f() { super::super::b::shared(); } }",
            "beside a test": "#[cfg(test)]\nmod tests;\nuse crate::b;",
        }
        for name, text in ways.items():
            with self.subTest(name):
                self.assertIn("b", self.uses(a=text)["a"])
        self.assertEqual(self.uses(a="use crate::{b::{shared, other}, c};")["a"], ("b", "c"))

    def test_what_is_not_shipped_or_not_code_is_no_use(self) -> None:
        for name, text in {
            "a comment": "// use crate::b;\n/* crate::b */",
            "a string": 'const T: &str = "use crate::b;"; const R: &str = r#"crate::b"#;',
            "a test module": "#[cfg(test)]\nmod tests { use crate::b; }",
            "a test function": "#[test]\nfn t() { crate::b::shared(); }",
            "a test of one feature": '#[cfg(all(\n    test,\n    feature = "x"\n))]\nmod tests { use crate::b; }',
            "a use for tests": "#[cfg(test)]\nuse crate::b;",
            "itself": "use crate::a::x;",
        }.items():
            with self.subTest(name):
                self.assertEqual(self.uses(a=text)["a"], ())

    def test_a_test_item_is_left_out_and_the_code_after_it_is_read(self) -> None:
        """`b` is used by the tests alone, and `c` by the code after what is theirs."""
        then = "\nfn it() { crate::c::it(); }"
        for name, text in {
            "a module": "#[cfg(test)]\nmod tests { fn f() { crate::b::it(); } }" + then,
            "a function that takes a list": "#[test]\nfn t(_: [u8; 2]) { crate::b::it(); }" + then,
            "a function of two types": "#[cfg(test)]\nfn t<A, B>(_: A) where A: X, B: Y { crate::b::it(); }" + then,
            "a table": "#[cfg(test)]\nstatic T: [crate::b::T; 2] = [T { n: 1 }, T { n: 2 }];" + then,
            "a macro": "#[cfg(test)]\nstd::thread_local! { static N: u8 = crate::b::N; }" + then,
            "the last variant": "enum M { One, #[cfg(test)] Two }" + then,
            "a variant with parts": "enum M { #[cfg(test)] Two(crate::b::T, u8), One(crate::c::T) }",
            "a variant with fields": "enum M { #[cfg(test)] Two { n: crate::b::T, m: u8 }, One(crate::c::T) }",
            "a field": "struct S { #[cfg(test)] pub(super) n: usize, m: u8 }" + then,
            "a field of two types": "struct S { #[cfg(test)] n: Fn(u8) -> Map<u8, crate::b::T>, m: crate::c::T }",
            "the last field": "struct S { m: u8, #[cfg(test)] n: (u8, crate::b::T) }" + then,
            "the value of a field": "fn f() { S { #[cfg(test)] n: T { a: 1, b: crate::b::N }, m: crate::c::N } }",
            "an argument": "fn f(#[cfg(test)] n: crate::b::T, m: crate::c::T) {}",
            "an arm": "fn f() { match m { #[cfg(test)] M::Two => crate::b::it(1, 2), _ => crate::c::it() } }",
            "a block": "fn f() { #[cfg(test)] { crate::b::it(); } crate::c::it(); }",
            "a call": "fn f() { #[cfg(test)] crate::b::it(1, 2); crate::c::it(); }",
            "a binding": "fn f() { #[cfg(test)] let n = S { m: 1, n: crate::b::N }; crate::c::it(); }",
        }.items():
            with self.subTest(name):
                self.assertEqual(self.uses(a=text)["a"], ("c",))

    def test_a_module_in_a_folder_holds_the_files_below_it(self) -> None:
        files = {
            "lib.rs": "mod a;\nmod b;",
            "a/mod.rs": 'mod one;\n#[path = "other.rs"]\nmod two;',
            "a/one.rs": "use crate::b;",
            "a/other.rs": "",
            "b.rs": "",
        }
        read = crate(files)
        self.assertEqual(read.files["a"], ("src/a/mod.rs", "src/a/one.rs", "src/a/other.rs"))
        self.assertEqual(read.uses["a"], ("b",))

    def test_what_it_cannot_place_is_refused(self) -> None:
        for name, files, reason in (
            ("a module without its file", {"lib.rs": "mod gone;"}, "RUST_MODULE_FILE src/lib.rs: mod gone"),
            (
                "a name that is not in the crate",
                {**self.PLAIN, "a.rs": "use crate::unknown;"},
                "RUST_NAME_UNKNOWN src/a.rs: crate::unknown",
            ),
            ("no root", {}, "RUST_ROOT_MISSING src/lib.rs"),
        ):
            with self.subTest(name), self.assertRaises(Unread) as raised:
                crate(files)
            self.assertEqual(str(raised.exception), reason)


class ThisCrate(unittest.TestCase):
    def test_every_file_that_is_shipped_belongs_to_a_module(self) -> None:
        """What the reader leaves out is there for tests alone: without the marks of a test, it reads every file."""
        read = {path for paths in CRATE.files.values() for path in paths}
        paths = [path.relative_to(ROOT).as_posix() for path in (ROOT / "src").rglob("*.rs")]
        unmarked = REPO.overlay(
            {path: TEST_ONLY.sub(lambda mark: " " * len(mark[0]), REPO.read(path)) for path in paths}
        )
        self.assertEqual({file.path for file in shipped_files(unmarked)} | PROGRAMS, set(paths))
        self.assertLess(read, set(paths))
        self.assertGreater(len(read), 100)

    def test_its_modules_are_those_of_its_root(self) -> None:
        root = shipped(REPO.read("src/lib.rs"))[1]
        self.assertEqual(len(CRATE.modules), root.count("mod "))
        self.assertIn("graph_store", CRATE.uses["analyze_handlers"])
        self.assertEqual(
            CRATE.uses["graph_store"], tuple(each for each in CRATE.modules if each in CRATE.uses["graph_store"])
        )


class ItsToolsAndLanguages(unittest.TestCase):
    PROFILES, SERVER, LANGUAGES = "src/tool_profile.rs", "src/server.rs", "src/parser/language.rs"

    def edited(self, path: str, old: str, new: str) -> Repo:
        text = REPO.read(path)
        self.assertIn(old, text)
        return REPO.overlay({path: text.replace(old, new, 1)})

    def test_each_tool_is_answered_by_a_module(self) -> None:
        tools = server.read_tools(REPO, CRATE)
        self.assertLessEqual(set(tools.core), set(tools.full))
        self.assertEqual(set(tools.module), set(tools.full))
        self.assertLessEqual(set(tools.module.values()), set(CRATE.modules))
        self.assertEqual(tools.module["get_impact"], "process_impact_handlers")

    def test_a_tool_that_is_answered_and_not_listed_is_refused_by_its_name(self) -> None:
        repo = self.edited(self.SERVER, '"get_impact" =>', '"new_tool" => health_check(),\n        "get_impact" =>')
        with self.assertRaisesRegex(Refused, "TOOL_ASTRAY new_tool"):
            server.read_tools(repo, CRATE)

    def test_a_tool_that_is_listed_and_answered_nowhere_is_refused_by_its_name(self) -> None:
        with self.assertRaisesRegex(Refused, "TOOL_ASTRAY get_impact"):
            server.read_tools(self.edited(self.SERVER, '"get_impact" =>', '"get_impacts" =>'), CRATE)

    def test_the_languages_are_those_of_the_enum(self) -> None:
        held = server.read_languages(REPO)
        self.assertIn("Rust", held.deep)
        self.assertIn("COBOL", held.deep)
        self.assertEqual(held.shallow, ("Ruby",))
        self.assertEqual(sorted(held.named.values()), sorted(held.deep + held.shallow))
        more = server.read_languages(
            self.edited(self.LANGUAGES, "pub enum Language {", "pub enum Language {\n    Zig,")
        )
        self.assertEqual(more.shallow, ("Zig", "Ruby"))
        # JavaScript is said beside the language whose grammar reads it, and is not counted, as long as the code does so.
        self.assertEqual(held.beside, {"TypeScript": "JavaScript"})
        self.assertIn("TypeScript (and JavaScript)", held.told(held.deep))
        gone = self.edited(self.LANGUAGES, '"js" | "jsx" | "mjs" | "cjs" =>', '"vue" =>')
        self.assertEqual(server.read_languages(gone).beside, {})
        with self.assertRaisesRegex(Refused, "LANGUAGES_UNREAD"):
            server.read_languages(self.edited(self.LANGUAGES, "pub enum Language {", "pub enum Tongue {"))


if __name__ == "__main__":
    unittest.main()

"""What the server registers, read from its own tables: its tools with the module that answers each, and its languages.

A table that is written in another way than the one read here is refused by name.
source: src/tool_profile.rs, src/server.rs (`dispatch_tool`), src/parser/language.rs,
src/parser/spec/registry.rs and src/parser/mod.rs, each held by the tests that the data names.
"""

from __future__ import annotations

import re
from typing import NamedTuple

from diagram_rust import Crate, shipped
from diagram_sources import Refused, Repo, body_of

PROFILES = "src/tool_profile.rs"
SERVER = "src/server.rs"
LANGUAGES = "src/parser/language.rs"
SPECS = "src/parser/spec/registry.rs"
# The dispatch: a language with a reader of its own has no specification, and is read in depth.
PARSERS = "src/parser/mod.rs"
NAMES = re.compile(r"(\w+): \[&str; (\d+)\] = \[(.*?)\];", re.S)
ARM = re.compile(r'"(\w+)" => (\w+)\(')
VARIANTS = re.compile(r"pub enum Language \{(.*?)\n\}", re.S)
# The names of the languages that are not written as their variant of `Language`.
SPELLED = {"ObjC": "Objective-C", "Cpp": "C++", "Cobol": "COBOL", "CSharp": "C#"}
EXTENSIONS = re.compile(r'((?:"[^"]+"[\s|]*)+)=> Some\(Language::(\w+)\)')
# A language that `Language` does not count, by the extension of its files: the grammar of another one reads it.
UNCOUNTED = {"js": "JavaScript"}


class Tools(NamedTuple):
    """The names of the two profiles in their order, and the module that answers each tool."""

    core: tuple[str, ...]
    full: tuple[str, ...]
    module: dict[str, str]


class Languages(NamedTuple):
    """The languages that are read in depth, and those of which the main declarations alone are read.

    `named` has each language under the word that the code writes for it: `cpp` is C++. `beside` has the one that is
    read with another and is not counted, under the name of that other: JavaScript, with TypeScript.
    """

    deep: tuple[str, ...]
    shallow: tuple[str, ...]
    named: dict[str, str]
    beside: dict[str, str]

    def told(self, names: tuple[str, ...]) -> list[str]:
        """Each name as a page says it: `TypeScript (and JavaScript)`."""
        return [f"{name} (and {self.beside[name]})" if name in self.beside else name for name in names]


def _source(repo: Repo, path: str, with_tests: bool = False) -> str:
    """The code of a file with its strings, without its comments; and without its tests unless they are asked for."""
    text = repo.read(path)
    if text is None:
        raise Refused([f"SOURCE_MISSING {path}"])
    return text if with_tests else shipped(text)[0]


def _list_of(repo: Repo, name: str) -> tuple[str, ...]:
    """The names of one table. That of the full profile stands in a test, which compares it with what is registered."""
    for match in NAMES.finditer(_source(repo, PROFILES, with_tests=True)):
        names = re.findall(r'"(\w+)"', match[3])
        if match[1] == name and len(names) == int(match[2]):
            return tuple(names)
    raise Refused([f"TOOL_LIST_UNREAD {PROFILES}:{name}"])


def read_tools(repo: Repo, crate: Crate) -> Tools:
    """The tools of the server. One that is registered and answered nowhere, or the reverse, is refused by its name."""
    core, full = _list_of(repo, "CORE_TOOL_NAMES"), _list_of(repo, "FULL_TOOL_NAMES")
    server = _source(repo, SERVER)
    start = server.find("fn dispatch_tool")
    arms = dict(ARM.findall(server, start, server.find("_ => return None", start))) if start >= 0 else {}
    answers = {
        tool: "server" if f"fn {function}(" in server else crate.exports.get(function)
        for tool, function in arms.items()
    }
    astray = (
        set(answers) ^ set(full) | set(core) - set(full) | {tool for tool, module in answers.items() if module is None}
    )
    if astray:
        raise Refused([f"TOOL_ASTRAY {name}" for name in sorted(astray)])
    return Tools(core, full, answers)


def read_languages(repo: Repo) -> Languages:
    """The languages of `Language`, in its order, parted by whether they have a deep specification or their own reader."""
    variants = VARIANTS.search(_source(repo, LANGUAGES))
    names = re.findall(r"^\s*(\w+),", variants[1], re.M) if variants else []
    named = {
        word: SPELLED.get(name, name)
        for name, word in re.findall(r'Language::(\w+) => "(\w+)"', _source(repo, LANGUAGES))
    }
    deep = set(re.findall(r"Language::(\w+) => Some\(&", _source(repo, SPECS)))
    deep |= set(re.findall(r"Language::(\w+) => Ok\(\w+::parse\(", _source(repo, PARSERS)))
    if not names or not deep <= set(names):
        raise Refused([f"LANGUAGES_UNREAD {LANGUAGES}"])
    spelled = [(name in deep, SPELLED.get(name, name)) for name in names]
    read_as = {
        extension: SPELLED.get(name, name)
        for extensions, name in EXTENSIONS.findall(body_of(_source(repo, LANGUAGES), "fn from_extension"))
        for extension in re.findall(r'"([^"]+)"', extensions)
    }
    beside = {read_as[each]: name for each, name in UNCOUNTED.items() if read_as.get(each, name) != name}
    return Languages(
        tuple(name for has, name in spelled if has), tuple(name for has, name in spelled if not has), named, beside
    )

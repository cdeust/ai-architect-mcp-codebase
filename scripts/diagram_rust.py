"""The top-level modules of a Rust crate and which of them use which, read from its `mod` and `use` paths.

The picture of what is inside the server is drawn from this reading, so a module
that is added, renamed, split into a folder or used by another one asks for a new
drawing. `scripts/codebase_diagrams.py` is the command; this file only reads.

What it reads: `mod NAME;` (with `#[path = "..."]`), `use` and written paths that
start at `crate::`, at `super::`, or at a name the crate root exports. What it
leaves out: comments, strings, and every item under `#[cfg(test)]` or `#[test]`.
A name it cannot place is refused, never skipped.
source: The Rust Reference, "Modules" (module source filenames and the `path`
attribute) and "Paths" (`crate`, `super`).
"""

from __future__ import annotations

import re
from collections.abc import Iterator
from functools import lru_cache
from pathlib import PurePosixPath
from typing import NamedTuple

ROOT_FILE = "src/lib.rs"
# A comment, a raw string, a string, or a character: what holds no path.
ASIDE = re.compile(
    r"//[^\n]*|/\*.*?\*/|r(?P<hashes>#*)\".*?\"(?P=hashes)|\"(?:\\.|[^\"\\])*\"|'(?:\\(?:u\{[^}]*\}|x..|.)|[^\\'\n])'",
    re.S,
)
TEST_ONLY = re.compile(r"#\[(?:cfg\(\s*(?:test\s*|all\(\s*(?:\w+\s*,\s*)*test\b[^\]]*)\)|test)\]")
MOD = re.compile(r"(?P<attributes>(?:#\[[^\]]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?mod\s+(?P<name>\w+)\s*(?P<end>[;{])")
PATH = re.compile(r"path\s*=\s*\"([^\"]+)\"")
CRATE = re.compile(r"\bcrate\s*::\s*(?P<next>\w+|\{|\*)")
SUPER = re.compile(r"\b(?P<up>(?:super\s*::\s*)+)(?P<next>\w+|\{)")
ENDED_BY_SEMICOLON = re.compile(r"(?:pub(?:\([^)]*\))?\s+)?(?:use|const|static|type|let)\b")
# What ends with its body. Anything else without a semicolon is a part of a list, an expression or a block.
WITH_A_BODY = re.compile(
    r"(?:pub(?:\([^)]*\))?\s+)?(?:(?:default|async|unsafe|const|extern)\s+)*(?:fn|mod|impl|struct|enum|union|trait)\b"
)
# A field, with its type or its value, or an argument.
FIELD = re.compile(r"(?:pub(?:\([^)]*\))?\s+)?\w+\s*:(?!:)")
BEFORE_AN_ITEM = re.compile(r"\s*(?:#\[[^\]]*\]\s*)*")
EXPORT = re.compile(r"\bpub\s*(?:\([^)]*\)\s*)?use\s+(?P<module>\w+)\s*::\s*(?P<what>\w+|\*|\{[^}]*\})\s*;")
DECLARED = re.compile(
    r"\bpub(?:\([^)]*\))?\s+(?:async\s+|unsafe\s+|const\s+)*(?:fn|struct|enum|trait|type|const|static)\s+(\w+)"
)
REEXPORTED = re.compile(r"\bpub(?:\([^)]*\))?\s+use\s+([^;]*);")
OPENED = re.compile(r"^(?:self\s*::\s*)?(?P<module>\w+)\s*::\s*\*$")
KEYWORDS = {"as", "crate", "self", "super"}


class Unread(Exception):
    """What this reader cannot place, as `CODE where`."""


class File(NamedTuple):
    path: str
    module: tuple[str, ...]  # ("parser", "spec") for src/parser/spec/mod.rs


class Crate(NamedTuple):
    """`modules` in the order the crate declares them; `files` and `uses` by top-level module.

    `exports` has the module of each name that the crate root takes out of one.
    """

    modules: tuple[str, ...]
    files: dict[str, tuple[str, ...]]
    uses: dict[str, tuple[str, ...]]
    exports: dict[str, str]


def _blank(text: str) -> str:
    return re.sub(r"[^\n]", " ", text)


def _without(text: str, keep_strings: bool) -> str:
    """The text with its comments, and its strings unless kept, turned into spaces: every position stays the same."""

    def side(match: re.Match) -> str:
        whole = match.group(0)
        return whole if keep_strings and not whole.startswith(("//", "/*")) else _blank(whole)

    return ASIDE.sub(side, text)


def closing(text: str, opening: int) -> int:
    """The position after the bracket that closes the one at `opening`."""
    depth = 0
    for at in range(opening, len(text)):
        depth += {"{": 1, "(": 1, "[": 1, "}": -1, ")": -1, "]": -1}.get(text[at], 0)
        if depth == 0:
            return at + 1
    raise Unread("RUST_BRACE_OPEN")


def _item_end(code: str, start: int) -> int:
    """Where the item that starts at `start`, after its attributes, ends: at its semicolon, or with its body. A part of
    a list ends before the comma of the next one, or with the list: a variant, a field, an argument, an arm."""
    start = BEFORE_AN_ITEM.match(code, start).end()
    by_semicolon = ENDED_BY_SEMICOLON.match(code, start) is not None
    in_a_list = not by_semicolon and WITH_A_BODY.match(code, start) is None
    is_field = in_a_list and FIELD.match(code, start) is not None
    at, types = start, 0
    while at < len(code):
        sign = code[at]
        if in_a_list and (sign in ")]}" or (sign == "," and types == 0)):
            return at
        if sign in "([{":
            at = closing(code, at)
            if sign == "{" and not (by_semicolon or is_field):
                return at
            continue
        at += 1
        if sign == ";":
            return at
        # The types that a type takes, and not the arrow of a function or of an arm.
        types += (sign == "<") - (sign == ">" and code[at - 2] not in "-=")
    return at


@lru_cache(maxsize=None)
def shipped(text: str) -> tuple[str, str]:
    """The source without its comments and test items: once with its strings, once with them blanked too."""
    code, written = _without(text, False), _without(text, True)
    at = 0
    while found := TEST_ONLY.search(code, at):
        end = _item_end(code, found.end())
        code = code[: found.start()] + _blank(code[found.start() : end]) + code[end:]
        written = written[: found.start()] + _blank(written[found.start() : end]) + written[end:]
        at = end
    return written, code


def _module_file(repo, file: File, name: str, attributes: str) -> str:
    """The file of `mod name;` as `file` declares it."""
    here = PurePosixPath(file.path)
    if given := PATH.search(attributes):
        parts: list[str] = []
        for part in (here.parent / given.group(1)).parts:
            parts = parts[:-1] if part == ".." else [*parts, part]
        candidates = ["/".join(parts)]
    else:
        home = here.parent if here.name in ("lib.rs", "main.rs", "mod.rs") else here.parent / here.stem
        candidates = [f"{home}/{name}.rs", f"{home}/{name}/mod.rs"]
    held = [path for path in candidates if repo.read(path) is not None]
    if len(held) != 1:
        raise Unread(f"RUST_MODULE_FILE {file.path}: mod {name}")
    return held[0]


@lru_cache(maxsize=None)
def _declared(written: str, code: str) -> tuple[tuple[str, str], ...]:
    """Each `mod name;` of a file: the name, and what is written before it."""
    return tuple(
        (match["name"], written[match.start() : match.start("name")])
        for match in MOD.finditer(code)
        if match["end"] == ";"
    )


def shipped_files(repo) -> dict[File, str]:
    """Every file the crate ships, from its root down, with its code (no comment, no string, no test item)."""
    found: dict[File, str] = {}
    waiting = [File(ROOT_FILE, ())]
    while waiting:
        file = waiting.pop()
        text = repo.read(file.path)
        if text is None:
            raise Unread(f"RUST_ROOT_MISSING {file.path}")
        written, found[file] = shipped(text)
        waiting += [
            File(_module_file(repo, file, name, before), (*file.module, name))
            for name, before in _declared(written, found[file])
        ]
    return found


def _group(code: str, opening: int) -> list[str]:
    """The first name of each entry of the `{...}` at `opening`."""
    names, depth, fresh = [], 0, True
    for token in re.finditer(r"[{},]|\w+", code[opening : closing(code, opening)]):
        word = token.group(0)
        if word == "{":
            depth += 1
        elif word == "}":
            depth -= 1
        elif word == ",":
            fresh = fresh or depth == 1
            continue
        elif depth == 1 and fresh:
            names.append(word)
        fresh = word == "{" and depth == 1
    return names


def _named(code: str, match: re.Match) -> list[str]:
    """The names a path that `match` starts goes to."""
    following = match["next"]
    return _group(code, match.end() - 1) if following == "{" else [following]


def _bodies(file: File, code: str) -> Iterator[tuple[int, str]]:
    """The code of the file and of each module written inside it, each with its depth under the crate root."""
    outside = code
    for match in MOD.finditer(code):
        if match["end"] == "{" and outside[match.start()] != " ":
            end = closing(code, match.end() - 1)
            inner = File(file.path, (*file.module, match["name"]))
            yield from _bodies(inner, code[match.end() : end - 1])
            outside = outside[: match.start()] + _blank(code[match.start() : end]) + outside[end:]
    yield len(file.module), outside


@lru_cache(maxsize=None)
def _root_names(file: File, code: str, known: frozenset[str]) -> frozenset[str]:
    """The names of the crate root that the file goes to."""
    names: set[str] = set()
    for depth, body in _bodies(file, code):
        for match in CRATE.finditer(body):
            names |= known & set(re.findall(r"\w+", body)) if match["next"] == "*" else set(_named(body, match))
        for match in SUPER.finditer(body):
            if match["up"].count("super") == depth:
                names |= set(_named(body, match))
    return frozenset(names)


def _offers(codes: dict[tuple[str, ...], str], module: tuple[str, ...]) -> set[str]:
    """The names that a module declares for others or hands on, with those of a module below it that it opens whole."""
    code = codes.get(module, "")
    names = set(DECLARED.findall(code))
    for taken in REEXPORTED.findall(code):
        whole = OPENED.search(taken)
        names |= _offers(codes, (*module, whole["module"])) if whole else set(re.findall(r"\w+", taken)) - KEYWORDS
    return names


def _exports(sources: dict[File, str]) -> dict[str, str]:
    """The names that the crate root takes out of a module, each with its module."""
    exported: dict[str, str] = {}
    codes = {file.module: code for file, code in sources.items()}
    for match in EXPORT.finditer(codes[()]):
        module, what = match["module"], match["what"]
        names = _offers(codes, (module,)) if what == "*" else re.findall(r"\w+", what)
        exported.update({name: module for name in names if name != module})
    return exported


def read_crate(repo) -> Crate:
    """The crate of `repo`; raises Unread with what it could not place."""
    sources = shipped_files(repo)
    root = sources[File(ROOT_FILE, ())]
    modules = tuple(match["name"] for match in MOD.finditer(root) if match["end"] == ";")
    exported = _exports(sources)
    known = frozenset(modules) | frozenset(exported)
    files: dict[str, list[str]] = {module: [] for module in modules}
    uses: dict[str, set[str]] = {module: set() for module in modules}
    for file, code in sources.items():
        if not file.module:
            continue
        own = file.module[0]
        files[own].append(file.path)
        for name in sorted(_root_names(file, code, known)):
            if name not in known:
                raise Unread(f"RUST_NAME_UNKNOWN {file.path}: crate::{name}")
            uses[own].add(name if name in files else exported[name])
    return Crate(
        modules,
        {module: tuple(sorted(paths)) for module, paths in files.items()},
        {module: tuple(each for each in modules if each in uses[module] and each != module) for module in modules},
        exported,
    )

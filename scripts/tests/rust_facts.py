"""Which files of the server have a function that gives a fact to a proved table, read from the calls in its code.

A function asks a table when it names an item of `src/decisions/`. A fact comes to it by a call: from a function that it
calls, or from one that calls it and hands it an argument. A file that grew too long is split, and what gave a fact in
it does so from a file beside it then. So the reading goes on inside a split, both ways, as far as the calls go. Out of
a split it goes one step, to what a function of those calls and to who hands an argument to one that asks, and on in the
split that it comes to. With a second step most files of the server would be there.

A split is a module file and those of the folder with its name: `git_diff.rs` and `git_diff/`. A call of a method goes
to each function of that name on a type that the caller's file names, and to those of its own split. A constant that is
named is a function that is called. A name that no file of the crate declares is one of another crate, or of the
language. `test_decision_surface.py` holds the list of what decides against this reading (ADR-0062, point 17).
source: The Rust Reference, "Paths", "Use declarations" and "Method-call expressions".
"""

from __future__ import annotations

from collections import defaultdict
from collections.abc import Callable, Iterable, Iterator
from functools import lru_cache
from pathlib import Path, PurePosixPath
import re
import sys
from typing import NamedTuple

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from diagram_rust import closing, shipped_files  # noqa: E402

DECISIONS = "decisions"
FUNCTION = re.compile(r"\bfn\s+(\w+)")
# Not the constant that a generic function or type takes: `<const N: usize>`.
CONSTANT = re.compile(r"(?<![<,])(?<![<,]\s)\b(?:const|static)\s+(?:mut\s+)?(\w+)\s*:")
TYPE = re.compile(r"\b(?:struct|enum|union|trait|type)\s+(\w+)")
IMPL = re.compile(r"\b(?:impl|trait)\b")
USE = re.compile(r"\buse\s+([^;]+);")
GROUP = re.compile(r"(?P<before>(?:\w+\s*::\s*)*)\{(?P<inside>.*)\}", re.S)
TAKEN = re.compile(r"(?P<before>(?:\w+\s*::\s*)*)(?P<name>\w+|\*)(?:\s+as\s+(?P<other>\w+))?")
PATH = re.compile(r"(?<![\w.:])\w+(?:\s*::\s*(?:<[^<>]*>\s*::\s*)?\w+)*")
METHOD = re.compile(r"\.\s*(\w+)\s*(?:::\s*<[^()]*>\s*)?\(")
OF_ITS_TYPE = re.compile(r"\bSelf\s*::\s*(\w+)")
OF_A_VALUE = re.compile(r"[^(]*\(\s*(?:&\s*(?:'\w+\s+)?)?(?:mut\s+)?self\b")
TAKES_ONE = re.compile(r"\(\s*[^\s)]")
IN_ANGLES = re.compile(r"<[^<>]*>")


class Function(NamedTuple):
    path: str
    name: str
    owners: frozenset[str]  # the type and the trait of the `impl`, or the `trait`, that it is in
    head: str  # from the name to the body
    body: str


class Place(NamedTuple):
    """A file, and the path in it of what a name goes to: nothing for the module itself."""

    path: str
    item: tuple[str, ...]


class Texts(dict):
    """The files as `diagram_rust` reads them."""

    read = dict.get


def _words(text: str) -> tuple[str, ...]:
    return tuple(re.findall(r"\w+", text))


def _plain(text: str) -> str:
    """The text without what is between angle brackets, however deep."""
    while (less := IN_ANGLES.sub("", text)) != text:
        text = less
    return text


def _until(code: str, at: int, ends: str) -> int:
    """Where the first of these signs is from `at` on, outside every bracket."""
    depth = 0
    while depth or code[at] not in ends:
        depth += (code[at] in "([{") - (code[at] in ")]}")
        at += 1
    return at


def _functions(path: str, code: str) -> Iterator[Function]:
    """The functions of a file that have a body, and its constants."""
    held = []
    for match in IMPL.finditer(code):
        # An `impl Trait` that a function takes ends at the bracket of the function, and holds nothing.
        at = _until(code, match.end(), "{;)")
        named = re.split(r"\bwhere\b", _plain(code[match.end() : at].replace("->", "")))[0]
        held.append((at, closing(code, at), frozenset(_words(named))))

    def owners(match: re.Match) -> frozenset[str]:
        return next((names for start, end, names in held if start < match.start() < end), frozenset())

    for match in FUNCTION.finditer(code):
        at = _until(code, match.end(), "{;")
        if code[at] == "{":
            yield Function(path, match[1], owners(match), code[match.end() : at], code[at : closing(code, at)])
    for match in CONSTANT.finditer(code):
        yield Function(path, match[1], owners(match), "", code[match.end() : _until(code, match.end(), ";")])


def _parts(text: str) -> Iterator[str]:
    """The entries of a group of `use`."""
    depth = last = 0
    for at, sign in enumerate(text):
        depth += (sign == "{") - (sign == "}")
        if sign == "," and depth == 0:
            yield text[last:at]
            last = at + 1
    yield text[last:]


def _taken(text: str, before: tuple[str, ...] = ()) -> Iterator[tuple[str, tuple[str, ...]]]:
    """Each name that a `use` brings, with its whole path; `*` is the name of all that a module has."""
    text = text.strip()
    if group := GROUP.fullmatch(text):
        for part in _parts(group["inside"]):
            yield from _taken(part, before + _words(group["before"]))
    elif one := TAKEN.fullmatch(text):
        inside = before + _words(one["before"])
        if one["name"] == "self":
            yield one["other"] or inside[-1], inside
        elif one["name"] == "*":
            yield "*", inside
        else:
            yield one["other"] or one["name"], (*inside, one["name"])


class Names:
    """What each name of a shipped file goes to, in the crate."""

    def __init__(self, code: dict[str, str], module: dict[str, tuple[str, ...]]):
        self.module = module
        self.file = {names: path for path, names in module.items()}
        kinds = (FUNCTION, CONSTANT, TYPE)
        self.items = {path: {name for kind in kinds for name in kind.findall(text)} for path, text in code.items()}
        self.uses: dict[str, dict[str, tuple[str, ...]]] = defaultdict(dict)
        self.opened: dict[str, list[tuple[str, ...]]] = defaultdict(list)
        self.known: dict[tuple[str, str], tuple[Place, ...]] = {}
        for path, text in code.items():
            for name, names in (it for match in USE.finditer(text) for it in _taken(match[1])):
                if (whole := self._from_the_root(path, names)) is None:
                    continue
                if name == "*":
                    self.opened[path].append(whole)
                else:
                    self.uses[path][name] = whole

    def _from_the_root(self, path: str, names: tuple[str, ...]) -> tuple[str, ...] | None:
        """The path from the crate root of a path that a file writes; None for one that begins with a name of its own,
        of another crate or of the language."""
        here = self.module[path]
        if names[0] == "crate":
            return names[1:]
        if names[0] == "self":
            return here + names[1:]
        if names[0] == "super":
            up = next((at for at, name in enumerate(names) if name != "super"), len(names))
            return here[: len(here) - up] + names[up:]
        if (*here, names[0]) in self.file:
            return here + names
        taken = self.uses[path].get(names[0])
        return taken and taken + names[1:]

    def _in_a_file(self, whole: tuple[str, ...]) -> Place:
        """The deepest module file of a path from the crate root, and the rest of the path."""
        depth = next(depth for depth in range(len(whole), -1, -1) if whole[:depth] in self.file)
        return Place(self.file[whole[:depth]], whole[depth:])

    def _declared(self, place: Place, seen: frozenset[Place] = frozenset()) -> Place | None:
        """The file that declares what a path goes to, through each `use` that hands it on; None when no file does."""
        path, item = place
        if not item or item[0] in self.items[path]:
            return place
        if place in seen:
            return None
        if taken := self.uses[path].get(item[0]):
            return self._declared(self._in_a_file(taken + item[1:]), seen | {place})
        opened = (self._in_a_file(module + item) for module in self.opened[path])
        return next(filter(None, (self._declared(one, seen | {place}) for one in opened)), None)

    def _goes_to(self, path: str, names: tuple[str, ...]) -> Iterator[Place]:
        """What a path that a file writes goes to. A name that a macro declares is in the module that the path says. The
        path of a module can be that of a function too: `mod walk; pub use walk::walk;`."""
        whole = self._from_the_root(path, names)
        place = Place(path, names) if whole is None else self._in_a_file(whole)
        if found := self._declared(place) or (whole and place):
            yield found
        if not place.item and (other := self._declared(Place(self.file[whole[:-1]], whole[-1:]))):
            yield other

    def in_text(self, path: str, text: str) -> Iterator[Place]:
        """What the paths in a text of the file `path` go to."""
        for written in {*PATH.findall(text)}:
            if (path, written) not in self.known:
                self.known[path, written] = (*self._goes_to(path, _words(_plain(written))),)
            yield from self.known[path, written]


class Calls:
    """The functions of the crate, which of them calls which, and which asks a table."""

    def __init__(self, repo: Texts):
        sources = shipped_files(repo)
        self.code = {file.path: code for file, code in sources.items()}
        self.names = Names(self.code, {file.path: file.module for file in sources})
        self.named: dict[str, list[Function]] = defaultdict(list)
        functions = [
            it for path, code in self.code.items() if not self._is_table(path) for it in _functions(path, code)
        ]
        for function in functions:
            self.named[function.name].append(function)
        self.types = {path: self._types(path) for path in self.code}
        self.called = {it: frozenset(self._called(it)) for it in functions}
        self.callers: dict[Function, set[Function]] = defaultdict(set)
        for function, called in self.called.items():
            for other in called:
                self.callers[other].add(function)
        self.asking = {it for it in functions if any(self._is_table(place.path) for place in self._places(it))}

    def _is_table(self, path: str) -> bool:
        return self.names.module[path][:1] == (DECISIONS,)

    def _places(self, function: Function) -> Iterator[Place]:
        return self.names.in_text(function.path, function.head + function.body)

    def _types(self, path: str) -> frozenset[str]:
        """The names of what a file names, the types among them."""
        return frozenset(place.item[0] for place in self.names.in_text(path, self.code[path]) if place.item)

    def _called(self, function: Function) -> Iterator[Function]:
        """The functions that a function names, and those that its calls of a method can go to."""
        for path, item in self._places(function):
            if len(item) == 1:
                yield from (it for it in self.named[item[0]] if it.path == path)
            elif item:
                yield from (it for it in self.named[item[-1]] if item[0] in it.owners)
        for name in OF_ITS_TYPE.findall(function.body):
            yield from (it for it in self.named[name] if it.owners & function.owners)
        for name in {*METHOD.findall(function.body)}:
            yield from (it for it in self.named[name] if OF_A_VALUE.match(it.head) and self._is_near(it, function))

    def _is_near(self, method: Function, caller: Function) -> bool:
        return self._split(method) == self._split(caller) or not method.owners.isdisjoint(self.types[caller.path])

    def _split(self, function: Function) -> str:
        """The first module file, from the crate root, whose folder has this file; the file itself when none has."""
        folders = [f"{folder}.rs" for folder in PurePosixPath(function.path).parents]
        return next((file for file in reversed(folders) if file in self.code), function.path)

    def _follow(self, start: Iterable[Function], step: Callable[[Function], Iterable[Function]]) -> set[Function]:
        """The functions of `start`, and those that `step` goes to from them inside their split."""
        found, waiting = set(start), [*start]
        while waiting:
            one = waiting.pop()
            more = {it for it in step(one) if self._split(it) == self._split(one)} - found
            found |= more
            waiting += more
        return found

    def givers(self) -> frozenset[str]:
        """The files whose functions ask a table or give it a fact."""
        inside = self._follow(self._follow(self.asking, self.callers.__getitem__), self.called.__getitem__)
        handing = {it for one in self.asking if TAKES_ONE.search(one.head) for it in self.callers[one]}
        outside = handing.union(*(self.called[it] for it in inside))
        return frozenset(it.path for it in self._follow(inside | outside, self.called.__getitem__))


@lru_cache(maxsize=None)
def _givers(files: tuple[tuple[str, str], ...]) -> frozenset[str]:
    return Calls(Texts(files)).givers()


def givers(files: dict[str, str]) -> frozenset[str]:
    """The files of the server, of these with their texts, whose functions ask a proved table or give it a fact."""
    return _givers(tuple(sorted((path, text) for path, text in files.items() if path.endswith(".rs"))))

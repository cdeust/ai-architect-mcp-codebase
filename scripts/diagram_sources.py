"""What the pictures of this repository are made from: its files, their data, and the numbers that the code writes.

A picture says something of the code in one of three ways. A number is written in
no text: the text holds `{name}`, and the value is the one that a file writes
after the words the data names (here). A sentence names the code that does what it
says and a test that holds it (diagram_evidence). What is a list in the code
(modules, tools, jobs) is read by a reader of its own.
"""

from __future__ import annotations

import ast
import json
import operator
import re
from pathlib import Path

SAFE_PATH = re.compile(
    r"[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*"
)  # with fullmatch; relative: no leading slash, no empty part
PLACE = re.compile(r"\{(\w+)\}")
# A digit, or a number in letters: neither belongs in a text of the data. `one` is left out, it is an ordinary word.
NUMBER_IN_TEXT = re.compile(
    r"\d|\b(?:two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|twenty|thirty|dozens?|hundreds?)\b", re.I
)
# Names that hold a digit and count nothing.
NAMES_WITH_DIGITS = re.compile(r"\bSHA-256\b")
WRITTEN_NUMBER = re.compile(r"\s*([\d][\w.]*(?:\s*(?:\*|<<)\s*[\d][\w.]*)*)")
OPERATORS = {ast.Mult: operator.mul, ast.LShift: operator.lshift}


class Refused(Exception):
    """A source the generator will not draw, with every reason as `CODE where`."""

    def __init__(self, reasons: list[str]):
        super().__init__("; ".join(reasons))
        self.reasons = reasons


class Repo:
    """The repository at `root`, read once per file; a missing file reads as None."""

    def __init__(self, root: Path, files: dict[str, str | None] | None = None):
        self.root = root
        self.files = dict(files or {})

    def read(self, path: str) -> str | None:
        if path not in self.files:
            file = self.root / path
            # The bytes as committed: no newline translation, so a digest is the digest of the file.
            self.files[path] = file.read_bytes().decode("utf-8") if file.is_file() else None
        return self.files[path]

    def listing(self, folder: str, name: str) -> list[str]:
        """The paths `folder/name`, where `name` is a glob of one or more parts, in order."""
        found = {path.relative_to(self.root).as_posix() for path in (self.root / folder).glob(name) if path.is_file()}
        pattern = re.compile(re.escape(f"{folder}/{name}").replace(r"\*", "[^/]*"))
        found |= {path for path, text in self.files.items() if text is not None and pattern.fullmatch(path)}
        return sorted(path for path in found if self.files.get(path, "") is not None)

    def overlay(self, files: dict[str, str | None]) -> "Repo":
        """The same repository with some files replaced (a string) or removed (None)."""
        return Repo(self.root, {**self.files, **files})


def load_json(repo: Repo, path: str):
    """A source read as JSON, or Refused naming it."""
    text = repo.read(path)
    if text is None:
        raise Refused([f"SOURCE_MISSING {path}"])
    try:
        return json.loads(text)
    except json.JSONDecodeError:
        raise Refused([f"SOURCE_NOT_JSON {path}"]) from None


def is_text(value) -> bool:
    return isinstance(value, str) and value.strip() != ""


def shape_reasons(value, required: tuple[str, ...], optional: tuple[str, ...], where: str) -> list[str]:
    """Why `value` is not an object with these keys, all of the first and any of the second."""
    if not isinstance(value, dict) or not set(required) <= set(value) <= set(required) | set(optional):
        return [f"DATA_BAD_SHAPE {where}"]
    return []


def body_of(text: str, function: str) -> str:
    """The text of the one function `function` ("fn name" or "def name"), up to the line where its indent ends."""
    match = re.search(
        rf"^([ \t]*)[^\n]*\b{re.escape(function)}(?:<[^\n]*?>)?\([^\n]*\n(?:\1[ \t}}\])][^\n]*\n|[ \t]*\n)*", text, re.M
    )
    return match.group(0) if match else ""


# ---------------------------------------------------------------- the numbers a text takes from the code


def _value(written: str) -> int | float:
    """The value of a number as Rust, Python, YAML or a shell writes it, or of a product or a shift of them."""

    def read(node: ast.AST) -> int | float:
        if isinstance(node, ast.BinOp):
            return OPERATORS[type(node.op)](read(node.left), read(node.right))
        return node.value

    return read(ast.parse(written, mode="eval").body)


def _in_unit(value: int | float, unit: str) -> str:
    """The value as a reader says it. A size or a time that is not whole in its unit is refused."""
    if unit == "count":
        return str(value)
    size, name = {"MiB": (1 << 20, "MiB"), "KiB": (1 << 10, "KiB"), "microseconds": (1_000_000, "seconds")}[unit]
    if value % size:
        raise ValueError(unit)
    return f"{value // size} {name}"


def read_fact(repo: Repo, fact: dict, where: str) -> str:
    """The number that a file writes right after the words `after`, which it holds once; or how many files there are."""
    if isinstance(fact, dict) and set(fact) == {"folder", "files"}:
        found = repo.listing(fact["folder"], fact["files"])
        if not found:
            raise Refused([f"FACT_WITHOUT_FILES {where}:{fact['folder']}/{fact['files']}"])
        return str(len(found))
    if shape_reasons(fact, ("path", "after", "unit"), ("within",), where):
        raise Refused([f"DATA_BAD_SHAPE {where}"])
    text = repo.read(fact["path"])
    if text is None:
        raise Refused([f"FACT_MISSING_FILE {where}:{fact['path']}"])
    if "within" in fact:
        text = body_of(text, fact["within"])
    places = [match.end() for match in re.finditer(re.escape(fact["after"]), text)]
    number = WRITTEN_NUMBER.match(text, places[0]) if len(places) == 1 else None
    if number is None:
        raise Refused([f"FACT_MISSING_NUMBER {where}:{fact['after']}"])
    try:
        return _in_unit(_value(number.group(1).replace("_", "")), fact["unit"])
    except (KeyError, SyntaxError, ValueError):
        raise Refused([f"FACT_NOT_IN_UNIT {where}:{number.group(1)}"]) from None


class Words:
    """The texts of a picture. Each `{name}` takes the value of a fact; a number that no fact gives is refused."""

    def __init__(self, repo: Repo, facts: dict, computed: dict[str, str]):
        self.values = dict(computed)
        self.reasons: list[str] = []
        self.waiting: set[str] = set(facts)
        for name, fact in facts.items():
            try:
                self.values[name] = read_fact(repo, fact, f"facts.{name}")
            except Refused as refused:
                self.reasons += refused.reasons
                self.values[name] = ""

    def fill(self, text, where: str) -> str:
        """The text with its values, or the empty text and a reason."""
        if not is_text(text):
            self.reasons.append(f"DATA_BAD_TEXT {where}")
            return ""
        if NUMBER_IN_TEXT.search(NAMES_WITH_DIGITS.sub("", PLACE.sub("", text))):
            self.reasons.append(f"TEXT_WRITES_A_NUMBER {where}")
        names = PLACE.findall(text)
        self.waiting -= set(names)
        self.reasons += [f"TEXT_UNKNOWN_FACT {where}:{name}" for name in names if name not in self.values]
        return PLACE.sub(lambda match: self.values.get(match[1], ""), text)

    def finish(self) -> list[str]:
        """Every reason found, with each fact that no text took."""
        return [*self.reasons, *(f"FACT_UNUSED facts.{name}" for name in sorted(self.waiting))]

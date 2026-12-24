"""What holds a sentence of a picture: the code that does what it says, and a test that would fail without it.

Every sentence that a card shows is in its `holds`, word for word, with its code
and its test; or in its `plain`, when it explains a word or tells what another
project does, and then a person reads it and no program. A sentence that is in
neither is refused, and so is a claim that the card no longer says.

An entry is refused once its file or its name is gone, once the function lost a
text of its `quotes`, once a test cannot fail (ignored, skipped, empty), and once
a job or a step of a workflow runs under a condition that `when` does not say.
"""

from __future__ import annotations

import ast
import re
from functools import lru_cache

from diagram_sources import PLACE, SAFE_PATH, Repo, body_of, is_text, shape_reasons
from diagram_workflows import FOLDER, conditions_of, part_of

COMMENT = re.compile(r"^\s*(?://|#(?!\[)).*$", re.M)
SENTENCE_END = re.compile(r"(?<=[.?!])\s+")
# The decorators of unittest that keep a test from failing, whatever the machine.
ASLEEP = {"skip", "expectedFailure"}
CLAIM = ("claim", "code", "test")


def _declares(text: str, symbol: str) -> bool:
    """Whether a line that is no comment holds the whole name: `fn read` is not in `fn read_all`."""
    start = r"(?<!\w)" if re.match(r"\w", symbol) else ""
    end = r"(?!\w)" if re.search(r"\w\Z", symbol) else ""
    return re.search(f"{start}{re.escape(symbol)}{end}", COMMENT.sub("", text)) is not None


# ---------------------------------------------------------------- a test that its runner starts, and that can fail


def _rust_test(text: str, symbol: str) -> str | None:
    """Why this Rust function is no test that can fail; None when it is one."""
    code = COMMENT.sub("", text)
    found = re.search(rf"((?:#\[[^\]]*\]\s*)*){re.escape(symbol)}\(", code)
    if found is None or "#[test]" not in found[1]:
        return "EVIDENCE_MISSING_NAME"
    inside = body_of(code, symbol).partition("{")[2]
    return None if "#[ignore" not in found[1] and re.search(r"\w!?\(", inside) else "EVIDENCE_TEST_ASLEEP"


def _word(decorator: ast.expr) -> str:
    """The last name of a decorator: `skip` of `@unittest.skip("why")`."""
    node = decorator.func if isinstance(decorator, ast.Call) else decorator
    return node.attr if isinstance(node, ast.Attribute) else getattr(node, "id", "")


def _python_asleep(holder: ast.AST, function: ast.FunctionDef) -> bool:
    """Whether this test ends before it checks anything: it is skipped, or it calls nothing."""
    if any(_word(each) in ASLEEP for each in [*function.decorator_list, *getattr(holder, "decorator_list", [])]):
        return True
    said = function.body[1:] if ast.get_docstring(function) is not None else function.body
    first = said[0] if said else None
    leaves = isinstance(first, (ast.Pass, ast.Return, ast.Raise)) or (
        isinstance(first, ast.Expr) and isinstance(first.value, ast.Call) and _word(first.value) == "skipTest"
    )
    return leaves or not any(isinstance(node, ast.Call) for each in said for node in ast.walk(each))


def _python_test(text: str, symbol: str) -> str | None:
    """Why this Python function is no test that can fail; None when it is one."""
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return "EVIDENCE_UNREAD"
    found = [
        (holder, each)
        for holder in ast.walk(tree)
        if isinstance(holder, (ast.Module, ast.ClassDef))
        for each in holder.body
        if isinstance(each, ast.FunctionDef) and f"def {each.name}" == symbol
    ]
    if not found:
        return "EVIDENCE_MISSING_NAME"
    return "EVIDENCE_TEST_ASLEEP" if any(_python_asleep(*each) for each in found) else None


@lru_cache(maxsize=None)
def _test_reason(text: str, symbol: str) -> str | None:
    if symbol.startswith("fn "):
        return _rust_test(text, symbol)
    return _python_test(text, symbol) if symbol.startswith("def test_") else "EVIDENCE_MISSING_NAME"


# ---------------------------------------------------------------- an entry: a file, a name in it, and what it holds


def _of_workflow(entry: dict, text: str, where: str) -> list[str]:
    """Why the job or the step that an entry names is gone, or runs under a condition that the entry does not say."""
    if not part_of(text, entry["symbol"]):
        return [f"EVIDENCE_MISSING_NAME {where}:{entry['symbol']}"]
    held, said = conditions_of(text, entry["symbol"]), entry.get("when", [])
    return [f"EVIDENCE_CONDITION {where}: {each}" for each in held if each not in said] + [
        f"EVIDENCE_CONDITION_GONE {where}: {each}" for each in said if each not in held
    ]


def _part(path: str, text: str, symbol: str) -> str:
    """The part of the file that an entry names: a job or a step, a function, or the whole file for another name."""
    if path.startswith(f"{FOLDER}/"):
        return part_of(text, symbol)
    function = symbol[:-2] if symbol.endswith("()") else symbol
    return body_of(text, function) if function != symbol or re.match(r"(?:fn|def) \w+\Z", symbol) else text


def evidence_reasons(repo: Repo, entry, kind: str, where: str) -> list[str]:
    """Why the `code` or the `test` of a claim does not hold it."""
    if shape_reasons(entry, ("path", "symbol"), ("quotes", "when"), where) or not is_text(entry["symbol"]):
        return [f"DATA_BAD_SHAPE {where}"]
    path, symbol = entry["path"], entry["symbol"]
    if not isinstance(path, str) or not SAFE_PATH.fullmatch(path) or ".." in path.split("/"):
        return [f"DATA_BAD_PATH {where}"]
    text = repo.read(path)
    if text is None:
        return [f"EVIDENCE_MISSING_FILE {where}:{path}"]
    if kind == "test":
        wrong = _test_reason(text, symbol)
        reasons = [f"{wrong} {where}:{symbol}"] if wrong else []
    elif path.startswith(f"{FOLDER}/"):
        reasons = _of_workflow(entry, text, where)
    else:
        reasons = [] if _declares(text, symbol) else [f"EVIDENCE_MISSING_NAME {where}:{symbol}"]
    if reasons:
        return reasons
    held = _part(path, text, symbol) if entry.get("quotes") else ""
    return [f"EVIDENCE_MISSING_QUOTE {where}:{quote}" for quote in entry.get("quotes", []) if quote not in held]


def pairs_of(claim: dict) -> list[dict]:
    """The code and the test of a claim, then those of `also` when one pair does not hold the whole sentence."""
    return [{kind: claim[kind] for kind in ("code", "test")}, *claim.get("also", [])]


def claim_reasons(repo: Repo, claims, where: str) -> list[str]:
    """Why a list of claims is refused. Each one says something, and names the code and the test that hold it."""
    if not isinstance(claims, list) or not claims:
        return [f"DATA_NOT_LIST {where}"]
    reasons: list[str] = []
    for index, claim in enumerate(claims):
        at = f"{where}[{index}]"
        shape = shape_reasons(claim, CLAIM, ("also",), at)
        shape += [r for pair in ([] if shape else pairs_of(claim)) for r in shape_reasons(pair, CLAIM[1:], (), at)]
        reasons += shape
        for number, pair in enumerate([] if shape else pairs_of(claim)):
            more = f".also[{number - 1}]" if number else ""
            for kind in CLAIM[1:]:
                reasons += evidence_reasons(repo, pair[kind], kind, f"{at}{more}.{kind}")
    return reasons


# ---------------------------------------------------------------- each sentence, and what holds it


def sentences(text: str) -> list[str]:
    """The sentences of a text. A colon does not end one: what follows it belongs to it."""
    return [each for each in SENTENCE_END.split(text.strip()) if each]


def sentence_reasons(texts: list[str], part: dict, where: str) -> list[str]:
    """Why the sentences of a part of the picture are not those of its `holds` and of its `plain`, each in one.

    One that is a value alone, `{languages}` or `{languages}.`, is read in the code and needs neither.
    """
    said = [each for text in texts for each in sentences(text) if not PLACE.fullmatch(each.removesuffix("."))]
    claimed = [claim["claim"] for claim in part.get("holds", [])]
    plain = part.get("plain", [])
    return [
        *(f"SENTENCE_WITHOUT_CLAIM {where}: {each}" for each in said if each not in claimed and each not in plain),
        *(f"CLAIM_NOT_SAID {where}: {each}" for each in [*claimed, *plain] if each not in said),
        *(f"CLAIM_TWICE {where}: {each}" for each in sorted({*claimed}) if [*claimed, *plain].count(each) > 1),
    ]

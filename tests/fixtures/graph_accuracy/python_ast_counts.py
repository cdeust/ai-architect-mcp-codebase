#!/usr/bin/env python3
"""What Python's own parser counts in each .py file under a directory, for tests/python_ast_parity.rs.

    python_ast_counts.py ROOT    prints {file: [imports, constants, functions, classes, methods]} as JSON

The definitions are those of the graph: a name brought in by an import statement, an UPPER_SNAKE_CASE name assigned at
the top of the module, a function or a class at the top of the module, a function directly in such a class. An import, a
constant and a class are counted by name, for the graph has one node for a name that is bound again; a function and a
method are counted by definition, for it has one node for each. A file that does not parse is an error: a file left out
would be one that nothing compares.
"""

from __future__ import annotations

import ast
import json
import sys
from pathlib import Path

FUNCTIONS = (ast.FunctionDef, ast.AsyncFunctionDef)


def constant(target: ast.expr) -> set[str]:
    """The name that this target binds, if it is one of a constant."""
    named = isinstance(target, ast.Name) and target.id.isupper() and target.id.replace("_", "").isalnum()
    return {target.id} if named else set()


def imported(node: ast.Import | ast.ImportFrom) -> set[str]:
    """What the graph calls each name of this statement: its alias, or else its path."""
    start = "" if isinstance(node, ast.Import) else "." * node.level + (f"{node.module}." if node.module else "")
    return {alias.asname or start + alias.name for alias in node.names}


def counts(module: ast.Module) -> list[int]:
    imports: set[str] = set()
    constants: set[str] = set()
    classes: set[str] = set()
    functions = methods = 0
    for node in module.body:
        if isinstance(node, (ast.Import, ast.ImportFrom)):
            imports |= imported(node)
        elif isinstance(node, (ast.Assign, ast.AnnAssign)):
            targets = node.targets if isinstance(node, ast.Assign) else [node.target]
            constants |= set().union(*map(constant, targets))
        elif isinstance(node, FUNCTIONS):
            functions += 1
        elif isinstance(node, ast.ClassDef):
            classes.add(node.name)
            methods += sum(isinstance(item, FUNCTIONS) for item in node.body)
    return [len(imports), len(constants), functions, len(classes), methods]


def main(root: Path) -> None:
    files = (path for path in sorted(root.rglob("*.py")) if "__pycache__" not in path.parts)
    print(json.dumps({path.relative_to(root).as_posix(): counts(ast.parse(path.read_bytes())) for path in files}))


if __name__ == "__main__":
    main(Path(sys.argv[1]))

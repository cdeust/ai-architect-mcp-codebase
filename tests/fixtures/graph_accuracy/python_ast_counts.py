#!/usr/bin/env python3
"""What Python's own parser counts in each .py file under a directory, for tests/python_ast_parity.rs.

    python_ast_counts.py ROOT    prints {file: [imports, constants, functions, classes, methods]} as JSON

The definitions are those of the graph: a name brought in by an import statement, an UPPER_SNAKE_CASE name assigned at
the top of the module, a function or a class at the top of the module, a function directly in such a class. A file that
does not parse is an error: a file left out would be one that nothing compares.
"""

from __future__ import annotations

import ast
import json
import sys
from pathlib import Path

FUNCTIONS = (ast.FunctionDef, ast.AsyncFunctionDef)


def is_constant(target: ast.expr) -> bool:
    return isinstance(target, ast.Name) and target.id.isupper() and target.id.replace("_", "").isalnum()


def counts(module: ast.Module) -> list[int]:
    imports = constants = functions = classes = methods = 0
    for node in module.body:
        if isinstance(node, (ast.Import, ast.ImportFrom)):
            imports += len(node.names)
        elif isinstance(node, ast.Assign):
            constants += sum(map(is_constant, node.targets))
        elif isinstance(node, ast.AnnAssign):
            constants += is_constant(node.target)
        elif isinstance(node, FUNCTIONS):
            functions += 1
        elif isinstance(node, ast.ClassDef):
            classes += 1
            methods += sum(isinstance(item, FUNCTIONS) for item in node.body)
    return [imports, constants, functions, classes, methods]


def main(root: Path) -> None:
    files = (path for path in sorted(root.rglob("*.py")) if "__pycache__" not in path.parts)
    print(json.dumps({path.relative_to(root).as_posix(): counts(ast.parse(path.read_bytes())) for path in files}))


if __name__ == "__main__":
    main(Path(sys.argv[1]))

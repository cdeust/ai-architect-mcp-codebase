"""The lists of GitHub's REST API, read whole through `gh`.

Standard library only: the jobs that read them install nothing.
"""

from __future__ import annotations

import json
import subprocess
from collections.abc import Callable, Iterator
from typing import Any

Record = dict[str, Any]
Gh = Callable[[list[str]], bytes]

# source: GitHub REST per_page maximum.
PER_PAGE = 100
# source: an archive of 45 MB takes seconds from a hosted runner; this finds a call that hangs.
CALL_SECONDS = 300


def gh_api(arguments: list[str]) -> bytes:
    return subprocess.run(["gh", "api", *arguments], capture_output=True, check=True, timeout=CALL_SECONDS).stdout


def pages(gh: Gh, path: str, key: str) -> Iterator[Record]:
    """Every record of a GitHub list, however many pages it has."""
    joint = "&" if "?" in path else "?"
    page = 1
    while True:
        rows = json.loads(gh([f"{path}{joint}per_page={PER_PAGE}&page={page}"]))[key]
        yield from rows
        if len(rows) < PER_PAGE:
            return
        page += 1

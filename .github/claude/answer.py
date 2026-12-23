#!/usr/bin/env python3
"""Keep the answer of a Claude session as a file, for the job of the same run that publishes it (ADR-0065).

The job that holds the credential of the model writes nothing, so its answer goes to another job. A job output would
bring it there in one environment variable, and Linux gives a program no variable over 128 KiB (MAX_ARG_STRLEN, 32
pages: include/uapi/linux/binfmts.h): the answer about a large pull request would be lost whole. It goes as an
artifact instead, which the next job takes by the number of the input it answers for.

Reads EXECUTION_FILE, where the action writes every message of the session, and writes the structured output of the
last one to `model-answer/<PART>.json` in RUNNER_TEMP, for the part of the pull request the session answers for
(scripts/ci_review_parts.py); the output `file` says where. An answer that holds the shape of a credential is left
out, with a warning, since an artifact of a public repository is public: the next job then finds no answer, and says
so. What is wrong with the answer is said in fixed text, never with a byte of it.

Taken from cdeust/architect-os .github/claude/answer.py. What differs: the shapes of a credential are those of the
security review's publisher, the one this repository has. Only the standard library: the job installs nothing.
"""

from __future__ import annotations

import json
import os
import runpy
from collections.abc import Iterator
from pathlib import Path
from typing import Any

shared = runpy.run_path(str(Path(__file__).resolve().parent.parent / "claude-security-review" / "publish.py"))


def strings(value: Any) -> Iterator[str]:
    """Every text of an answer, the names of its fields included. Without recursion: an answer has any depth."""
    left = [value]
    while left:
        one = left.pop()
        if isinstance(one, str):
            yield one
        elif isinstance(one, dict):
            left.extend(one)
            left.extend(one.values())
        elif isinstance(one, list):
            left.extend(one)


def holds_a_credential(answer: Any) -> bool:
    return any(shared["CREDENTIAL"].search(shared["visible"](text)) for text in strings(answer))


def main(env: dict[str, str]) -> None:
    messages = json.loads(Path(env["EXECUTION_FILE"]).read_text(encoding="utf-8"))
    given = [message["structured_output"] for message in messages if "structured_output" in message]
    if not given:
        print("::warning title=Claude answer::the session gave no structured output, nothing is handed over")
        return
    if holds_a_credential(given[-1]):
        print("::warning title=Claude answer::withheld: the answer holds the shape of a credential")
        return
    file = Path(env["RUNNER_TEMP"]) / "model-answer" / f"{int(env['PART'])}.json"
    file.parent.mkdir()
    file.write_text(json.dumps(given[-1]), encoding="utf-8")
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"file={file}\n")


if __name__ == "__main__":
    main(dict(os.environ))

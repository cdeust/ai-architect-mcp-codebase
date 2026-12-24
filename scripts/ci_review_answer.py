#!/usr/bin/env python3
"""Keep the answer of a Claude session as a file, for the job of the same run that publishes it (ADR-0065).

The job that holds the credential of the model writes nothing, so its answer goes to another job. A job output would
bring it there in one environment variable, and Linux gives a program no variable over 128 KiB (MAX_ARG_STRLEN, 32
pages: include/uapi/linux/binfmts.h): the answer about a large pull request would be lost whole. It goes as an
artifact instead, which the next job takes by the number of the input it answers for.

Reads EXECUTION_FILE, where the action writes every message of the session, and writes the structured output of the
last one to `model-answer/<PART>-<ATTEMPT>.json` in RUNNER_TEMP, for the part of the pull request the session answers
for (scripts/ci_review_parts.py) and the attempt of the run it answers in; the output `file` says where. An answer that
holds the shape of a credential is left out, with a warning, since an artifact of a public repository is public. What
is wrong with the answer is said in fixed text, never with a byte of it.

A session that ends without an answer hands an empty file over. A session can be started again: with no file of its
own, the answer of the attempt before would stand for it, and an approval that nobody gave this time would be published.

Taken from cdeust/architect-os .github/claude/answer.py. What differs: the shapes of a credential are those of
scripts/ci_review_security.py. Only the standard library: the job installs nothing.
"""

from __future__ import annotations

import json
import os
from collections.abc import Iterator
from pathlib import Path
from typing import Any

from ci_review_security import CREDENTIAL, visible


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
    return any(CREDENTIAL.search(visible(text)) for text in strings(answer))


def main() -> None:
    env = os.environ
    messages = json.loads(Path(env["EXECUTION_FILE"]).read_text(encoding="utf-8"))
    given = [message["structured_output"] for message in messages if "structured_output" in message]
    answer = json.dumps(given[-1]) if given else ""
    if not given:
        print("::warning title=Claude answer::the session gave no structured output, an empty answer is handed over")
    elif holds_a_credential(given[-1]):
        print("::warning title=Claude answer::withheld: the answer holds the shape of a credential")
        answer = ""
    file = Path(env["RUNNER_TEMP"]) / "model-answer" / f"{int(env['PART'])}-{int(env['ATTEMPT'])}.json"
    file.parent.mkdir()
    file.write_text(answer, encoding="utf-8")
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"file={file}\n")


if __name__ == "__main__":
    main()

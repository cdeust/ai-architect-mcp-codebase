#!/usr/bin/env python3
"""Say, in one fixed word, why the Claude session of a job failed.

The trace of the action can hold prompts and tool output, and the log of a public repository is public. It is read here,
on the runner, and three facts alone reach the log: a category, the HTTP status of the refused request, and whether the
session used no tool. Every job that runs a session ends with this one program, and scripts/ci_job_retry.py reads the
category: it runs the job again when the model was what failed (ADR-0061). It reads the last fact too: a session that
may write in the repository is not run again once it used a tool, because it could do its work twice.

Taken from cdeust/architect-os .github/claude/failure.py. Only the standard library, and no module beside it: a job
whose session writes in its checkout keeps this text from before the session (claude.yml).

Source: https://code.claude.com/docs/en/agent-sdk/typescript#sdkassistantmessage and the types of
@anthropic-ai/claude-agent-sdk 0.3.326, sdk.d.ts: the error of an assistant message (l. 3889, its values l. 3972), the
error of an api_retry message (l. 3860-3868), the api_error_status of the result (l. 6383).
"""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any

CATEGORIES = {
    "authentication_failed": "AUTH",
    "oauth_org_not_allowed": "AUTH",
    "cloud_credential_error": "AUTH",
    "account_on_hold": "ACCOUNT",
    "billing_error": "ACCOUNT",
    "verification_required": "ACCOUNT",
    "model_not_found": "MODEL",
    "rate_limit": "RATE_LIMIT",
    "overloaded": "PROVIDER",
    "server_error": "PROVIDER",
    "invalid_request": "REQUEST",
    "max_output_tokens": "OUTPUT",
}


def of_status(status: int) -> str:
    """A request refused before any assistant message leaves only the result and its status: from 13 to 15 December
    2026, every review ended so."""
    named = {429: "RATE_LIMIT", 401: "AUTH", 403: "AUTH", 402: "ACCOUNT", 404: "MODEL"}
    if status in named:
        return named[status]
    if status in (400, 413, 422):
        return "REQUEST"
    return "PROVIDER" if status >= 500 else "UNCLASSIFIED"


def last_result(messages: list[Any]) -> tuple[bool, int | None]:
    """Whether the last result succeeded, and its HTTP status when it holds one."""
    for message in reversed(messages):
        if isinstance(message, dict) and message.get("type") == "result":
            found = message.get("api_error_status")
            # A number of HTTP status: a string is not one, and a boolean, 0 or 1 to Python, falls outside.
            status = found if isinstance(found, int) and 100 <= found <= 599 else None
            return message.get("is_error") is False, status
    return False, None


def last_errors(messages: list[Any]) -> tuple[Any, Any]:
    """The error of the last assistant message, and of the last api_retry after it.

    Only what follows the last answer can explain the end of the run: an api_retry before it was retried and answered,
    and an error is named by the last assistant message alone.
    """
    retried = None
    for message in reversed(messages):
        if not isinstance(message, dict):
            continue
        if message.get("type") == "assistant":
            return message.get("error"), retried
        if retried is None and (message.get("type"), message.get("subtype")) == ("system", "api_retry"):
            retried = message.get("error")
    return None, retried


def classify(messages: Any) -> tuple[str, int | None]:
    if not isinstance(messages, list):
        return "UNAVAILABLE", None
    succeeded, status = last_result(messages)
    answered, retried = last_errors(messages)
    if isinstance(answered, str) and answered in CATEGORIES:
        return CATEGORIES[answered], status
    if status is not None:
        # The status of the final result outranks the retries that preceded it.
        return of_status(status), status
    if not succeeded and isinstance(retried, str) and retried in CATEGORIES:
        return CATEGORIES[retried], status
    return "UNCLASSIFIED", status


def used_no_tool(messages: Any) -> bool:
    """Whether the trace shows a session that used no tool. One without the result that ends it, or that this program
    cannot read, does not."""
    if not isinstance(messages, list) or not all(isinstance(message, dict) for message in messages):
        return False
    if all(message.get("type") != "result" for message in messages):
        return False
    for message in messages:
        if message.get("type") != "assistant":
            continue
        answer = message.get("message")
        blocks = answer.get("content") if isinstance(answer, dict) else None
        # A tool of the session, or one of the API's own: `tool_use`, `server_tool_use`, `mcp_tool_use`.
        if not isinstance(blocks, list) or any(
            not isinstance(block, dict) or str(block.get("type")).endswith("tool_use") for block in blocks
        ):
            return False
    return True


def main() -> None:
    try:
        trace = Path(os.environ["RUNNER_TEMP"]) / "claude-execution-output.json"
        messages = json.loads(trace.read_bytes())
    except (KeyError, OSError, ValueError, RecursionError):
        messages = None
    category, status = classify(messages)
    print(f"::notice title=Claude session failure::{category}")
    if status is not None:
        print(f"::notice title=Claude session status::{status}")
    if used_no_tool(messages):
        print("::notice title=Claude session work::NONE")


if __name__ == "__main__":
    main()

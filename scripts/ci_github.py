"""The GitHub REST client of the scripts that decide a merge (ci_resolver.py, ci_merge_policy.py).

Standard library only: the jobs that run them install nothing. A script here never prints a header or the body of
a refused answer.
"""

from __future__ import annotations

from http.client import HTTPException
import json
import re
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from ci_decisions import decide


# source: one page of the API takes under two seconds (sweep of 23 December 2026); this finds a call that hangs.
CALL_SECONDS = 60


class PostMergeError(Exception):
    """The event cannot authorize a protected merge or a tested commit."""


class Unanswered(PostMergeError):
    """GitHub, or git, did not answer. It says nothing of the pull request, so the run ends in red. The program that
    ends so writes SILENCE, and job-retry.yml runs its job again."""


# What a program writes on its job when it ends for want of an answer. scripts/ci_job_retry.py reads it (ADR-0061).
SILENCE = "::notice title=No answer::GITHUB"


# The statuses that say that the request is at fault, and the two of them that say to send it again later.
# source: RFC 9110, sections 15.5 ("the client seems to have erred") and 15.5.9; RFC 6585, section 4
BLAMES = range(400, 500)
LATER = (408, 429)
# What GitHub writes when it refuses for now: past a limit it answers 403 as well as 429, and 405 to a merge when main
# moved under it.
# source: https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api#exceeding-the-rate-limit;
# https://docs.trunk.io/merge-queue/reference/github-api-failures
FOR_NOW = re.compile(r"rate limit|rate_limit|Base branch was modified", re.IGNORECASE)
# `gh` ends its message with the status of the answer, as in "gh: Not Found (HTTP 404)", and has none without an answer.
STATUS = re.compile(r"\bHTTP (\d{3})\b")
# GraphQL answers its errors with the status 200, and `gh` writes them so. This one is a failure of GitHub.
# source: https://github.com/cli/go-gh, pkg/api/errors.go, GraphQLError; https://github.com/octokit/plugin-retry.js,
# src/wrap-request.ts
GRAPHQL = "GraphQL: "
BROKE = "Something went wrong while executing your query"


def is_silent(status: int | None, message: str, of_graphql: bool = False) -> bool:
    """Whether an answer other than the one asked for says nothing of what was asked. Of a refusal, a wait changes
    nothing: the credential is wrong, the permission is missing, the thing is not there. The message decides nothing
    but that, and no caller prints it."""
    word = decide(
        "job_retry",
        "reply",
        blames_request=status in BLAMES if status is not None else of_graphql and BROKE not in message,
        asks_to_wait=status in LATER or FOR_NOW.search(message) is not None,
    )
    return word == "silent"


def silent(message: str) -> bool:
    """Whether a call of `gh` that failed with this message had no answer about what it asked for."""
    statuses = STATUS.findall(message)
    return is_silent(int(statuses[-1]) if statuses else None, message, GRAPHQL in message)


def told(refused: HTTPError) -> str:
    """What the body of a refused answer says, for is_silent alone."""
    try:
        return str(json.loads(refused.read())["message"])
    except (OSError, HTTPException, ValueError, KeyError, TypeError):
        return ""


class GitHub:
    def __init__(self, token: str):
        if not token:
            raise PostMergeError("GH_TOKEN is required")
        self.token = token

    def request(self, method: str, path: str, body=None):
        request = Request(
            "https://api.github.com" + path,
            data=json.dumps(body).encode("utf-8") if body is not None else None,
            method=method,
            headers={
                "Authorization": "Bearer " + self.token,
                "Accept": "application/vnd.github+json",
                "Content-Type": "application/json",
            },
        )
        try:
            with urlopen(request, timeout=CALL_SECONDS) as response:
                return json.load(response)
        except HTTPError as exc:
            # Never print headers or the untrusted response body.
            kind = Unanswered if is_silent(exc.code, told(exc)) else PostMergeError
            raise kind(f"GitHub {method} {path}: HTTP {exc.code}") from exc
        except (OSError, HTTPException, ValueError) as exc:
            raise Unanswered(f"GitHub {method} {path}: unreadable response") from exc

    def records(self, path: str, key: str | None = None):
        # Pagination only, not retries or polling. REST per_page maximum is 100.
        # https://docs.github.com/en/rest/using-the-rest-api/using-pagination-in-the-rest-api
        page = 1
        while True:
            separator = "&" if "?" in path else "?"
            data = self.request("GET", f"{path}{separator}per_page=100&page={page}")
            rows = data.get(key) if key and isinstance(data, dict) else data
            if not isinstance(rows, list):
                raise PostMergeError("GitHub returned an invalid record list")
            yield from rows
            if len(rows) < 100:
                return
            page += 1


def require(condition, message):
    if not condition:
        raise PostMergeError(message)


def full_sha(value):
    require(
        isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value),
        "GitHub did not return a full commit SHA",
    )
    return value

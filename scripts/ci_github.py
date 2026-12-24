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


# source: one page of the API takes under two seconds (sweep of 23 December 2026); this finds a call that hangs.
CALL_SECONDS = 60


class PostMergeError(Exception):
    """The event cannot authorize a protected merge or a tested commit."""


class Unanswered(PostMergeError):
    """GitHub, or git, did not answer. It says nothing of the pull request, so the run ends in red. The program that
    ends so writes SILENCE, and job-retry.yml runs its job again."""


# What a program writes on its job when it ends for want of an answer. scripts/ci_job_retry.py reads it (ADR-0061).
SILENCE = "::notice title=No answer::GITHUB"


# What GitHub answers of a thing that is not there, or that no name of this form can be; it knows no more after a wait.
# source: https://docs.github.com/en/rest/commits/commits#get-a-commit, "HTTP response status codes": the others there
# are 200, 500 and 503; .../rest/using-the-rest-api/rate-limits-for-the-rest-api: 403 and 429
SAID = (404, 409, 422)
# `gh` ends its message with the status of the answer, as in "gh: Not Found (HTTP 404)", and has none without an answer.
STATUS = re.compile(r"\bHTTP (\d{3})\b")


def silent(message: str) -> bool:
    """Whether a call of `gh` that failed with this message had no answer about what it asked for."""
    statuses = STATUS.findall(message)
    return not statuses or int(statuses[-1]) not in SAID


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
            kind = PostMergeError if exc.code in SAID else Unanswered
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

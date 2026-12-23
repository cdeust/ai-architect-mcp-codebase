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


class GitHub:
    def __init__(self, token: str):
        if not token:
            raise PostMergeError("GH_TOKEN is required")
        self.token = token

    def _read(self, method: str, path: str, body=None, accept="application/vnd.github+json"):
        request = Request(
            "https://api.github.com" + path,
            data=json.dumps(body).encode("utf-8") if body is not None else None,
            method=method,
            headers={
                "Authorization": "Bearer " + self.token,
                "Accept": accept,
                "Content-Type": "application/json",
            },
        )
        try:
            with urlopen(request, timeout=CALL_SECONDS) as response:
                return response.read()
        except HTTPError as exc:
            # Never print headers or the untrusted response body.
            raise PostMergeError(f"GitHub {method} {path}: HTTP {exc.code}") from exc
        except (OSError, HTTPException) as exc:
            raise PostMergeError(f"GitHub {method} {path}: unreadable response") from exc

    def request(self, method: str, path: str, body=None):
        try:
            return json.loads(self._read(method, path, body))
        except ValueError as exc:
            raise PostMergeError(f"GitHub {method} {path}: unreadable response") from exc

    def diff(self, path: str) -> str:
        """A pull request as GitHub presents its diff, whole, or a failure (HTTP 406 above GitHub's own limits).

        source: https://docs.github.com/en/rest/pulls/pulls#get-a-pull-request (media type `diff`)
        """
        return self._read("GET", path, accept="application/vnd.github.diff").decode("utf-8", "replace")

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

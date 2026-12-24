"""The GitHub REST client of the scripts that decide a merge (ci_resolver.py, ci_merge_policy.py), and the words by
which every script tells a refusal from a silence.

Standard library only: the jobs that run them install nothing. A script here never prints a header or the body of
a refused answer.
"""

from __future__ import annotations

from http.client import HTTPException
import json
import re
from typing import Any
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from ci_decisions import decide


# source: one page of the API takes under two seconds (sweep of 23 December 2026); this finds a call that hangs.
CALL_SECONDS = 60


class PostMergeError(Exception):
    """The event cannot authorize a protected merge or a tested commit."""


class Refused(PostMergeError):
    """GitHub answered no, with this status."""

    def __init__(self, message: str, status: int) -> None:
        super().__init__(message)
        self.status = status


class Unanswered(PostMergeError):
    """GitHub, or git, did not answer, or GitHub refused for now, with this status. It says nothing of the pull request,
    so the run ends in red. The program that ends so writes SILENCE, and job-retry.yml runs its job again."""

    def __init__(self, message: str, status: int | None = None) -> None:
        super().__init__(message)
        self.status = status


# What a program writes on its job when it ends for want of an answer. scripts/ci_job_retry.py reads it (ADR-0061).
SILENCE = "::notice title=No answer::GITHUB"


# The statuses that say that the request is at fault, and the two of them that say to send it again later.
# source: RFC 9110, sections 15.5 ("the client seems to have erred") and 15.5.9; RFC 6585, section 4
BLAMES = range(400, 500)
LATER = (408, 429)
# What GitHub writes when it refuses for now: past a limit it answers 403 as well as 429, or says that comments come too
# quickly. To a merge it answers 405 when main moved under it, or while checks that main requires have not ended, one by
# its name and several by their number; if one of them failed it says that too, and no wait changes it. It answers 409
# when the head is not the one that was sent, and also for a while after a push of that very head. While it works on a
# request that got no answer, it says to the next one that a merge is in progress (405).
# source: https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api#exceeding-the-rate-limit;
# https://docs.trunk.io/merge-queue/reference/github-api-failures; https://github.com/renovatebot/renovate,
# lib/modules/platform/github/index.ts, `Required status check ".+" is expected`; the messages of GitHub quoted in
# nextcloud/circles#3241, spacedentist/spr#154, BernydotJar/LUMA#104 ("5 expected and 1 failing"),
# mpaulosky/Auth0-Management#233 and elastic/oblt-aw#2367 (409), Ovis-Gestao-de-Ovinos/ovis-site#51 (502, then 405)
IN_PROGRESS = "Merge already in progress"
FOR_NOW = re.compile(
    r"rate limit|rate_limit|submitted too quickly|(?:Base|Head) branch was modified"
    rf"|{IN_PROGRESS}"
    r"|Required status checks? (?!(?s:.)*\bfailing\b).*\b(?:expected|pending)\b",
    re.IGNORECASE,
)
# `gh` ends its message with the status of the answer, as in "gh: Not Found (HTTP 404)". Before a message of GitHub that
# it gives without a status it writes one of these two words, and none before a failure of the network.
# source: https://github.com/cli/cli, pkg/cmd/api/api.go, parseErrorResponse; https://github.com/cli/go-gh,
# pkg/api/errors.go, GraphQLError
STATUS = re.compile(r"\bHTTP (\d{3})\b")
SAID = re.compile(r"^gh: |\bGraphQL: ", re.MULTILINE)
# The error of GraphQL that is a failure of GitHub.
# source: https://github.com/octokit/plugin-retry.js, src/wrap-request.ts
BROKE = "Something went wrong while executing your query"
# What a tool that asked a service for something writes when none answered it, and not when it was refused: the network
# failed, the status is 5xx or 429, or the tool gave up after its last attempt. The image of an action has one message
# for both, so one that is not there is asked for again too, until GitHub's own end.
# source: the annotations of the seven jobs that were lost so from 24 November to 24 December 2026, 138688353540 of this
# repository, 138678334331 and 155583601185 of cdeust/ai-architect-mcp-spec, 149208933733, 155416347138 and 155424470322
# of cdeust/architect-os, and the machine of ci_job_retry.py. The rest is what the tools wrote when they were run on
# 24 December 2026 against a server that failed so: git 2.43 with curl 8.5, and actions/checkout, download-artifact,
# upload-artifact and attest at the commits that the workflows name; https://github.com/curl/curl, lib/vtls/gtls.c;
# https://nodejs.org/api/errors.html#common-system-errors; https://github.com/actions/runner,
# src/Runner.Worker/ActionManager.cs; ourostack/desk#688 and UOR-Foundation/prismpm#500 for the store of the artifacts.
NO_SERVICE = re.compile(
    r"Failed to connect|Could(?:n't connect| not resolve host)|Connection (?:reset|refused|died)|timed out"
    # The server went silent past the limit that ci_git.py sets, and actions/checkout.
    r"|Operation too slow"
    r"|Request timeout|early EOF|hung up unexpectedly|Empty reply from server|was not closed cleanly"
    r"|SSL_ERROR_SYSCALL|GnuTLS recv error|gnutls_handshake\(\) failed|Failure when receiving data from the peer"
    r"|\b(?:ECONN(?:RESET|REFUSED|ABORTED)|ETIMEDOUT|ENOTFOUND|EAI_AGAIN|EPIPE)\b"
    r"|(?:returned error|response|status|request|HTTP):? \(?(?:429|5\d\d)\b"
    # One attempt is that of an archive that is not there.
    r"|after (?:[2-9]|\d{2,}) (?:attempts|retries)"
    r"|Upload progress stalled|The server is busy|Ingress is over the account limit"
    r"|Operation could not be completed within the specified time"
    # Alone, or with the status of the service that signs: it writes a refusal so too, "- (400) Bad Request".
    r"|error (?:retrieving identity token|creating (?:signing certificate|tlog entry|timestamp))"
    r"(?=\s*(?:\n|$| - \((?:429|5\d\d)\)))"
    r"|Docker pull failed|Failed to resolve action download info|Can't use 'tar -xzf' extract archive file"
)


def no_service(text: str) -> bool:
    """Whether this text of a tool says that no service answered it."""
    return NO_SERVICE.search(text) is not None


def is_silent(status: int | None, message: str, said: bool = False) -> bool:
    """Whether an answer other than the one asked for says nothing of what was asked. Of a refusal, a wait changes
    nothing: the credential is wrong, the permission is missing, the thing is not there. `said`: GitHub gave the message
    without a status. The message decides nothing but that, and no caller prints it."""
    word = decide(
        "job_retry",
        "reply",
        blames_request=status in BLAMES if status is not None else said and BROKE not in message,
        asks_to_wait=status in LATER or FOR_NOW.search(message) is not None,
    )
    return word == "silent"


def silent(message: str) -> bool:
    """Whether a call of `gh` that failed with this message had no answer about what it asked for."""
    statuses = STATUS.findall(message)
    return is_silent(int(statuses[-1]) if statuses else None, message, SAID.search(message) is not None)


def data_of(answer: Any, what: str) -> Any:
    """The data of an answer of GraphQL, None if it has none. It gives its errors with the status 200, and can give a
    part of the data beside them: what is missing could be what was looked for, so nothing is read of such an answer.
    source: https://spec.graphql.org/October2021/#sec-Errors, "partial data" """
    errors, data = answer.get("errors"), answer.get("data")
    if not errors:
        return data
    messages = [str(error.get("message")) for error in errors]
    kind = Unanswered if any(is_silent(None, one, said=True) for one in messages) else PostMergeError
    raise kind(f"GitHub returned {'a part of' if data else 'no'} {what}")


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
            said, why = f"GitHub {method} {path}: HTTP {exc.code}", told(exc)
            # A status says that GitHub answered, and what it still works on it did not.
            status = None if IN_PROGRESS in why else exc.code
            raise (Unanswered if is_silent(exc.code, why) else Refused)(said, status) from exc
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


def runs_of(repository: str, workflow: str, head: str) -> str:
    """Where GitHub lists the runs of a workflow that the pull requests with this head started."""
    return f"/repos/{repository}/actions/workflows/{workflow}/runs?head_sha={head}&event=pull_request"


class AfterItsEnd:
    """GitHub, asked after the event that says that a run ended, at one of its attempts.

    For a while it can still give that run as it was before: an attempt that goes on, or an earlier one. So it can give
    its jobs, also when it gives the run as it ended, and a list, `listed`, where that run is not yet. Such an answer is
    older than the event, so it is none. To wait for the end that it promises would be to wait for the event that is
    here already."""

    def __init__(self, api, path: str, attempt: int, listed: str = ""):
        self._api, self._path, self._attempt, self._listed = api, path, attempt, listed

    def __getattr__(self, name):
        return getattr(self._api, name)

    def request(self, method, path, body=None):
        answer = self._api.request(method, path, body)
        if path == self._path and (answer["run_attempt"], answer["status"] == "completed") < (self._attempt, True):
            raise Unanswered(f"GitHub {method} {path}: the run as it was before it ended")
        return answer

    def records(self, path, key=None):
        rows = self._api.records(path, key)
        if path == self._listed:
            rows = list(rows)
            is_older = not any(self._path.endswith(f"/{run['id']}") for run in rows)
        elif path == f"{self._path}/jobs?filter=all":
            rows = list(rows)
            ends = [job["conclusion"] for job in rows if job["run_attempt"] == self._attempt]
            is_older = not ends or None in ends
        else:
            return rows
        if is_older:
            raise Unanswered(f"GitHub GET {path}: as it was before the run ended")
        return rows


def require(condition, message):
    if not condition:
        raise PostMergeError(message)


def full_sha(value):
    require(
        isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value),
        "GitHub did not return a full commit SHA",
    )
    return value

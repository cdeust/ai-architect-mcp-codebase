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
# sources, read or measured on 24 December 2026:
# - the annotations of the seven jobs that were lost so from 24 November to 24 December 2026, 138688353540 of this
#   repository, 138678334331 and 155583601185 of cdeust/ai-architect-mcp-spec, 149208933733, 155416347138 and
#   155424470322 of cdeust/architect-os, and the machine of ci_job_retry.py;
# - what these tools wrote against a server on the same machine that refused the connection, closed or reset it before
#   its answer, cut its answer, went silent, or answered 503, 429, 404 and 403: git 2.43.0 by ssh, by http, and by https
#   with OpenSSL and with GnuTLS, curl 8.5, cargo and rustup of Rust 1.97, npm 10.9, pip, apt 2.8, gh 2.89, and
#   actions/checkout, download-artifact, upload-artifact and attest at the commits that the workflows name;
# - for what was not measured, the messages in https://github.com/curl/curl, lib/connect.c, lib/strerror.c, lib/http2.c
#   and lib/vtls/gtls.c; https://github.com/Debian/apt, methods/connect.cc; strerror(3) and gai_strerror(3);
#   https://nodejs.org/api/errors.html#common-system-errors; https://github.com/golang/go, src/net/net.go and
#   src/net/http/transport.go; https://github.com/cli/cli, internal/ghcmd/cmd.go, printError;
#   https://github.com/actions/toolkit, packages/artifact/src/internal/shared/errors.ts, NetworkError;
#   https://github.com/actions/runner, src/Runner.Worker/ActionManager.cs, and .NET's "Response status code does not
#   indicate success: 503";
#   ourostack/desk#688 and UOR-Foundation/prismpm#500 for the store of the artifacts;
# - what GitHub writes to a git push that it received whole and could not record: descope/pulumi-descope#311 and
#   coc-plugin/coc-vscode-loader#319.
NO_SERVICE = re.compile(
    r"Failed to connect|Could(?:n't| not) connect to|Could not resolve (?:host|proxy|')|Unable to connect to \S+:"
    r"|[Cc]onnection (?:reset|refused|closed|died|timeout)|Connection failed \[IP: |timed out"
    r"|Temporary failure (?:resolving|in name resolution)|failed to lookup address information"
    r"|[Nn]etwork is unreachable|[Nn]o route to host|[Bb]roken pipe|socket hang up|network timeout at: "
    # gh, which is written in Go.
    r"|error connecting to |TLS handshake timeout|i/o timeout|\": (?:unexpected )?EOF\b"
    # The server went silent past the limit that ci_git.py sets, or cargo, and actions/checkout.
    r"|Operation too slow|transfer too slow"
    r"|Request timeout|early EOF|hung up unexpectedly|Empty reply from server|was not closed cleanly"
    r"|transfer closed|Transferred a partial file|end of file before message length reached"
    r"|SSL_ERROR_SYSCALL|unexpected eof while reading|non-properly terminated|GnuTLS recv error"
    r"|gnutls_handshake\(\) failed|Failure when receiving data from the peer"
    r"|\b(?:ECONN(?:RESET|REFUSED|ABORTED)|ETIMEDOUT|E(?:HOST|NET)UNREACH|ENOTFOUND|EAI_AGAIN|EPIPE)\b"
    r"|(?:response|status|request|blob storage|success):? \(?(?:429|5\d\d)\b"
    # apt, which gives its status alone, before the address that it asked.
    r"|\b(?:429|5\d\d)  .*\[IP: "
    r"|remote: (?:Internal Server Error|fatal error in commit_refs)"
    # One attempt is that of an archive that is not there.
    r"|after (?:[2-9]|\d{2,}) (?:attempts|retries)"
    r"|Upload progress stalled|The server is busy|Ingress is over the account limit"
    r"|Operation could not be completed within the specified time"
    # Alone, or with the status of the service that signs: it writes a refusal so too, "- (400) Bad Request".
    r"|error (?:retrieving identity token|creating (?:signing certificate|tlog entry|timestamp))"
    r"(?=\s*(?:\n|$| - \((?:429|5\d\d)\)))"
    r"|Docker pull failed|Failed to resolve action download info|Can't use 'tar -xzf' extract archive file"
)
# How curl and git, cargo, rustup and npm give the status of an answer that they did not want.
# source: the measures above; https://github.com/npm/cli, lib/utils/error-message.js
STATUS_OF_A_TOOL = re.compile(
    r"(?:\bHTTP |returned error: |tunnel failed, response |, got |status code: |^npm error (?:code E)?)([45]\d\d)\b",
    re.MULTILINE,
)
# What a tool writes when it looked at who answered, or at what came, and refused it. That is no silence, whatever the
# tool says of the network beside it: a person has to see it, and nothing asks for the same thing again.
# source: curl, git, ssh, cargo, rustup, npm, pip, apt and gh against a server with a certificate that nobody signed,
# and with a file that was not the one of its digest, 24 December 2026
DISTRUST = re.compile(
    r"certificate (?:problem|verif)|CERTIFICATE_VERIFY_FAILED|peer certificate|x509: |Host key verification failed"
    r"|checksum|EINTEGRITY|Hash Sum mismatch|is not signed"
)


def no_service(text: str) -> bool:
    """Whether this text of a tool other than `gh api` says that no service answered it. The last status in it decides
    before its words: a tool that asks more than once writes how each time ended."""
    statuses = STATUS_OF_A_TOOL.findall(text)
    return is_silent(int(statuses[-1]) if statuses else None, text, NO_SERVICE.search(text) is None)


def is_silent(status: int | None, message: str, said: bool = False) -> bool:
    """Whether an answer other than the one asked for says nothing of what was asked. Of a refusal, a wait changes
    nothing: the credential is wrong, the permission is missing, the thing is not there. `said`: there is no status, and
    the message is that of an answer. The message decides nothing but that, and no caller prints it."""
    distrusted = DISTRUST.search(message) is not None
    word = decide(
        "job_retry",
        "reply",
        blames_request=distrusted or (status in BLAMES if status is not None else said and BROKE not in message),
        asks_to_wait=not distrusted and (status in LATER or FOR_NOW.search(message) is not None),
    )
    return word == "silent"


def silent(message: str) -> bool:
    """Whether a call of `gh api` that failed with this message had no answer about what it asked for."""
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
            kind = Unanswered if is_silent(None, str(exc)) else PostMergeError
            raise kind(f"GitHub {method} {path}: unreadable response") from exc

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

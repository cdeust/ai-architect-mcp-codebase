"""What counts for a service that did not answer is evidence that it did not (scripts/ci_github.py, ADR-0061, point 8).

An action, a runner or a tool often ends with one text whatever became of what it asked: "Failed to resolve action
download info" stands for a service that is down, and for an action that is not there or may not be had. Each word is
here with the silence that starts a job again, and beside it the refusal that is written in the same words and starts
nothing."""

import sys
import unittest
from datetime import datetime
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(SCRIPTS), str(SCRIPTS / "tests")]
import ci_github  # noqa: E402
import ci_job_retry as RETRY  # noqa: E402, N812
from job_logs import Played, note  # noqa: E402
from test_ci_job_log import REPO, GitHub  # noqa: E402
from test_ci_job_retry import ALONE, of_the_runs  # noqa: E402

ARCHIVE = "https://codeload.github.com/o/r/tar.gz/5"
RESOLVE = "Failed to resolve action download info."
IMAGE = "ghcr.io/ossf/scorecard-action:v2.6.0"
MANIFEST = "https://ghcr.io/v2/ossf/scorecard-action/manifests/"
SET_UP = ("Set up job", "success", 1)


def unresolved(*reasons):
    """How the runner asks what an action is, three times: why each attempt failed, and the text that ends them all.
    source: https://github.com/actions/runner, src/Runner.Worker/ActionManager.cs, lines 119 to 126 and 1055 to 1110"""
    *before, last = reasons
    tries = [
        one for why in before for one in (f"{RESOLVE.rstrip('.')}. Error: {why}", "Retrying in 12.408 seconds", 12)
    ]
    return ("Set up job", "failure", "Prepare all required actions", *tries, note(last), note(RESOLVE))


def not_downloaded(*reasons, ends=None):
    """How it takes the archive of an action. source: the same file, lines 127 to 133 and 1655 to 1775"""
    *before, last = reasons
    tries = [
        one
        for why in before
        for one in (
            note(f"Failed to download action '{ARCHIVE}'. Error: {why} ", "warning"),
            note("Back off 12.408 seconds before retry.", "warning"),
            12,
        )
    ]
    ended = ends or f"Failed to download archive '{ARCHIVE}' after {len(reasons)} attempts."
    return ("Set up job", "failure", *tries, note(last), note(ended))


def not_unpacked(tar):
    """source: the same file, lines 1330 to 1357, and GNU tar 1.35 with an archive that was cut and a page of HTML"""
    says = " ".join(f"STDERR: {line}" for line in tar)
    return (
        "Set up job",
        "failure",
        note(
            f"Can't use 'tar -xzf' extract archive file: /home/runner/work/_actions/_temp_9/9.tar.gz (SHA256 'e3b0',"
            f" size '99' bytes, tar outputs '{says}'). Action being checked out: o/r@v1. return code: 2."
        ),
    )


def not_pulled(*reasons, image=IMAGE):
    """How it pulls the image of an action: only the log has what docker says.
    source: the same file, lines 928 to 963, and the jobs 138688353540 and 138678334331"""
    did = []
    for number, why in enumerate(reasons):
        did += [f"##[command]/usr/bin/docker pull {image}", *why]
        if number + 1 < len(reasons):
            did += [note("Docker pull failed with exit code 1, back off 6.508 seconds before retry.", "warning"), 6]
    return f"Pull {image}", "failure", *did, "##[endgroup]", note("Docker pull failed with exit code 1")


# source: docker 29.10.1 with the store of containerd, as on the machines of GitHub, against a registry on the same
# machine that answered so, 25 December 2026
RESOLVED = "v2.6.0: Pulling from ossf/scorecard-action"
UNRESOLVED = f'Error response from daemon: unknown: failed to resolve reference "{IMAGE}": '
DOCKER_DOWN = f"{UNRESOLVED}unexpected status from HEAD request to {MANIFEST}v2.6.0: 503 Service Unavailable"
# The registry gave the index of the image and not the image that it names for this machine, so its two answers do not
# agree. It said so to the two jobs on 24 November 2026, and gave that image a day before and a month after.
NO_CONTENT = (
    f"failed to copy: httpReadSeeker: failed open: content at {MANIFEST}sha256:7a62770a1e88f3bcaed20cbf9a57206c6531eb77"
    "653e415ca3c3c6e8d140877b not found: not found"
)


class AStepThatTakesAnAction(unittest.TestCase):
    """The steps that GitHub adds before those of a job: what they ask for is named by the change."""

    def started(self, *steps):
        github = GitHub(Played(*steps))
        told = of_the_runs(RETRY.sweep(github, REPO, datetime.fromisoformat("2026-12-20T01:00:09+00:00"), ALONE))
        self.assertEqual({done for done, _ in told} - {True}, set())
        return bool(github.started)

    def test_what_an_action_is_was_not_said(self):
        """The runner writes the reason beside it, which is the text of the status alone."""
        for why, starts in (
            ("Service Unavailable", True),
            ("Bad Gateway", True),
            ("Gateway Timeout", True),
            ("Internal Server Error", True),
            ("Too Many Requests (GitHub has reached an internal rate limit, please try again later)", True),
            ("The request was canceled due to the configured HttpClient.Timeout of 100 seconds elapsing.", True),
            ("Resource temporarily unavailable (launch.actions.githubusercontent.com:443)", True),
            ("Connection refused (launch.actions.githubusercontent.com:443)", True),
            # The action, or its version, is not there, or is not public, or a policy refuses it.
            ("Not Found", False),
            ("Forbidden", False),
            ("Unauthorized", False),
            ("Bad Request", False),
            ("The SSL connection could not be established, see inner exception.", False),
            (RESOLVE, False),
        ):
            with self.subTest(why):
                self.assertIs(self.started(unresolved(why, why, why)), starts)
                # How it ended decides, and not an attempt before it.
                self.assertIs(self.started(unresolved("Service Unavailable", "Not Found", why)), starts)

    def test_an_action_that_the_service_refuses_by_name_is_a_refusal(self):
        for says in (
            "Unable to resolve action `actions/checkout@v99`, unable to find version `v99`",
            "Unable to resolve action o/private, not found",
            "The action o/r@v1 is not allowed in o/r because all actions must be pinned to a full-length commit SHA.",
        ):
            with self.subTest(says):
                self.assertFalse(self.started(("Set up job", "failure", note(says))))

    def test_an_action_was_not_downloaded(self):
        def status(number, words):
            return f"Response status code does not indicate success: {number} ({words})."

        down = status(503, "Service Unavailable")
        for why, starts in (
            (down, True),
            (status(429, "Too Many Requests"), True),
            ("An error occurred while sending the request.", True),
            ("Error while copying content to a stream.", True),
            ("The response ended prematurely, with at least 1024 additional bytes expected. (ResponseEnded)", True),
            ("Name or service not known (codeload.github.com:443)", True),
            (f"Action '{ARCHIVE}' download has timed out. Error: The operation was canceled. 1F40:3E8", True),
            # It asks three times whatever the status is, but for 403 and 404.
            (status(401, "Unauthorized"), False),
            (status(410, "Gone"), False),
            (status(422, "Unprocessable Entity"), False),
        ):
            with self.subTest(why):
                self.assertIs(self.started(not_downloaded(down, down, why)), starts)
        gone = f"An action could not be found at the URI '{ARCHIVE}' (1F40:3E8)"
        self.assertFalse(self.started(not_downloaded(gone)))
        # The second attempt was answered, and the runner counts it.
        self.assertFalse(self.started(not_downloaded(down, gone)))
        self.assertFalse(self.started(("Set up job", "failure", note(f"Access denied to '{ARCHIVE}' (1F40:3E8)"))))

    def test_an_archive_was_not_unpacked(self):
        ends = "tar: Error is not recoverable: exiting now"
        cut = ("gzip: stdin: unexpected end of file", "tar: Unexpected EOF in archive", ends)
        for tar, starts in (
            (cut, True),
            ((cut[0], ends), True),
            ((cut[1], ends), True),
            (("tar: Error opening archive: truncated gzip input",), True),
            # Another thing than an archive came, or the machine has no room for it.
            (("gzip: stdin: not in gzip format", "tar: Child returned status 1", ends), False),
            (("tar: x/y: Cannot write: No space left on device", ends), False),
        ):
            with self.subTest(tar):
                self.assertIs(self.started(not_unpacked(tar)), starts)
        # The same words of a shell, whose script ends too early.
        self.assertFalse(ci_github.no_service("run.sh: line 9: syntax error: unexpected end of file"))

    def test_an_image_was_not_pulled(self):
        head = f'failed to do request: Head "{MANIFEST}v2.6.0": '
        for docker, starts in (
            ((DOCKER_DOWN,), True),
            ((DOCKER_DOWN.replace("503 Service Unavailable", "429 Too Many Requests"),), True),
            ((f"{UNRESOLVED}{head}net/http: timeout awaiting response headers",), True),
            ((f"{UNRESOLVED}{head}dial tcp 140.82.121.34:443: connect: connection refused",), True),
            ((f"{UNRESOLVED}{head}dial tcp: lookup ghcr.io on 127.0.0.53:53: server misbehaving",), True),
            ((RESOLVED, "error from registry: You have reached your unauthenticated pull rate limit."), True),
            ((RESOLVED, NO_CONTENT), True),
            # The image is not there, or is not public.
            ((DOCKER_DOWN.replace("503 Service Unavailable", "401 Unauthorized"),), False),
            ((f"{UNRESOLVED}{IMAGE}: not found",), False),
            (("Error response from daemon: error from registry: denied", "denied"), False),
            (("Error response from daemon: manifest unknown",), False),
            ((), False),
        ):
            with self.subTest(docker):
                self.assertIs(self.started(SET_UP, not_pulled(docker, docker, docker)), starts)
                # The last attempt decides, and what docker said before it does not.
                self.assertIs(self.started(SET_UP, not_pulled((DOCKER_DOWN,), (NO_CONTENT,), docker)), starts)
        self.assertTrue(self.started(SET_UP, not_pulled((f"{IMAGE}: not found",), (DOCKER_DOWN,))))

    def test_the_name_of_an_image_is_no_word_on_the_registry(self):
        """The change wrote it, and the runner has it in its command."""
        for named in ("ghcr.io/o/status:503", "ghcr.io/o/r:ECONNRESET"):
            for docker, starts in (((), False), (("denied",), False), ((DOCKER_DOWN,), True)):
                with self.subTest(named, docker=docker):
                    self.assertIs(self.started(SET_UP, not_pulled(docker, docker, docker, image=named)), starts)

    def test_what_a_step_without_an_image_writes_in_its_log_alone_is_not_read(self):
        """Its annotations say how it ended. Any line of a program can be in the log beside them."""
        fails = ("Run actions/upload-artifact@v7", "failure", DOCKER_DOWN, note("Docker pull failed with exit code 1"))
        self.assertFalse(self.started(SET_UP, (*fails[:2], 9, *fails[2:])))


# Every other word that a refusal has too: what a silence reads like, and that refusal.
# source: the files and the measures that scripts/ci_github.py names beside NO_SERVICE
PAIRS = {
    "an artifact that was asked for five times": (
        "Unable to download artifact(s): Failed to ListArtifacts: Failed to make request after 5 attempts: Failed"
        " request: (503) Service Unavailable",
        # The status of the store is written nowhere: 403 and 404 read so as well.
        "Unable to download artifact(s): Artifact download failed after 5 retries.",
    ),
    "a request that an artifact made five times": (
        "Failed to CreateArtifact: Failed to make request after 5 attempts: Request timeout: /twirp/github.actions",
        "Failed to CreateArtifact: Failed to make request after 5 attempts: Unexpected token '<', \"<html>\" is not"
        " valid JSON",
    ),
    "a certificate to sign with": (
        "InternalError: error creating signing certificate - (503) Service Unavailable",
        "InternalError: error creating signing certificate - (403) Forbidden",
    ),
    "a service that signs and did not answer": (
        "InternalError: error creating tlog entry",
        "InternalError: error creating tlog entry - (400) Bad Request",
    ),
    "a name that curl did not find": (
        "curl: (6) Could not resolve host: github.com",
        "curl: (6) Could not resolve host: gihtub.com",
    ),
    "a name that ssh did not find": (
        "ssh: Could not resolve hostname github.com: Name or service not known",
        "ssh: Could not resolve hostname github.co: Name or service not known",
    ),
    "a name that node did not find": (
        "npm error network request to https://registry.npmjs.org/a failed, reason: getaddrinfo ENOTFOUND"
        " registry.npmjs.org",
        "npm error network request to https://registry.npmjs.com.org/a failed, reason: getaddrinfo ENOTFOUND"
        " registry.npmjs.com.org",
    ),
    "a name that apt did not find": (
        "W: Failed to fetch http://azure.archive.ubuntu.com/ubuntu/a  Could not resolve 'azure.archive.ubuntu.com'",
        "W: Failed to fetch http://archive.ubuntu.com.invalid/a  Could not resolve 'archive.ubuntu.com.invalid'",
    ),
    "a name that Bazel did not find": ("Unknown host: bcr.bazel.build", "Unknown host: bcr.bazel.example"),
    "a name that an action of GitHub did not find": (
        "Unable to make request: ENOTFOUND\nIf you are using self-hosted runners, please make sure your runner",
        "Unable to make request: E404",
    ),
    "a name that gh did not find": ("error connecting to api.github.com", "error connecting to github.example.com"),
    "a name that .NET did not find": (
        "Name or service not known (ghcr.io:443)",
        "Name or service not known (registry.example:443)",
    ),
    "a proxy that has no address": (
        "curl: (7) Failed to connect to 127.0.0.1 port 1 after 0 ms: Couldn't connect to server",
        "curl: (5) Could not resolve proxy: proxy.example",
    ),
    "a handshake by GnuTLS": (
        "gnutls_handshake() failed: Error in the pull function.",
        "gnutls_handshake() failed: A TLS fatal alert has been received.",
    ),
    "a request that GnuTLS sends": (
        "gnutls_handshake() failed: Error in the push function.",
        "gnutls_handshake() failed: The server name sent was not recognized",
    ),
    "an answer by GnuTLS": (
        "GnuTLS recv error (-54): Error in the pull function.",
        "GnuTLS recv error (-12): A TLS fatal alert has been received.",
    ),
    "a connection that OpenSSL reads": (
        "curl: (56) OpenSSL SSL_read: OpenSSL/3.5.10: error:0A000126:SSL routines::unexpected eof while reading",
        "curl: (56) OpenSSL SSL_read: OpenSSL/3.5.10: error:0A000419:SSL routines::tlsv1 alert access denied",
    ),
    "a connection whose other end gives up": (
        "curl: (56) OpenSSL SSL_read: OpenSSL/3.5.10: error:0A000438:SSL routines::tlsv1 alert internal error",
        "curl: (56) OpenSSL SSL_read: OpenSSL/3.5.10: error:0A00042E:SSL routines::ssl/tls alert protocol version",
    ),
    "a pipe that is closed": (
        'Post "https://uploads.github.com/a": write tcp 10.1.0.4:5000->140.82.121.6:443: write: broken pipe',
        "write /dev/stdout: broken pipe",
    ),
    "a stream of HTTP/2": (
        "HTTP/2 stream 1 was not closed cleanly: REFUSED_STREAM (err 7)",
        "HTTP/2 stream 1 was not closed cleanly: HTTP_1_1_REQUIRED (err 13)",
    ),
    "a stream of HTTP/2 whose ciphers are looked at": (
        "HTTP/2 stream 1 was not closed cleanly: ENHANCE_YOUR_CALM (err 11)",
        "HTTP/2 stream 1 was not closed cleanly: INADEQUATE_SECURITY (err 12)",
    ),
    "a stream of HTTP/2 that rustup reads": (
        "http2 error: stream error received: refused stream before processing any application logic",
        "http2 error: stream error received: endpoint requires HTTP/1.1",
    ),
    "a connection of HTTP/2 that rustup reads": (
        "http2 error: connection error received: detected excessive load generating behavior",
        "http2 error: connection error received: security properties do not meet minimum requirements",
    ),
    "a session of ssh": (
        "Received disconnect from 140.82.121.4 port 22:12: Too many connections",
        "Received disconnect from 140.82.121.4 port 22:11: This key was revoked\nfatal: the remote end hung up"
        " unexpectedly",
    ),
    "what a service of git sends": (
        "fatal: expected 'packfile'",
        "fatal: expected 'packfile', received 'ERR access denied'",
    ),
    "a program that writes to a socket": (
        "read ECONNRESET",
        # Node has the same text for the input of a program that ended.
        "write EPIPE",
    ),
    "a status of the service": (
        "curl: (22) The requested URL returned error: 500",
        # It has not the method that it was asked with, which is of no other day.
        "curl: (22) The requested URL returned error: 501",
    ),
    "a status that an artifact reads": (
        "Failed to CreateArtifact: Unexpected HTTP response: 504",
        "Failed to CreateArtifact: Unexpected HTTP response: 505",
    ),
    "a status that apt reads": (
        "E: Failed to fetch http://a/Packages  502  Bad Gateway [IP: 127.0.0.1 80]",
        "E: Failed to fetch http://a/Packages  501  Not Implemented [IP: 127.0.0.1 80]",
    ),
    "a status of the service that signs": (
        "InternalError: error fetching tlog entry - (504) Gateway Timeout",
        "InternalError: error fetching tlog entry - (501) Not Implemented",
    ),
    "a push that the server gave up": (
        "remote: Internal Server Error\nfatal: the remote end hung up unexpectedly",
        "remote: fatal: pack exceeds maximum allowed size\nfatal: the remote end hung up unexpectedly",
    ),
    "a name that gh asks for": (
        'Get "https://api.github.com/a": dial tcp: lookup api.github.com on 127.0.0.53:53: no such host',
        'Get "https://api.github.co/a": dial tcp: lookup api.github.co on 127.0.0.53:53: no such host',
    ),
    "a name whose server does not know for now": (
        "dial tcp: lookup nowhere.example on 127.0.0.53:53: server misbehaving",
        "dial tcp: lookup nowhere.example on 127.0.0.53:53: no such host",
    ),
    "a request of Go that is given up": (
        'Get "https://api.github.com/a": net/http: request canceled (Client.Timeout exceeded while awaiting headers)',
        'Get "https://api.github.com/a": net/http: request canceled',
    ),
    "a connection that pip loses": (
        "ERROR: Could not install packages due to an OSError: ('Connection aborted.', OSError(0, 'Error'))",
        "ERROR: Could not install packages due to an OSError: [Errno 13] Permission denied: '/usr/lib/a'",
    ),
    "a pipe of curl": ("error: RPC failed; curl 55 Send failure: Broken pipe", "tee: standard output: Broken pipe"),
    "a pipe of ssh": ("Connection to 140.82.121.4 port 22: Broken pipe", "cat: write error: Broken pipe"),
    "a packet of GnuTLS": (
        "GnuTLS recv error (-9): Error decoding the received TLS packet.",
        "GnuTLS recv error (-24): Decryption has failed.",
    ),
    "a handshake that the server refuses": (
        "curl: (56) OpenSSL SSL_read: OpenSSL/3.5.10: error:0A000126:SSL routines::unexpected eof while reading",
        "curl: (56) OpenSSL SSL_read: OpenSSL/3.5.10: error:0A000410:SSL routines::sslv3 alert handshake failure",
    ),
    "a session of ssh that npm shows, before whose lines it writes": (
        "npm error Connection closed by remote host\nnpm error fatal: the remote end hung up unexpectedly",
        "npm error Received disconnect from 140.82.121.4 port 22:2: Too many authentication failures\nnpm error fatal:"
        " the remote end hung up unexpectedly",
    ),
}


class AWordOfASilence(unittest.TestCase):
    def test_each_is_told_from_the_refusal_that_reads_the_same(self):
        for what, (silence, refusal) in PAIRS.items():
            with self.subTest(what):
                self.assertIs(ci_github.no_service(silence), True)
                self.assertIs(ci_github.no_service(refusal), False)

    def test_a_text_that_ends_every_failure_says_nothing_by_itself(self):
        for says in (
            RESOLVE,
            "Docker pull failed with exit code 1",
            f"Failed to download archive '{ARCHIVE}' after 3 attempts.",
            "Can't use 'tar -xzf' extract archive file: /x.tar.gz",
            "x after 12 attempts",
        ):
            with self.subTest(says):
                self.assertIs(ci_github.no_service(says), False)

    def test_a_name_that_is_not_found_counts_for_the_services_that_the_steps_ask(self):
        """The system has one word for a name that does not exist and for a time without an answer about it."""
        for service in (
            *("github.com", "api.github.com", "raw.githubusercontent.com", "timestamp.githubapp.com", "ghcr.io"),
            *("index.crates.io", "static.rust-lang.org", "registry.npmjs.org", "pypi.org", "files.pythonhosted.org"),
            *("azure.archive.ubuntu.com", "packages.microsoft.com", "bcr.bazel.build", "registry-1.docker.io"),
            *("auth.docker.com", "registry.modelcontextprotocol.io", "fulcio.sigstore.dev"),
            "productionresultssa7.blob.core.windows.net",
        ):
            for host in (service, f"{service}.", f"{service}:443"):
                with self.subTest(host):
                    self.assertTrue(ci_github.no_service(f"Could not resolve host: {host}"))
            for host in (f"{service}.example", f"{service}.example.", f"{service}m", f"{service}-m.example"):
                with self.subTest(host):
                    self.assertFalse(ci_github.no_service(f"Could not resolve host: {host}"))
        for host in ("mygithub.com", "a.my-crates.io", "github-com", "nowhere.invalid"):
            with self.subTest(host):
                self.assertFalse(ci_github.no_service(f"Could not resolve host: {host}"))


if __name__ == "__main__":
    unittest.main()

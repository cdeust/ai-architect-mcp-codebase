"""What a tool wrote when it got no answer, and when it was refused (scripts/ci_github.py), and the program that starts
the tool and says which of the two it was (scripts/ci_silence.py)."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(Path(__file__).resolve().parent)]
import ci_github as github  # noqa: E402
import ci_silence  # noqa: E402
from silence_played import SILENCE, put_beside  # noqa: E402

REACHED = "https://crates.io/a"

# source: for the texts with a port of 127.0.0.1, the tool itself against a server there on 24 December 2026; for the
# others, the file or the report that scripts/ci_github.py names beside NO_SERVICE
SILENT = {
    "curl": (
        "curl: (7) Failed to connect to 127.0.0.1 port 1 after 0 ms: Couldn't connect to server",
        "curl: (6) Could not resolve host: nowhere.invalid",
        "curl: (5) Could not resolve proxy: nowhere.invalid",
        "curl: (52) Empty reply from server",
        "curl: (56) Recv failure: Connection reset by peer",
        "curl: (18) transfer closed with 997 bytes remaining to read",
        "curl: (22) The requested URL returned error: 503",
        "curl: (22) The requested URL returned error: 429",
        "curl: (35) OpenSSL SSL_connect: SSL_ERROR_SYSCALL in connection to 127.0.0.1:7443",
        "curl: (35) TLS connect error: error:0A000126:SSL routines::unexpected eof while reading",
        "curl: (28) Operation too slow. Less than 1 bytes/sec transferred the last 60 seconds",
    ),
    "git": (
        "fatal: unable to access 'http://127.0.0.1:7001/x/': The requested URL returned error: 503",
        "fatal: unable to access 'https://nothing/': CONNECT tunnel failed, response 503",
        "fatal: unable to access 'https://127.0.0.1:7443/x/': GnuTLS recv error (-110): The TLS connection was"
        " non-properly terminated.",
        "fatal: unable to access 'https://127.0.0.1:7443/x/': gnutls_handshake() failed: Error in the pull function.",
        "ssh: connect to host github.com port 22: Connection timed out",
        "ssh: connect to host github.com port 22: Network is unreachable",
        "ssh: connect to host github.com port 22: No route to host",
        "ssh: Could not resolve hostname nowhere.invalid: Temporary failure in name resolution",
        "Connection closed by 127.0.0.1 port 7002\nfatal: Could not read from remote repository.",
        "client_loop: send disconnect: Broken pipe\nfatal: the remote end hung up unexpectedly",
        "remote: Internal Server Error\n ! [remote rejected] v1.2.3 -> v1.2.3 (Internal Server Error)",
        "remote: fatal error in commit_refs\n ! [remote rejected] v1.2.3 -> v1.2.3 (failure)",
    ),
    "cargo": (
        "  [7] Could not connect to server (Failed to connect to 127.0.0.1 port 1 after 0 ms)",
        "  [6] Could not resolve hostname (Could not resolve host: nowhere.invalid)",
        "  [56] Failure when receiving data from the peer (Proxy CONNECT aborted)",
        "  [18] Transferred a partial file (end of response with 997 bytes missing)",
        "  transfer too slow: failed to transfer more than 10 bytes in 30s",
        "  failed to get successful HTTP response from `http://127.0.0.1:7001/config.json` (127.0.0.1), got 503",
        "  failed to get successful HTTP response from `http://127.0.0.1:7005/config.json` (127.0.0.1), got 429",
    ),
    "rustup": (
        "client error (Connect): tcp connect error: Connection refused (os error 111)",
        "client error (Connect): dns error: failed to lookup address information: Name or service not known",
        "client error (SendRequest): connection closed before message completed",
        "error reading a body from connection: end of file before message length reached",
        "http request returned an unsuccessful status code: 503",
    ),
    "npm": (
        "npm error code ECONNREFUSED\nnpm error FetchError: request to http://127.0.0.1:1/left-pad failed",
        "npm error code ENOTFOUND\nnpm error network request to http://nowhere.invalid/left-pad failed",
        "npm error code EHOSTUNREACH",
        "npm error code ENETUNREACH",
        "npm error network request to http://127.0.0.1:7002/left-pad failed, reason: socket hang up",
        "npm error code E503\nnpm error 503 Service Unavailable - GET http://127.0.0.1:7001/left-pad",
        "npm error network timeout at: http://127.0.0.1:7009/left-pad",
    ),
    "pip": (
        "WARNING: Retrying (Retry(total=0)) after connection broken by 'NewConnectionError('Failed to establish a new"
        " connection: [Errno 111] Connection refused')': /pyyaml/\nERROR: Could not find a version that satisfies the"
        " requirement pyyaml",
        "WARNING: Retrying (Retry(total=0)) after connection broken by 'ReadTimeoutError(\"HTTPConnectionPool("
        "host='127.0.0.1', port=7009): Read timed out.\")': /pyyaml/",
    ),
    "apt": (
        "W: Failed to fetch http://127.0.0.1:1/ubuntu/dists/noble/InRelease  Could not connect to 127.0.0.1:1"
        " (127.0.0.1). - connect (111: Connection refused)\nE: Unable to locate package bubblewrap",
        "W: Failed to fetch http://nowhere.invalid/ubuntu/dists/noble/InRelease  Could not resolve 'nowhere.invalid'",
        "W: Failed to fetch http://127.0.0.1:7002/ubuntu/dists/noble/InRelease  Connection failed [IP: 127.0.0.1 7002]",
        "E: Failed to fetch http://127.0.0.1:7001/ubuntu/dists/noble/main/binary-amd64/Packages  503"
        "  Service Unavailable [IP: 127.0.0.1 7001]",
        "E: Failed to fetch http://a/b.deb  Temporary failure resolving 'a'",
        "E: Failed to fetch http://a/b.deb  Unable to connect to a:http:",
        "E: Failed to fetch http://a/b.deb  Connection timeout",
        "E: Failed to fetch http://a/b.deb  Cannot initiate the connection to a:80 (::1). - connect (101: Network is"
        " unreachable)",
    ),
    "gh, but for its calls of the API": (
        'error checking for existing release: Head "https://api.github.com/repos/o/r/releases/tags/t": unexpected EOF',
        'Post "https://uploads.github.com/repos/o/r/releases/1/assets?name=a": EOF',
        'Get "https://api.github.com/meta": net/http: TLS handshake timeout',
        'Get "https://api.github.com/meta": dial tcp 127.0.0.1:443: i/o timeout',
        "error connecting to nowhere.invalid\ncheck your internet connection or https://githubstatus.com",
        "HTTP 502: Bad Gateway (https://api.github.com/repos/o/r/releases)",
    ),
    # A tool can write one of these without the words that it wrote beside it above.
    "a word by itself": (
        "Could not connect to server",
        "Temporary failure in name resolution",
        "send disconnect: Broken pipe",
        "The TLS connection was non-properly terminated.",
        "429  Too Many Requests [IP: 127.0.0.1 7005]",
        "Unexpected HTTP response: 429",
        "Unexpected HTTP response from blob storage: 503 Service Unavailable",
        "Response status code does not indicate success: 503 (Service Unavailable).",
    ),
}
REFUSED = {
    "a thing that is not there, or no right to it": (
        "",
        "curl: (22) The requested URL returned error: 404",
        "curl: (22) The requested URL returned error: 403",
        "fatal: repository 'http://127.0.0.1:7004/x/' not found",
        "fatal: Authentication failed for 'https://github.com/o/r.git/'",
        "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
        "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
        "ERROR: Repository not found.\nfatal: Could not read from remote repository.",
        "remote: error: GH013: Repository rule violations found for refs/tags/v1.2.3.",
        " ! [rejected]        v1.2.3 -> v1.2.3 (already exists)",
        "error: no matching package named `a` found",
        "error: could not download nonexistent rust version `1.80.0-x86_64-unknown-linux-gnu`",
        "npm error code E404\nnpm error 404  'left-pad@*' is not in this registry.",
        "ERROR: Could not find a version that satisfies the requirement pyyaml",
        "E: Failed to fetch http://127.0.0.1:7004/a/Packages  404  X [IP: 127.0.0.1 7004]",
        "E: Unable to locate package bubblewrap",
        "HTTP 403: Resource not accessible by integration (https://api.github.com/repos/o/r/releases)",
        "a release with the same tag name already exists: rattle-aaa",
        "fatal: unable to access 'https://nothing/': CONNECT tunnel failed, response 403",
    ),
    # The last status decides, and not a word of an attempt before it.
    "after an attempt that nobody answered": (
        f"warning: spurious network error (1 try remaining): failed to get successful HTTP response from `{REACHED}`,"
        f" got 503\nerror: failed to get successful HTTP response from `{REACHED}`, got 403",
        "curl: (22) The requested URL returned error: 503\ncurl: (22) The requested URL returned error: 404",
        "npm error network read ECONNRESET\nnpm error 404 Not Found",
        "npm error network read ECONNRESET\nnpm error code E404",
        "Connection reset by peer\nhttp request returned an unsuccessful status code: 404",
        "Connection reset by peer\nCONNECT tunnel failed, response 407",
        "HTTP 502: Bad Gateway\nHTTP 422: Validation Failed",
    ),
    # Who answered is not the one that was asked, or the thing is another one. A person has to see it.
    "for what came, whatever was said of the network beside it": (
        "Connection reset by peer\ncurl: (60) SSL certificate problem: self-signed certificate",
        "The requested URL returned error: 429\ncurl: (60) SSL certificate problem: self-signed certificate",
        "Connection reset by peer\nfatal: server certificate verification failed. CAfile: none CRLfile: none",
        "Read timed out. broken by 'SSLError(SSLCertVerificationError(1, '[SSL: CERTIFICATE_VERIFY_FAILED]'))",
        "Connection reset by peer\n  [60] SSL peer certificate or SSH remote key was not OK",
        'HTTP 503\nGet "https://localhost:7443/meta": tls: x509: certificate signed by unknown authority',
        "Connection closed by 127.0.0.1\nHost key verification failed.\nfatal: Could not read from remote repository.",
        "warning: [52] Empty reply from server\n  failed to verify the checksum of `left-pad v1.0.1`",
        "npm error network read ECONNRESET\nnpm error code EINTEGRITY",
        "E: Failed to fetch http://a/b.deb  Hash Sum mismatch  Connection reset by peer",
        "W: Connection refused\nE: The repository 'http://127.0.0.1:7010/ubuntu noble Release' is not signed.",
    ),
}


class WhatAToolSays(unittest.TestCase):
    def test_no_answer_is_told_from_a_refusal(self):
        for said, silent in ((SILENT, True), (REFUSED, False)):
            for tool, texts in said.items():
                for text in texts:
                    with self.subTest(tool, says=text):
                        self.assertIs(github.no_service(text), silent)

    def test_a_certificate_of_another_is_no_silence_of_the_api_either(self):
        """The programs of the merge ask it by themselves, and `gh api` says so too."""
        text = 'Get "https://api.github.com/meta": tls: x509: certificate signed by unknown authority'
        self.assertFalse(github.silent(text))


class TheProgram(unittest.TestCase):
    """The program in a folder of its own, as a job has it that was given it by value."""

    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        put_beside(self.folder)

    def run_it(self, *command, given="", **env):
        start = [sys.executable, "-I", "ci_start.py", "ci_silence.py", *command]
        options = {"cwd": self.folder, "input": given, "capture_output": True, "text": True}
        done = subprocess.run(start, env={"PATH": f"{self.folder}/bin:/usr/bin:/bin", **env}, **options)
        return done.returncode, done.stdout, done.stderr

    def test_the_command_keeps_its_input_its_output_and_its_code(self):
        nobody = SILENT["curl"][0]
        for code, errors, written in (
            (0, "", ""), (0, f"{nobody}\n", f"{nobody}\n"), (7, "another\n", "another\n"),
            (7, f"{nobody}\n", f"{nobody}\n{SILENCE}\n"),
            # GitHub reads a command at the start of a line alone, and a tool can leave its last one open.
            (7, nobody, f"{nobody}\n{SILENCE}\n"),
            (7, f"caf\\351 {nobody}\n", f"caf\ufffd {nobody}\n{SILENCE}\n"),
        ):  # fmt: skip
            with self.subTest(code, errors=errors):
                script = f'tr a-z A-Z; printf "{errors}" >&2; exit {code}'
                start = [sys.executable, "-I", "ci_start.py", "ci_silence.py", "sh", "-c", script]
                done = subprocess.run(start, cwd=self.folder, input=b"given", capture_output=True)
                read = done.stderr.decode("utf-8", "replace")
                self.assertEqual((done.returncode, done.stdout, read), (code, b"GIVEN", written))

    def test_what_gh_said_of_the_api_is_read_by_its_mark(self):
        """`gh api` marks what GitHub said, so another end is a silence. The other commands of gh have refusals of their
        own, without that mark."""
        (self.folder / "bin").mkdir()
        gh = self.folder / "bin/gh"
        for said, of_api, of_release in (
            ("gh: Not Found (HTTP 404)", False, False),
            ("gh: HTTP 502", True, True),
            ("an end that nobody has seen", True, False),
            ("a release with the same tag name already exists: v1", True, False),
        ):
            gh.write_text(f"#!/bin/sh\necho '{said}' >&2\nexit 1\n")
            gh.chmod(0o755)
            for command, silent in (("api", of_api), ("release", of_release)):
                with self.subTest(command, says=said):
                    code, _, errors = self.run_it("gh", command, "x")
                    self.assertEqual((code, SILENCE in errors.splitlines()), (1, silent))

    def test_a_command_is_found_as_the_shell_of_the_system_finds_it(self):
        """npm is `npm.cmd` on Windows, and a program that is started there by its name alone has to be an .exe."""
        there = self.folder / "npm.cmd"
        there.write_text("#!/bin/sh\nexit 9\n")
        there.chmod(0o755)
        with mock.patch.object(ci_silence.shutil, "which", {"npm": str(there)}.get):
            self.assertEqual(ci_silence.main("npm", "ci"), 9)

    def test_it_asks_for_a_command(self):
        code, _, errors = self.run_it()
        self.assertEqual((code, errors), (2, "usage: ci_silence.py COMMAND [ARGUMENT...]\n"))

    def test_a_command_that_is_not_there_is_no_silence(self):
        code, _, errors = self.run_it("no-such-command")
        self.assertEqual((code, SILENCE in errors), (1, False))
        self.assertIn("no-such-command", errors)


if __name__ == "__main__":
    unittest.main()

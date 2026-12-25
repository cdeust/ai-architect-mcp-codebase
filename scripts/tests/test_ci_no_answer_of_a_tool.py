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
CUT = (
    "warning: spurious network error (3 tries remaining): [56] Failure when receiving data from the peer (Recv failure:"
    " Connection reset by peer)"
)
# Of a module that Bazel looks for, and of its archive.
REGISTRY = (
    "ERROR: Error computing the main repository mapping: Error accessing registry http://127.0.0.1:8300: Failed to"
    " fetch registry file http://127.0.0.1:8300/modules/thing/1.0/MODULE.bazel"
)
ARCHIVE = (
    "ERROR: no such package '@@thing+//': java.io.IOException: Error downloading [http://127.0.0.1:8325/a.tar.gz] to"
    " /w/external/thing+/temp1/a.tar.gz"
)

# source: for the texts with a port of 127.0.0.1, the tool itself against a server there on 24 December 2026; for the
# others, the file or the report that scripts/ci_github.py names beside NO_SERVICE. The words that a refusal is written
# with too are in test_ci_evidence_of_a_silence.py, each beside its refusal.
SILENT = {
    "curl": (
        "curl: (7) Failed to connect to 127.0.0.1 port 1 after 0 ms: Couldn't connect to server",
        "curl: (6) Could not resolve host: github.com",
        "curl: (52) Empty reply from server",
        "curl: (56) Recv failure: Connection reset by peer",
        "curl: (18) transfer closed with 997 bytes remaining to read",
        "curl: (22) The requested URL returned error: 503",
        "curl: (22) The requested URL returned error: 429",
        "curl: (35) OpenSSL SSL_connect: SSL_ERROR_SYSCALL in connection to 127.0.0.1:7443",
        "curl: (35) TLS connect error: error:0A000126:SSL routines::unexpected eof while reading",
        "curl: (28) Operation too slow. Less than 1 bytes/sec transferred the last 60 seconds",
        "curl: (55) getpeername() failed with errno 107: Transport endpoint is not connected",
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
        "fatal: unable to access 'https://a/x/': Operation too slow. Less than 1 bytes/sec transferred",
        "fatal: unable to access 'http://127.0.0.1:8400/x/': transfer closed with 997 bytes remaining to read",
        "fatal: unable to access 'https://127.0.0.1:7613/x/': Error in the HTTP2 framing layer",
        "fatal: unable to access 'https://127.0.0.1:7605/x/': HTTP/2 stream 1 was not closed cleanly: CANCEL (err 8)",
        # Once the login was done.
        "Connection to 127.0.0.1 closed by remote host.\nfatal: Could not read from remote repository.",
        "fatal: the remote end hung up upon initial contact",
        "Received disconnect from 127.0.0.1 port 7808:7: by the test\nDisconnected from 127.0.0.1 port 7808",
        "Received disconnect from 127.0.0.1 port 7805:10: by the test\nDisconnected from 127.0.0.1 port 7805",
        "Received disconnect from 127.0.0.1 port 7807:12: by the test\nDisconnected from 127.0.0.1 port 7807",
        # The answer had not said its length, and ended early.
        "fatal: expected flush after capabilities",
        "fatal: expected flush after ref listing",
        "fatal: expected 'packfile'",
        "error: 85 bytes of body are still expected\nfatal: protocol error: bad pack header",
        "error: 2 bytes of length header were received\nfatal: expected response end packet after ref listing",
    ),
    "cargo": (
        "  [7] Could not connect to server (Failed to connect to 127.0.0.1 port 1 after 0 ms)",
        "  [6] Could not resolve hostname (Could not resolve host: static.crates.io)",
        "  [56] Failure when receiving data from the peer (Proxy CONNECT aborted)",
        "  [18] Transferred a partial file (end of response with 997 bytes missing)",
        "  transfer too slow: failed to transfer more than 10 bytes in 30s",
        "  failed to get successful HTTP response from `http://127.0.0.1:7001/config.json` (127.0.0.1), got 503",
        "  failed to get successful HTTP response from `http://127.0.0.1:7005/config.json` (127.0.0.1), got 429",
        "  [16] Error in the HTTP2 framing layer (Send failure: Broken pipe)",
        "  [55] Failed sending data to the peer (OpenSSL SSL_read: errno 0)",
        "  [92] Stream error in the HTTP/2 framing layer (HTTP/2 stream 1 reset by server (error 0x2 INTERNAL_ERROR))",
        # The attempts before it say as much, and are not read.
        "warning: spurious network error (1 try remaining): failed to get successful HTTP response from"
        f" `{REACHED}`, got 503\nbody:\nmaintenance\nerror: failed to get successful HTTP response from `{REACHED}`,"
        " got 503\nbody:\nmaintenance",
    ),
    "rustup": (
        "client error (Connect): tcp connect error: Connection refused (os error 111)",
        "client error (Connect): dns error: failed to lookup address information: Name or service not known",
        "client error (SendRequest): connection closed before message completed",
        "error reading a body from connection: end of file before message length reached",
        "http request returned an unsuccessful status code: 503",
        "client error (SendRequest): connection error: peer closed connection without sending TLS close_notify",
        "client error (SendRequest): channel closed",
        "http2 error: stream error received: unexpected internal error encountered",
        "http2 error: connection error received: not a result of an error",
        "error reading a body from connection: stream error received: unexpected internal error encountered",
    ),
    "npm": (
        "npm error code ECONNREFUSED\nnpm error FetchError: request to http://127.0.0.1:1/left-pad failed",
        "npm error code ENOTFOUND\nnpm error network request to https://registry.npmjs.org/left-pad failed, reason:"
        " getaddrinfo ENOTFOUND registry.npmjs.org",
        "npm error code EHOSTUNREACH",
        "npm error code ENETUNREACH",
        "npm error network request to http://127.0.0.1:7002/left-pad failed, reason: socket hang up",
        "npm error code E503\nnpm error 503 Service Unavailable - GET http://127.0.0.1:7001/left-pad",
        "npm error network timeout at: http://127.0.0.1:7009/left-pad",
        "npm error code EIDLETIMEOUT\nnpm error Idle timeout reached for host `127.0.0.1:8059`",
        "npm error code ECONNECTIONTIMEOUT",
        "npm error code ERESPONSETIMEOUT",
        "npm error code ETRANSFERTIMEOUT",
    ),
    # The first four are of the log of pip: on the screen it says only that no version matches (scripts/ci_e2e.sh).
    "pip": (
        "Could not fetch URL http://127.0.0.1:8060/simple/a/: HTTPConnectionPool(host='127.0.0.1', port=8060): Max"
        " retries exceeded with url: /simple/a/ (Caused by ResponseError('too many 503 error responses')) - skipping",
        "Could not fetch URL http://127.0.0.1:8062/simple/a/: 429 Client Error: Said for url: /simple/a/ - skipping",
        "Could not fetch URL http://127.0.0.1:8065/simple/a/: connection error: (Caused by ProtocolError('Connection"
        " aborted.', RemoteDisconnected('Remote end closed connection without response'))) - skipping",
        "Could not fetch URL http://127.0.0.1:8071/simple/a/: connection error: HTTPConnectionPool(host='127.0.0.1',"
        " port=8071): Read timed out. - skipping",
        "ERROR: Could not install packages due to an OSError: ('Connection broken: IncompleteRead(83 bytes read, 84"
        " more expected)', IncompleteRead(83 bytes read, 84 more expected))",
        "ERROR: HTTP error 429 while getting http://127.0.0.1:8074/a.whl",
        "\u00d7 Unable to fetch http://127.0.0.1:8082/a.whl\n\u2570\u2500> 127.0.0.1 didn't respond within 3.0 seconds",
    ),
    "apt": (
        "W: Failed to fetch http://127.0.0.1:1/ubuntu/dists/noble/InRelease  Could not connect to 127.0.0.1:1"
        " (127.0.0.1). - connect (111: Connection refused)\nE: Unable to locate package bubblewrap",
        "W: Failed to fetch http://archive.ubuntu.com/ubuntu/dists/noble/InRelease  Could not resolve"
        " 'archive.ubuntu.com'",
        "W: Failed to fetch http://127.0.0.1:7002/ubuntu/dists/noble/InRelease  Connection failed [IP: 127.0.0.1 7002]",
        "E: Failed to fetch http://127.0.0.1:7001/ubuntu/dists/noble/main/binary-amd64/Packages  503"
        "  Service Unavailable [IP: 127.0.0.1 7001]",
        "E: Failed to fetch http://a/b.deb  Temporary failure resolving 'a'",
        "E: Failed to fetch http://a/b.deb  Unable to connect to a:http:",
        "E: Failed to fetch http://a/b.deb  Connection timeout",
        "W: Failed to fetch http://127.0.0.1:9110/ubuntu/dists/noble/InRelease  Error reading from server. Remote end"
        " closed connection [IP: 127.0.0.1 9110]\nE: Unable to locate package libzstd-dev",
        "E: Failed to fetch http://127.0.0.1:8115/ubuntu/pool/thing.deb  Undetermined Error [IP: 127.0.0.1 8115]",
        "E: Failed to fetch http://a/b.deb  Cannot initiate the connection to a:80 (::1). - connect (101: Network is"
        " unreachable)",
    ),
    "gh, but for its calls of the API": (
        'error checking for existing release: Head "https://api.github.com/repos/o/r/releases/tags/t": unexpected EOF',
        'Post "https://uploads.github.com/repos/o/r/releases/1/assets?name=a": EOF',
        'Get "https://api.github.com/meta": net/http: TLS handshake timeout',
        'Get "https://api.github.com/meta": dial tcp 127.0.0.1:443: i/o timeout',
        "error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com",
        "HTTP 502: Bad Gateway (https://api.github.com/repos/o/r/releases)",
        'Head "https://api.github.com/repos/o/r": stream error: stream ID 1; CANCEL; received from peer',
        'Post "https://api.github.com/repos/o/r/releases": http2: server sent GOAWAY and closed the connection;'
        " LastStreamID=3, ErrCode=INTERNAL_ERROR",
        'Head "https://api.github.com/repos/o/r/releases/tags/t": connection error: PROTOCOL_ERROR',
        "unexpected EOF",
        # The text that a proxy gave with its status, which Go does not write.
        'Post "https://api.github.com/repos/o/r/releases": Service Unavailable',
        'Post "https://api.github.com/repos/o/r/releases": Bad Gateway',
        'Post "https://api.github.com/repos/o/r/releases": Gateway Timeout',
        'Post "https://api.github.com/repos/o/r/releases": Internal Server Error',
        'Post "https://api.github.com/repos/o/r/releases": Too Many Requests',
    ),
    "Bazel": (
        f"{REGISTRY}: GET returned 503 Said",
        f"{REGISTRY}: GET returned 429 Said",
        f"{REGISTRY}: Unexpected end of file from server",
        f"{REGISTRY}: Connection reset",
        f"{REGISTRY}: Premature EOF",
        f"{REGISTRY}: java.net.SocketTimeoutException: Read timed out",
        f"{ARCHIVE}: Unknown host: github.com",
        f"{ARCHIVE}: GET returned 503 Said\nERROR: Build did NOT complete successfully",
    ),
    # source: the messages of bin/ensure-binary.sh, after what curl wrote before them
    "the launcher": (
        "curl: (22) The requested URL returned error: 503\nai-architect-mcp-codebase: FATAL: release checksum"
        " unavailable",
        "curl: (52) Empty reply from server\nai-architect-mcp-codebase: FATAL: release checksum unavailable",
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
        'Post "https://api.github.com/repos/o/r/releases": Forbidden',
        "Could not fetch URL http://127.0.0.1:8064/simple/a/: 404 Client Error: Said for url: /simple/a/ - skipping",
        "curl: (22) The requested URL returned error: 404\nai-architect-mcp-codebase: FATAL: release checksum"
        " unavailable",
    ),
    # Or for its proxy, which the machines of GitHub have not. Their resolver says the same of a time without an answer.
    "a name of no service that the steps ask": (
        "curl: (6) Could not resolve host: nowhere.invalid",
        "curl: (5) Could not resolve proxy: nowhere.invalid",
        "fatal: unable to access 'https://a/x/': Could not resolve proxy: nowhere.invalid",
        "  [6] Could not resolve hostname (Could not resolve host: nowhere.invalid)",
        "npm error code ENOTFOUND\nnpm error network request to http://nowhere.invalid/left-pad failed, reason:"
        " getaddrinfo ENOTFOUND nowhere.invalid",
        "W: Failed to fetch http://nowhere.invalid/ubuntu/dists/noble/InRelease  Could not resolve 'nowhere.invalid'",
        "error connecting to nowhere.invalid\ncheck your internet connection or https://githubstatus.com",
        f"{ARCHIVE}: Unknown host: nowhere.invalid",
    ),
    "a module that is not there, or no right to it": (
        f"{REGISTRY}: GET returned 403 Said",
        f"{ARCHIVE}: GET returned 404 Said",
        "ERROR: Error computing the main repository mapping: Unable to get module repo spec for thing@1.0 from"
        " registry: Module thing@1.0's source.json not found in registry http://127.0.0.1:8318",
    ),
    # A rule of the repository says it in the words by which a merge says that it is too early.
    "a push that a rule refuses": (
        "remote: error: GH013: Repository rule violations found for refs/tags/v1.2.3.\nremote: - Required status check"
        ' "gate" is expected.\n ! [remote rejected] v1.2.3 -> v1.2.3 (push declined due to repository rule violations)',
        'remote: - Required status check "gate" is expected.',
        "remote: - Cannot create ref due to creations being restricted.",
        "Connection reset by peer\nremote: error: GH006: Protected branch update failed for refs/heads/main.",
        "Connection reset by peer\n ! [remote rejected] main -> main (protected branch hook declined)",
        "Connection reset by peer\n ! [remote rejected] main -> main (push declined due to email privacy restrictions)",
    ),
    # And closed the connection, as it does after every answer.
    "what the server said before it closed the connection": (
        "ERROR: Repository not found.\nConnection to 127.0.0.1 closed by remote host.\nfatal: Could not read from"
        " remote repository.",
        "fatal: remote error: access denied or repository not exported\nConnection to 127.0.0.1 closed by remote host.",
        "git@127.0.0.1: Permission denied (publickey).\nConnection closed by 127.0.0.1 port 7814",
        "Received disconnect from 127.0.0.1 port 7809:2: Too many authentication failures\nDisconnected from 127.0.0.1",
        "Received disconnect from 127.0.0.1 port 7809:11: Too many authentication failures",
        "Received disconnect from 127.0.0.1 port 7804:11: by the test\nDisconnected from 127.0.0.1 port 7804",
        "Received disconnect from 127.0.0.1 port 7806:2: by the test\nDisconnected from 127.0.0.1 port 7806",
        "Received disconnect from 127.0.0.1 port 7806:14: by the test\nDisconnected from 127.0.0.1 port 7806",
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
        "Could not fetch URL http://a/: (Caused by ResponseError('too many 503 error responses')) - skipping\nCould not"
        " fetch URL http://b/: 404 Client Error: Not Found for url: http://b/ - skipping",
    ),
    # The network failed, the tool asked again and was answered: what ended the command is another thing.
    "after an attempt that the tool made again": (
        f"{CUT}\nerror: cannot update the lock file /w/Cargo.lock because --locked was passed to prevent this",
        f"{CUT}\nerror[E0308]: mismatched types\nerror: could not compile `cargo-tool` (bin) due to 1 previous error",
        f"warning: spurious network error (3 tries remaining): failed to get successful HTTP response from `{REACHED}`,"
        " got 503\nbody:\nupstream connect error, reset reason: connection timeout\n\n"
        'error: failed to select a version for the requirement `good = "^9"`',
        f"{CUT}\n{CUT}\nthread 'main' panicked",
        "  WARNING: Retrying (Retry(total=4, connect=None)) after connection broken by 'ConnectionResetError(104,"
        " 'Connection reset by peer')': /simple/pyyaml/\nERROR: No matching distribution found for PyYAML==6.0.3",
        "WARNING: Download from http://127.0.0.1:8325/a.tar.gz failed: class java.io.IOException GET returned 503"
        " Said\nERROR: no such package '@@thing+//': BUILD file not found",
    ),
    # It came, and it does not work here. What a compiler or a script writes can hold any text.
    "for what came and was built or installed": (
        "error: connection reset by peer\nerror: could not compile `cargo-tool` (bin) due to 1 previous error",
        "curl: (7) Failed to connect\nerror: failed to run custom build command for `cargo-tool v1.0.0`",
        "Connection refused\nE: Sub-process /usr/bin/dpkg returned an error code (1)",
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
        "W: Connection refused\nW: GPG error: http://a noble InRelease: At least one invalid signature was found.",
        "curl: (60) SSL: no alternative certificate subject name matches target host name 'a'\ncurl: (28) timed out",
        "npm error network read ECONNRESET\nnpm error code ERR_TLS_CERT_ALTNAME_INVALID\nnpm error Hostname/IP does not"
        " match certificate's altnames",
        "WARNING: Retrying (Retry(total=4)) after connection broken by 'SSLError(CERTIFICATE_VERIFY_FAILED)'\n"
        "WARNING: Retrying (Retry(total=3)) after connection broken by 'x'\nConnection reset by peer",
        "Connection reset by peer\nERROR: THESE PACKAGES DO NOT MATCH THE HASHES FROM THE REQUIREMENTS FILE.",
        "curl: (52) Empty reply from server\nai-architect-mcp-codebase: FATAL: release checksum verification failed",
        "curl: (52) Empty reply from server\nsha256sum: WARNING: 1 computed checksum did NOT match",
        f"Connection reset\n{ARCHIVE}: Checksum was 5a but wanted 5b",
    ),
}


class WhatAToolSays(unittest.TestCase):
    def test_no_answer_is_told_from_a_refusal(self):
        for said, silent in ((SILENT, True), (REFUSED, False)):
            for tool, texts in said.items():
                for text in texts:
                    with self.subTest(tool, says=text):
                        self.assertIs(github.no_service(text), silent)

    def test_curl_says_it_by_its_number_whatever_the_words_beside_it(self):
        # source: https://curl.se/libcurl/c/libcurl-errors.html. 3 is an address that is none, 5 and 6 a name, which
        # its words decide, 22 a status, 23 a file that could not be written, 35 a handshake that failed for any
        # reason, 60 a certificate.
        for number in range(1, 100):
            with self.subTest(number):
                silent = number in (7, 16, 18, 28, 52, 55, 56, 92)
                self.assertIs(github.no_service(f"curl: ({number}) any words"), silent)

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

    def test_a_command_that_does_not_start_is_no_silence(self):
        (self.folder / "bin").mkdir()
        (self.folder / "bin/no-program").write_text("")
        for command, code, says in (
            ("no-such-command", 127, "no-such-command: No such file or directory\n"),
            (str(self.folder / "bin/no-program"), 126, f"{self.folder}/bin/no-program: Permission denied\n"),
        ):
            with self.subTest(command):
                self.assertEqual(self.run_it(command), (code, "", says))

    def test_a_command_that_a_signal_ended_has_the_code_that_a_shell_gives(self):
        """What the system had no memory for says 137, and not a number that nobody knows."""
        for signal, code in (("KILL", 137), ("TERM", 143)):
            with self.subTest(signal):
                self.assertEqual(self.run_it("sh", "-c", f"kill -{signal} $$"), (code, "", ""))
                ended = self.run_it("sh", "-c", f'echo "{SILENT["curl"][0]}" >&2; kill -{signal} $$')
                self.assertEqual(ended, (code, "", f"{SILENT['curl'][0]}\n{SILENCE}\n"))


if __name__ == "__main__":
    unittest.main()

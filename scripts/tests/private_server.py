"""A git server that gives a repository to who has the token alone, as GitHub gives a private one, and the `gh` that
gives that token to git."""

import base64
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import subprocess
import threading

TOKEN = "the-token-of-the-step"
# source: https://git-scm.com/docs/gitcredentials, "CUSTOM HELPERS", and https://cli.github.com/manual/gh_auth_setup-git.
GH = """\
#!/bin/sh
[ "$*" = "auth git-credential get" ] || exit 0
echo username=x-access-token
echo "password=$GH_TOKEN"
"""


class Asks(BaseHTTPRequestHandler):
    """Hands a request to git's own server once it has the token (https://git-scm.com/docs/git-http-backend)."""

    def log_message(self, *_):
        pass

    def do_GET(self):
        wanted = "Basic " + base64.b64encode(f"x-access-token:{TOKEN}".encode()).decode()
        self.server.told.append(self.headers.get("Authorization"))
        if self.server.told[-1] != wanted:
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="git"')
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        path, _, query = self.path.partition("?")
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        env = {
            "PATH": os.environ["PATH"], "GIT_PROJECT_ROOT": str(self.server.folder), "GIT_HTTP_EXPORT_ALL": "1",
            "REQUEST_METHOD": self.command, "PATH_INFO": path, "QUERY_STRING": query, "REMOTE_USER": "x",
            "CONTENT_TYPE": self.headers.get("Content-Type", ""), "CONTENT_LENGTH": str(len(body)),
            "HTTP_CONTENT_ENCODING": self.headers.get("Content-Encoding", ""),
            "GIT_PROTOCOL": self.headers.get("Git-Protocol", ""),
            # The owner of the folder can be another one than the user of the tests.
            "GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "safe.directory", "GIT_CONFIG_VALUE_0": "*",
        }  # fmt: skip
        given = subprocess.run(["git", "http-backend"], input=body, env=env, capture_output=True, check=True).stdout
        head, _, content = given.partition(b"\r\n\r\n")
        lines = [line.split(": ", 1) for line in head.decode().split("\r\n")]
        self.send_response(int(dict(lines).get("Status", "200").split()[0]))
        for name, value in lines:
            if name != "Status":
                self.send_header(name, value)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)

    do_POST = do_GET


@contextmanager
def private(folder):
    """The address of a server of the repositories of `folder`, and what each request gave for a token."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), Asks)
    server.folder, server.told = folder, []
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_port}", server.told
    finally:
        server.shutdown()
        thread.join()
        server.server_close()


def gh(folder):
    """A folder for PATH, with that `gh`."""
    folder = Path(folder)
    folder.mkdir()
    (folder / "gh").write_text(GH)
    (folder / "gh").chmod(0o755)
    return folder

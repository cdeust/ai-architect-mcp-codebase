#!/usr/bin/env python3
"""Fake LSP server used by src/lsp_resolver/whole_pass_tests.rs: one that takes its time, or stops answering.

It loads its workspace for LOAD steps of 100 ms, each with a progress report, then answers ANSWERS definition requests,
DELAY_MS after each was asked, and none after them. It logs what it opens, closes and is asked.

Usage: fake_server_timed.py LOG LOAD ANSWERS DELAY_MS
"""
import json
import sys
import time


def read_message():
    length = None
    while line := sys.stdin.buffer.readline().strip():
        key, _, value = line.partition(b":")
        if key.lower() == b"content-length":
            length = int(value)
    return None if length is None else json.loads(sys.stdin.buffer.read(length))


def write_message(**message):
    body = json.dumps({"jsonrpc": "2.0", **message}).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def load(steps):
    write_message(id=read_message()["id"], result={"capabilities": {"definitionProvider": True}})
    read_message()  # initialized
    if steps:
        write_message(method="$/progress", params={"token": 1, "value": {"kind": "begin", "title": "Indexing"}})
    for step in range(steps):
        time.sleep(0.1)
        report = {"kind": "report", "message": f"{step}/{steps} packages"}
        write_message(method="$/progress", params={"token": 1, "value": report})
    write_message(method="experimental/serverStatus", params={"health": "ok", "quiescent": True})


def serve(log, answers, delay):
    while message := read_message():
        method = message.get("method")
        print(method, file=log, flush=True)
        if method == "textDocument/definition":
            answers -= 1
            if answers >= 0:
                time.sleep(delay)
                write_message(id=message["id"], result=None)
        elif method == "exit":
            return


if __name__ == "__main__":
    path, steps, count, delay_ms = sys.argv[1:]
    load(int(steps))
    with open(path, "w", encoding="utf-8") as events:
        serve(events, int(count), int(delay_ms) / 1000)

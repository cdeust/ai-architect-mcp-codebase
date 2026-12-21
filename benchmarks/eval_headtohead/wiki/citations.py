"""Offline citation soundness checks for #197. No arm or graph is invoked."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import stat
import unicodedata


def relative(file):
    # Same path rules as src/wiki/checks.rs::repo_relative. Never open a
    # caller-supplied citation path, even if it passes these checks.
    return (isinstance(file, str) and not re.match(r"[A-Za-z]:", file)
            and "\\" not in file and all(p not in ("", ".", "..") for p in file.split("/"))
            and not any(unicodedata.category(c) in ("Cc", "Cs") for c in file))


def walk(root):
    # Explicit traversal propagates enumeration failures (rglob can suppress them).
    for entry in root.iterdir():
        mode = entry.lstat().st_mode
        if entry.name == ".git":
            raise ValueError("use a source export without Git metadata")
        if stat.S_ISDIR(mode):
            yield from walk(entry)
        elif stat.S_ISREG(mode):
            yield entry
        else:
            raise ValueError(f"link or special file: {entry}")


def snapshot(root, files=None, *, sizes=None):
    """Hash each file once. Derive symbol checks and optional page sizes from those bytes."""
    if not stat.S_ISDIR(root.lstat().st_mode):
        raise ValueError("expected a corpus directory, not a link")
    paths = {p.relative_to(root).as_posix(): p for p in walk(root)}
    if not paths or not all(map(relative, paths)):
        raise ValueError("empty corpus or non-portable path")
    if files is not None and (not isinstance(files, dict) or files.keys() != paths.keys()):
        raise ValueError("reference file set differs from corpus")
    digest = hashlib.sha256()
    locations = {}
    for name in sorted(paths):
        data = paths[name].read_bytes()
        # src/corpus.rs::corpus_hash on the 64-bit platform of MANIFEST.md.
        digest.update(name.encode("utf-8") + b"\0" + len(data).to_bytes(8, "little") + b"\0")
        digest.update(data)
        if sizes is not None:
            sizes[name] = len(data)
        if files is not None:
            locations[name] = validate_symbols(data, files[name])
    return digest.hexdigest(), locations


def positive(value):
    return type(value) is int and value > 0


def validate_symbols(data, records):
    """The independent reference supplies declaration semantics and byte positions."""
    if not isinstance(records, list):
        raise ValueError("expected a list of symbol positions per file")
    locations = {}
    if not records:
        return locations
    lines = data.split(b"\n")
    for record in records:
        if not isinstance(record, dict) or set(record) != {"line", "column", "symbol"}:
            raise ValueError("invalid symbol record")
        line, column, symbol = record["line"], record["column"], record["symbol"]
        if not (positive(line) and line <= len(lines) and positive(column)
                and isinstance(symbol, str) and symbol.strip()
                and lines[line - 1].startswith(symbol.encode("utf-8"), column - 1)):
            raise ValueError("reference symbol does not match source bytes")
        locations.setdefault(line, set()).add(symbol)
    return locations


def failure(item, locations):
    if (not isinstance(item, dict) or not {"file", "line"} <= item.keys()
            or item.keys() - {"file", "line", "symbol"}
            or not relative(item["file"]) or not positive(item["line"])
            or ("symbol" in item and not (isinstance(item["symbol"], str) and item["symbol"].strip()))):
        return "invalid_citation"
    if item["file"] not in locations:
        return "unknown_file"
    names = locations[item["file"]].get(item["line"])
    if not names:
        return "no_symbol_at_line"
    if "symbol" in item and item["symbol"] not in names:
        return "wrong_symbol"
    return None


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON key")
    return result


def score(root, reference, reference_sha256, citations):
    if hashlib.sha256(reference).hexdigest() != reference_sha256:
        raise ValueError("reference digest mismatch")
    index = json.loads(reference, object_pairs_hook=unique)
    if (not isinstance(index, dict) or set(index) != {"corpus_sha256", "files"}
            or not isinstance(index["files"], dict)):
        raise ValueError("invalid reference")
    digest, locations = snapshot(root, index["files"])
    if digest != index["corpus_sha256"]:
        raise ValueError("corpus digest mismatch")
    if not isinstance(citations, list):
        raise ValueError("expected an array of citation occurrences")
    losses = []
    for occurrence, item in enumerate(citations, start=1):
        reason = failure(item, locations)
        if reason:
            losses.append({"occurrence": occurrence, "citation": item, "reason": reason})
    total = len(citations)
    sound = total - len(losses)
    return {"corpus_sha256": digest, "reference_sha256": reference_sha256,
            "total": total, "sound": sound, "losses": losses,
            "citation_soundness": sound / total if total else None,
            "reason": None if total else "no_citations"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("pin").add_argument("root", type=Path)
    check = commands.add_parser("score")
    check.add_argument("root", type=Path)
    check.add_argument("reference", type=Path)
    check.add_argument("reference_sha256")
    check.add_argument("citations", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "pin":
            result = {"corpus_sha256": snapshot(args.root)[0]}
        else:
            raw = args.citations.read_bytes()
            batch = json.loads(raw, object_pairs_hook=unique)
            if not isinstance(batch, dict) or set(batch) != {"corpus_sha256", "citations"}:
                raise ValueError("invalid citation batch")
            result = score(args.root, args.reference.read_bytes(), args.reference_sha256,
                           batch["citations"])
            if batch["corpus_sha256"] != result["corpus_sha256"]:
                raise ValueError("citations collected against a different corpus")
            result["citations_sha256"] = hashlib.sha256(raw).hexdigest()
        print(json.dumps(result, sort_keys=True, allow_nan=False))
    except (OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
